use crate::*;
mod c_array;
mod compress;
mod quantize;
use compress::{compress_wrapped, decompress_wrapped};
use image::{DynamicImage, ImageBuffer, ImageFormat, Rgba, RgbaImage};
use quantize::{auto_indexed_cf, rgba_to_indexed, try_from_indexed_png};
use std::fmt::Write as _;
#[derive(Clone, Debug)]
pub struct LvglImage {
  pub cf: ColorFormat,
  pub w: u16,
  pub h: u16,
  pub stride: u16,
  pub flags: u16,
  pub data: Vec<u8>,
  pub premultiplied: bool,
}

impl LvglImage {
  fn is_premultiplied(&self) -> bool {
    self.premultiplied || self.cf == ColorFormat::Argb8888Premultiplied
  }

  pub fn from_dynamic(img: DynamicImage, options: ConvertOptions) -> Result<Self> {
    let rgba = img.to_rgba8();
    Self::from_rgba(&rgba, options)
  }

  pub fn from_encoded(data: &[u8], options: ConvertOptions) -> Result<Self> {
    if let Some(image) = try_from_indexed_png(data, &options)? {
      return finalize_image(image, options);
    }
    Self::from_dynamic(image::load_from_memory(data)?, options)
  }

  pub fn from_rgba(rgba: &RgbaImage, options: ConvertOptions) -> Result<Self> {
    let (w, h) = rgba.dimensions();
    validate_image_dimensions_u32(w, h)?;
    if options.align == 0 {
      return Err(LvglError::Parameter("align must be at least 1".to_string()));
    }
    let normalize_transparent = !matches!(options.cf, ColorRequest::Auto);
    let cf = match options.cf {
      ColorRequest::Auto => auto_indexed_cf(rgba, false),
      ColorRequest::Optimized => auto_indexed_cf(rgba, true),
      ColorRequest::Explicit(cf) => cf,
    };
    validate_premultiply_option(cf, options.premultiply)?;
    let image = if cf.is_indexed() {
      rgba_to_indexed(rgba, cf, options.nema_gfx, normalize_transparent)?
    } else if cf.is_alpha_only() {
      rgba_to_alpha_only(rgba, cf)?
    } else if cf == ColorFormat::Al88 {
      rgba_to_al88(rgba)?
    } else if cf == ColorFormat::L8 {
      rgba_to_l8(rgba, options.background)?
    } else if cf.is_colormap() {
      rgba_to_colormap(rgba, cf, options.background, options.rgb565_dither)?
    } else {
      return Err(LvglError::InvalidColorFormat(cf.name().to_string()));
    };
    finalize_image(image, options)
  }

  pub fn from_data(cf: ColorFormat, w: u16, h: u16, data: Vec<u8>, stride: u16) -> Result<Self> {
    validate_image_dimensions_u16(w, h)?;
    let stride = if stride == 0 {
      validate_stride(default_stride(cf, w as usize))?
    } else {
      let s = validate_stride(stride as usize)?;
      let min = default_stride(cf, w as usize);
      if (s as usize) < min {
        return Err(LvglError::Parameter(format!(
          "stride is too small: {s}, minimal: {min}"
        )));
      }
      s
    };
    let expected = data_len(cf, w as usize, h as usize, stride as usize);
    if data.len() != expected {
      return Err(LvglError::Parameter(format!(
        "data length error got: {}, expect: {}",
        data.len(),
        expected
      )));
    }
    Ok(Self {
      cf,
      w,
      h,
      stride,
      flags: 0,
      data,
      premultiplied: false,
    })
  }

  pub fn from_bin(data: &[u8]) -> Result<Self> {
    let header = LvglHeader::parse(data)?;
    let payload = &data[12..];
    let raw = if header.flags & 0x08 != 0 {
      decompress_wrapped(payload, header.cf)?
    } else {
      payload.to_vec()
    };
    let mut image = Self::from_data(header.cf, header.w, header.h, raw, header.stride)?;
    image.flags = header.flags;
    image.premultiplied = header.flags & 0x01 != 0;
    Ok(image)
  }

  pub fn adjust_stride_align(&mut self, align: usize) -> Result<()> {
    if align == 0 {
      return Err(LvglError::Parameter("align must be at least 1".to_string()));
    }
    let new_stride = align_to(default_stride(self.cf, self.w as usize), align)?;
    self.adjust_stride(new_stride)
  }

  pub fn adjust_stride(&mut self, new_stride: usize) -> Result<()> {
    let new_stride = validate_stride(new_stride)? as usize;
    let old_stride = self.stride as usize;
    if new_stride == old_stride {
      return Ok(());
    }
    let min_stride = default_stride(self.cf, self.w as usize);
    if new_stride < min_stride {
      return Err(LvglError::Parameter(format!(
        "stride is too small: {new_stride}, minimal: {min_stride}"
      )));
    }
    let palette_size = self.cf.ncolors() * 4;
    let h = self.h as usize;
    let mut out = Vec::with_capacity(data_len(self.cf, self.w as usize, h, new_stride));
    out.extend_from_slice(&self.data[..palette_size]);
    let color_len = old_stride * h;
    change_stride(
      &self.data[palette_size..palette_size + color_len],
      h,
      old_stride,
      new_stride,
      &mut out,
    );
    if self.cf == ColorFormat::Rgb565A8 {
      change_stride(
        &self.data[palette_size + color_len..],
        h,
        old_stride / 2,
        new_stride / 2,
        &mut out,
      );
    }
    self.stride = new_stride as u16;
    self.data = out;
    Ok(())
  }

  pub fn premultiply(&mut self) -> Result<()> {
    if self.premultiplied {
      return Err(LvglError::Parameter(
        "image already pre-multiplied".to_string(),
      ));
    }
    if !self.cf.has_alpha() {
      return Err(LvglError::Parameter(format!(
        "image has no alpha channel: {}",
        self.cf.name()
      )));
    }
    match self.cf {
      ColorFormat::Argb8888 => {
        // NOTE: The Python reference uses `>> 8` (divides by 256) which gives a max premultiplied
        // value of 254 for fully opaque pixels (255 * 255 >> 8 = 254). We use `/ 255` here for
        // mathematical correctness and consistency with the other formats in this function.
        let line_width = self.w as usize * 4;
        for y in 0..self.h as usize {
          let row = y * self.stride as usize;
          for i in (0..line_width).step_by(4) {
            let a = self.data[row + i + 3] as u32;
            self.data[row + i] = (self.data[row + i] as u32 * a / 255) as u8;
            self.data[row + i + 1] = (self.data[row + i + 1] as u32 * a / 255) as u8;
            self.data[row + i + 2] = (self.data[row + i + 2] as u32 * a / 255) as u8;
          }
        }
      }
      ColorFormat::Rgb565A8 => {
        let line_width = self.w as usize * 2;
        let color_plane = self.stride as usize * self.h as usize;
        for y in 0..self.h as usize {
          let rgb_row = y * self.stride as usize;
          let alpha_row = color_plane + y * (self.stride as usize / 2);
          for i in (0..line_width).step_by(2) {
            let a = self.data[alpha_row + i / 2] as u32;
            let p = u16::from_le_bytes([self.data[rgb_row + i], self.data[rgb_row + i + 1]]);
            let r = (((p >> 11) & 0x1f) as u32 * a / 255) as u16;
            let g = (((p >> 5) & 0x3f) as u32 * a / 255) as u16;
            let b = ((p & 0x1f) as u32 * a / 255) as u16;
            self.data[rgb_row + i..rgb_row + i + 2]
              .copy_from_slice(&((r << 11) | (g << 5) | b).to_le_bytes());
          }
        }
      }
      ColorFormat::Argb8565 => {
        let line_width = self.w as usize * 3;
        for y in 0..self.h as usize {
          let row = y * self.stride as usize;
          for i in (0..line_width).step_by(3) {
            let a = self.data[row + i + 2] as u32;
            let p = (self.data[row + i + 1] as u16) << 8 | self.data[row + i] as u16;
            let r = (((p >> 11) & 0x1f) as u32 * a / 255) as u16;
            let g = (((p >> 5) & 0x3f) as u32 * a / 255) as u16;
            let b = ((p & 0x1f) as u32 * a / 255) as u16;
            let color = (r << 11) | (g << 5) | b;
            self.data[row + i..row + i + 2].copy_from_slice(&color.to_le_bytes());
          }
        }
      }
      cf if cf.is_indexed() => {
        // NOTE: The Python reference uses `>> 8` here; we use `/ 255` for correctness.
        for i in (0..cf.ncolors() * 4).step_by(4) {
          let a = self.data[i + 3] as u32;
          self.data[i] = (self.data[i] as u32 * a / 255) as u8;
          self.data[i + 1] = (self.data[i + 1] as u32 * a / 255) as u8;
          self.data[i + 2] = (self.data[i + 2] as u32 * a / 255) as u8;
        }
      }
      _ => {
        return Err(LvglError::Parameter(format!(
          "premultiply not supported for {}",
          self.cf.name()
        )));
      }
    }
    self.premultiplied = true;
    Ok(())
  }

  pub fn to_bin(&self, compress: CompressMethod) -> Result<Vec<u8>> {
    let mut flags = 0u16;
    if compress != CompressMethod::None {
      flags |= 0x08;
    }
    if self.premultiplied {
      flags |= 0x01;
    }
    let mut out = LvglHeader {
      cf: self.cf,
      flags,
      w: self.w,
      h: self.h,
      stride: self.stride,
    }
    .to_bytes();
    out.extend_from_slice(&compress_wrapped(self.cf, compress, &self.data)?);
    Ok(out)
  }

  pub fn to_rgba_image(&self) -> Result<RgbaImage> {
    let mut clone = self.clone();
    clone.adjust_stride_align(1)?;
    unpack_to_rgba(&clone)
  }

  pub fn to_png_bytes(&self) -> Result<Vec<u8>> {
    let rgba = self.to_rgba_image()?;
    let mut cursor = std::io::Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(rgba).write_to(&mut cursor, ImageFormat::Png)?;
    Ok(cursor.into_inner())
  }
}

#[derive(Clone, Copy, Debug)]
struct LvglHeader {
  cf: ColorFormat,
  flags: u16,
  w: u16,
  h: u16,
  stride: u16,
}

impl LvglHeader {
  fn parse(data: &[u8]) -> Result<Self> {
    if data.len() < 12 {
      return Err(LvglError::Format("invalid header length".to_string()));
    }
    if data[0] != 0x19 {
      return Err(LvglError::Format(format!(
        "invalid magic: 0x{:02x}",
        data[0]
      )));
    }
    Ok(Self {
      cf: ColorFormat::from_byte(data[1])?,
      flags: u16::from_le_bytes([data[2], data[3]]),
      w: u16::from_le_bytes([data[4], data[5]]),
      h: u16::from_le_bytes([data[6], data[7]]),
      stride: u16::from_le_bytes([data[8], data[9]]),
    })
  }

  fn to_bytes(self) -> Vec<u8> {
    let mut out = Vec::with_capacity(12);
    out.push(0x19);
    out.push(self.cf as u8);
    out.extend_from_slice(&self.flags.to_le_bytes());
    out.extend_from_slice(&self.w.to_le_bytes());
    out.extend_from_slice(&self.h.to_le_bytes());
    out.extend_from_slice(&self.stride.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
  }
}

/// Encode image bytes as a complete LVGL binary resource.
pub fn image_to_bin(input: &[u8], options: ConvertOptions) -> Result<Vec<u8>> {
  let image = LvglImage::from_encoded(input, options)?;
  image.to_bin(options.compress)
}

/// Generate C source using an explicit, valid C identifier.
/// Use [generate_c_symbol] to derive one from a filename if needed.
pub fn image_to_c(input: &[u8], symbol: &str, options: ConvertOptions) -> Result<String> {
  validate_c_identifier(symbol)?;
  let image = LvglImage::from_encoded(input, options)?;
  image.to_c_array(symbol, options.compress)
}

/// Decode a resource into a PNG file in memory.
pub fn lvgl_to_png(input: &[u8], format: InputFormat) -> Result<Vec<u8>> {
  parse_lvgl(input, format)?.to_png_bytes()
}
/// Decode a resource into tightly packed RGBA8 pixels in row-major order.
pub fn lvgl_to_rgba(input: &[u8], format: InputFormat) -> Result<Vec<u8>> {
  Ok(parse_lvgl(input, format)?.to_rgba_image()?.into_raw())
}
/// Read dimensions and format in one parse.
pub fn lvgl_info(input: &[u8], format: InputFormat) -> Result<ImageInfo> {
  let image = parse_lvgl(input, format)?;
  Ok(ImageInfo {
    width: image.w,
    height: image.h,
    cf: image.cf,
    stride: image.stride,
    compressed: image.flags & 8 != 0,
    premultiplied: image.is_premultiplied(),
  })
}
fn parse_lvgl(input: &[u8], format: InputFormat) -> Result<LvglImage> {
  if format == InputFormat::CArray {
    #[cfg(not(target_arch = "wasm32"))]
    {
      let source = std::str::from_utf8(input)
        .map_err(|_| LvglError::Format("C input is not valid UTF-8".to_string()))?;
      LvglImage::from_c_array(source)
    }
    #[cfg(target_arch = "wasm32")]
    {
      let _ = input;
      Err(LvglError::Format(
        "C array parsing is not supported on WASM target".to_string(),
      ))
    }
  } else {
    LvglImage::from_bin(input)
  }
}

fn rgba_to_alpha_only(rgba: &RgbaImage, cf: ColorFormat) -> Result<LvglImage> {
  let mut values = Vec::with_capacity((rgba.width() * rgba.height()) as usize);
  let shift = 8 - cf.bpp();
  let mask = (1u8 << cf.bpp()) - 1;
  for pixel in rgba.pixels() {
    values.push(if cf == ColorFormat::A8 {
      pixel[3]
    } else {
      (pixel[3] >> shift) & mask
    });
  }
  let mut data = Vec::new();
  if cf == ColorFormat::A8 {
    data = values;
  } else {
    pack_indices(&values, cf.bpp(), rgba.width() as usize, &mut data);
  }
  LvglImage::from_data(cf, rgba.width() as u16, rgba.height() as u16, data, 0)
}

fn rgba_to_al88(rgba: &RgbaImage) -> Result<LvglImage> {
  let mut data = Vec::with_capacity((rgba.width() * rgba.height() * 2) as usize);
  for p in rgba.pixels() {
    data.push(luma_srgb(p[0], p[1], p[2]));
    data.push(p[3]);
  }
  LvglImage::from_data(
    ColorFormat::Al88,
    rgba.width() as u16,
    rgba.height() as u16,
    data,
    0,
  )
}

fn rgba_to_l8(rgba: &RgbaImage, background: u32) -> Result<LvglImage> {
  let mut data = Vec::with_capacity((rgba.width() * rgba.height()) as usize);
  for p in rgba.pixels() {
    let (r, g, b, _) = color_pre_multiply(p[0], p[1], p[2], p[3], background);
    data.push(luma_srgb(r, g, b));
  }
  LvglImage::from_data(
    ColorFormat::L8,
    rgba.width() as u16,
    rgba.height() as u16,
    data,
    0,
  )
}

fn rgba_to_colormap(
  rgba: &RgbaImage,
  cf: ColorFormat,
  background: u32,
  dither: bool,
) -> Result<LvglImage> {
  let mut data = Vec::new();
  let mut alpha = Vec::new();
  for (x, y, p) in rgba.enumerate_pixels() {
    let mut r = p[0];
    let mut g = p[1];
    let mut b = p[2];
    let a = p[3];
    if dither
      && matches!(
        cf,
        ColorFormat::Rgb565
          | ColorFormat::Rgb565Swapped
          | ColorFormat::Rgb565A8
          | ColorFormat::Argb8565
      )
    {
      let id = (((y as usize) & 7) << 3) + ((x as usize) & 7);
      r = r.saturating_add(RED_THRESH[id]) & 0xf8;
      g = g.saturating_add(GREEN_THRESH[id]) & 0xfc;
      b = b.saturating_add(BLUE_THRESH[id]) & 0xf8;
    }
    match cf {
      ColorFormat::Argb8888 => data.extend_from_slice(&[b, g, r, a]),
      ColorFormat::Argb8888Premultiplied => data.extend_from_slice(&[
        (b as u16 * a as u16 / 255) as u8,
        (g as u16 * a as u16 / 255) as u8,
        (r as u16 * a as u16 / 255) as u8,
        a,
      ]),
      ColorFormat::Xrgb8888 => {
        let (r, g, b, _) = color_pre_multiply(r, g, b, a, background);
        data.extend_from_slice(&[b, g, r, 0xff]);
      }
      ColorFormat::Rgb888 => {
        let (r, g, b, _) = color_pre_multiply(r, g, b, a, background);
        data.extend_from_slice(&[b, g, r]);
      }
      ColorFormat::Rgb565 | ColorFormat::Rgb565Swapped => {
        let (r, g, b, _) = color_pre_multiply(r, g, b, a, background);
        let color = rgb565(r, g, b);
        if cf == ColorFormat::Rgb565 {
          data.extend_from_slice(&color.to_le_bytes());
        } else {
          data.extend_from_slice(&color.to_be_bytes());
        }
      }
      ColorFormat::Rgb565A8 => {
        data.extend_from_slice(&rgb565(r, g, b).to_le_bytes());
        alpha.push(a);
      }
      ColorFormat::Argb8565 => {
        data.extend_from_slice(&rgb565(r, g, b).to_le_bytes());
        data.push(a);
      }
      _ => return Err(LvglError::InvalidColorFormat(cf.name().to_string())),
    }
  }
  if cf == ColorFormat::Rgb565A8 {
    data.extend_from_slice(&alpha);
  }
  LvglImage::from_data(cf, rgba.width() as u16, rgba.height() as u16, data, 0)
}

fn unpack_to_rgba(img: &LvglImage) -> Result<RgbaImage> {
  let w = img.w as usize;
  let h = img.h as usize;
  let stride = img.stride as usize;
  let mut out = Vec::with_capacity(w * h * 4);
  if img.cf.is_indexed() {
    let palette_size = img.cf.ncolors() * 4;
    let palette = &img.data[..palette_size];
    let indexes = unpack_packed(&img.data[palette_size..], img.cf.bpp(), w, h, stride, false);
    for idx in indexes {
      let p = idx as usize * 4;
      out.extend_from_slice(&[palette[p + 2], palette[p + 1], palette[p], palette[p + 3]]);
    }
  } else if img.cf.is_alpha_only() {
    let values = unpack_packed(&img.data, img.cf.bpp(), w, h, stride, true);
    for a in values {
      out.extend_from_slice(&[0, 0, 0, a]);
    }
  } else {
    match img.cf {
      ColorFormat::L8 => {
        for y in 0..h {
          let row = y * stride;
          for x in 0..w {
            let l = img.data[row + x];
            out.extend_from_slice(&[l, l, l, 255]);
          }
        }
      }
      ColorFormat::Al88 => {
        for y in 0..h {
          let row = y * stride;
          for x in 0..w {
            let l = img.data[row + x * 2];
            let a = img.data[row + x * 2 + 1];
            out.extend_from_slice(&[l, l, l, a]);
          }
        }
      }
      ColorFormat::Rgb565 | ColorFormat::Rgb565Swapped => {
        for y in 0..h {
          let row = y * stride;
          for x in 0..w {
            let i = row + x * 2;
            let color = if img.cf == ColorFormat::Rgb565 {
              u16::from_le_bytes([img.data[i], img.data[i + 1]])
            } else {
              u16::from_be_bytes([img.data[i], img.data[i + 1]])
            };
            let [r, g, b] = unpack_rgb565(color);
            out.extend_from_slice(&[r, g, b, 255]);
          }
        }
      }
      ColorFormat::Rgb888 => {
        for y in 0..h {
          let row = y * stride;
          for x in 0..w {
            let i = row + x * 3;
            out.extend_from_slice(&[img.data[i + 2], img.data[i + 1], img.data[i], 255]);
          }
        }
      }
      ColorFormat::Argb8888 | ColorFormat::Xrgb8888 | ColorFormat::Argb8888Premultiplied => {
        // Stored layout: [B, G, R, A].  Copy as straight RGBA for now; if the image carries
        // premultiplied data (flag or ARGB8888_PREMULTIPLIED format) it will be un-premultiplied
        // in the post-processing step below.
        //
        // NOTE: The Python reference applies another round of alpha multiplication when decoding
        // ARGB8888_PREMULTIPLIED (effectively double-multiplying the already-premultiplied channels),
        // which may not produce the intended straight-alpha result. We un-premultiply instead to
        // recover straight-alpha RGBA for standard PNG/RGBA output.
        for y in 0..h {
          let row = y * stride;
          for x in 0..w {
            let i = row + x * 4;
            out.extend_from_slice(&[
              img.data[i + 2],
              img.data[i + 1],
              img.data[i],
              img.data[i + 3],
            ]);
          }
        }
      }
      ColorFormat::Argb8565 => {
        for y in 0..h {
          let row = y * stride;
          for x in 0..w {
            let i = row + x * 3;
            let [r, g, b] = unpack_rgb565(u16::from_le_bytes([img.data[i], img.data[i + 1]]));
            out.extend_from_slice(&[r, g, b, img.data[i + 2]]);
          }
        }
      }
      ColorFormat::Rgb565A8 => {
        let alpha_plane = stride * h;
        for y in 0..h {
          let rgb_row = y * stride;
          let alpha_row = alpha_plane + y * (stride / 2);
          for x in 0..w {
            let i = rgb_row + x * 2;
            let [r, g, b] = unpack_rgb565(u16::from_le_bytes([img.data[i], img.data[i + 1]]));
            out.extend_from_slice(&[r, g, b, img.data[alpha_row + x]]);
          }
        }
      }
      _ => return Err(LvglError::InvalidColorFormat(img.cf.name().to_string())),
    }
  }

  // Un-premultiply to recover straight-alpha RGBA that PNG viewers and standard RGBA buffers
  // expect.  This applies when:
  //   - img.premultiplied is true  — any format whose RGB was explicitly premultiplied via the
  //     LV_IMAGE_FLAGS_PREMULTIPLIED flag (ARGB8888, indexed, ARGB8565, RGB565A8, …)
  //   - cf == Argb8888Premultiplied — this format always stores premultiplied RGB regardless of
  //     the flag
  //
  // The inverse formula is:  channel_straight = channel_premult * 255 / alpha  (rounded)
  // For alpha == 0 all channels are set to 0 (fully transparent, RGB is undefined).
  // For alpha == 255 the operation is a no-op.
  if img.is_premultiplied() {
    for pixel in out.as_chunks_mut::<4>().0 {
      let a = pixel[3];
      if a == 0 {
        pixel[0] = 0;
        pixel[1] = 0;
        pixel[2] = 0;
      } else if a < 255 {
        let a32 = a as u32;
        pixel[0] = ((pixel[0] as u32 * 255 + a32 / 2) / a32).min(255) as u8;
        pixel[1] = ((pixel[1] as u32 * 255 + a32 / 2) / a32).min(255) as u8;
        pixel[2] = ((pixel[2] as u32 * 255 + a32 / 2) / a32).min(255) as u8;
      }
    }
  }

  ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(img.w as u32, img.h as u32, out)
    .ok_or_else(|| LvglError::Format("failed to build output image".to_string()))
}

fn default_stride(cf: ColorFormat, w: usize) -> usize {
  (w * cf.bpp()).div_ceil(8)
}

fn data_len(cf: ColorFormat, w: usize, h: usize, stride: usize) -> usize {
  let mut len = if cf.is_indexed() && w * h > 0 {
    cf.ncolors() * 4
  } else {
    0
  };
  len += stride * h;
  if cf == ColorFormat::Rgb565A8 {
    len += (stride / 2) * h;
  }
  len
}

fn align_to(value: usize, align: usize) -> Result<usize> {
  let rem = value % align;
  if rem == 0 {
    return Ok(value);
  }
  value.checked_add(align - rem).ok_or_else(|| {
    LvglError::Parameter(format!(
      "stride alignment overflow: value {value}, align {align}"
    ))
  })
}

fn change_stride(data: &[u8], h: usize, old_stride: usize, new_stride: usize, out: &mut Vec<u8>) {
  for y in 0..h {
    let row = &data[y * old_stride..(y + 1) * old_stride];
    out.extend_from_slice(&row[..old_stride.min(new_stride)]);
    if new_stride > old_stride {
      out.resize(out.len() + new_stride - old_stride, 0);
    }
  }
}

fn packed_len(count: usize, bpp: usize) -> usize {
  (count * bpp).div_ceil(8)
}

fn pack_indices(values: &[u8], bpp: usize, w: usize, out: &mut Vec<u8>) {
  let mask = (1u16 << bpp) - 1;
  for row in values.chunks(w) {
    let mut byte = 0u8;
    let mut used = 0usize;
    for value in row {
      byte |= (((*value as u16) & mask) as u8) << (8 - bpp - used);
      used += bpp;
      if used == 8 {
        out.push(byte);
        byte = 0;
        used = 0;
      }
    }
    if used != 0 {
      out.push(byte);
    }
  }
}

fn unpack_packed(
  data: &[u8],
  bpp: usize,
  w: usize,
  h: usize,
  stride: usize,
  alpha_extend: bool,
) -> Vec<u8> {
  if bpp == 8 {
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
      out.extend_from_slice(&data[y * stride..y * stride + w]);
    }
    return out;
  }
  let mut out = Vec::with_capacity(w * h);
  let mask = (1u8 << bpp) - 1;
  for y in 0..h {
    let row = &data[y * stride..(y + 1) * stride];
    'byte_loop: for byte in row {
      for shift in (0..8).step_by(bpp).map(|s| 8 - bpp - s) {
        let value = (byte >> shift) & mask;
        out.push(if alpha_extend {
          bit_extend(value, bpp)
        } else {
          value
        });
        if out.len() % w == 0 {
          break 'byte_loop;
        }
      }
    }
  }
  out.truncate(w * h);
  out
}

fn finalize_image(mut image: LvglImage, options: ConvertOptions) -> Result<LvglImage> {
  if options.align == 0 {
    return Err(LvglError::Parameter("align must be at least 1".to_string()));
  }
  validate_premultiply_option(image.cf, options.premultiply)?;
  image.adjust_stride_align(options.align)?;
  if options.premultiply {
    image.premultiply()?;
  }
  Ok(image)
}

fn validate_image_dimensions_u32(w: u32, h: u32) -> Result<()> {
  if w == 0 || h == 0 {
    return Err(LvglError::Parameter(format!(
      "image dimensions must be at least 1x1, got {w}x{h}"
    )));
  }
  if w > u16::MAX as u32 || h > u16::MAX as u32 {
    return Err(LvglError::Parameter(format!(
      "image dimensions exceed LVGL header limits: {w}x{h} (max 65535x65535)"
    )));
  }
  Ok(())
}

fn validate_image_dimensions_u16(w: u16, h: u16) -> Result<()> {
  validate_image_dimensions_u32(w as u32, h as u32)
}

fn validate_stride(stride: usize) -> Result<u16> {
  u16::try_from(stride).map_err(|_| {
    LvglError::Parameter(format!(
      "stride exceeds LVGL header limit: {stride} bytes (max 65535)"
    ))
  })
}

fn validate_premultiply_option(cf: ColorFormat, premultiply: bool) -> Result<()> {
  if premultiply && !cf.supports_premultiply() {
    return Err(LvglError::Parameter(format!(
      "premultiply not supported for {}",
      cf.name()
    )));
  }
  Ok(())
}

fn bit_extend(value: u8, bpp: usize) -> u8 {
  if value == 0 {
    return 0;
  }
  let mut res = value;
  let mut now = bpp;
  while now < 8 {
    res |= value << (8 - now);
    now += bpp;
  }
  res
}

fn color_pre_multiply(r: u8, g: u8, b: u8, a: u8, background: u32) -> (u8, u8, u8, u8) {
  let bb = (background & 0xff) as u16;
  let bg = ((background >> 8) & 0xff) as u16;
  let br = ((background >> 16) & 0xff) as u16;
  let a16 = a as u16;
  (
    ((r as u16 * a16 + (255 - a16) * br) >> 8) as u8,
    ((g as u16 * a16 + (255 - a16) * bg) >> 8) as u8,
    ((b as u16 * a16 + (255 - a16) * bb) >> 8) as u8,
    a,
  )
}

fn luma_srgb(r: u8, g: u8, b: u8) -> u8 {
  fn srgb_to_linear(x: f64) -> f64 {
    if x < 0.04045 {
      x / 12.92
    } else {
      ((x + 0.055) / 1.055).powf(2.4)
    }
  }
  fn linear_to_srgb(y: f64) -> f64 {
    if y <= 0.0031308 {
      12.92 * y
    } else {
      1.055 * y.powf(1.0 / 2.4) - 0.055
    }
  }
  let y = 0.2126 * srgb_to_linear(r as f64 / 255.0)
    + 0.7152 * srgb_to_linear(g as f64 / 255.0)
    + 0.0722 * srgb_to_linear(b as f64 / 255.0);
  (linear_to_srgb(y) * 255.0).clamp(0.0, 255.0) as u8
}

fn rgb565(r: u8, g: u8, b: u8) -> u16 {
  ((r as u16 >> 3) << 11) | ((g as u16 >> 2) << 5) | (b as u16 >> 3)
}

fn unpack_rgb565(color: u16) -> [u8; 3] {
  [
    bit_extend(((color >> 11) & 0x1f) as u8, 5),
    bit_extend(((color >> 5) & 0x3f) as u8, 6),
    bit_extend((color & 0x1f) as u8, 5),
  ]
}

const RED_THRESH: [u8; 64] = [
  1, 7, 3, 5, 0, 8, 2, 6, 7, 1, 5, 3, 8, 0, 6, 2, 3, 5, 0, 8, 2, 6, 1, 7, 5, 3, 8, 0, 6, 2, 7, 1,
  0, 8, 2, 6, 1, 7, 3, 5, 8, 0, 6, 2, 7, 1, 5, 3, 2, 6, 1, 7, 3, 5, 0, 8, 6, 2, 7, 1, 5, 3, 8, 0,
];

const GREEN_THRESH: [u8; 64] = [
  1, 3, 2, 2, 3, 1, 2, 2, 2, 2, 0, 4, 2, 2, 4, 0, 3, 1, 2, 2, 1, 3, 2, 2, 2, 2, 4, 0, 2, 2, 0, 4,
  1, 3, 2, 2, 3, 1, 2, 2, 2, 2, 0, 4, 2, 2, 4, 0, 3, 1, 2, 2, 1, 3, 2, 2, 2, 2, 4, 0, 2, 2, 0, 4,
];

const BLUE_THRESH: [u8; 64] = [
  5, 3, 8, 0, 6, 2, 7, 1, 3, 5, 0, 8, 2, 6, 1, 7, 8, 0, 6, 2, 7, 1, 5, 3, 0, 8, 2, 6, 1, 7, 3, 5,
  6, 2, 7, 1, 5, 3, 8, 0, 2, 6, 1, 7, 3, 5, 0, 8, 7, 1, 5, 3, 8, 0, 6, 2, 1, 7, 3, 5, 0, 8, 2, 6,
];
