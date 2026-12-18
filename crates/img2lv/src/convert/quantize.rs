use super::*;
use png::{
  BitDepth as PngBitDepth, ColorType as PngColorType, Decoder as PngDecoder, Transformations,
};
use std::io::{BufReader, Cursor};
// ---------------------------------------------------------------------------
// Indexed color quantization using exoquant (pure Rust, WASM-compatible)
// ---------------------------------------------------------------------------

pub(super) fn rgba_to_indexed(
  rgba: &RgbaImage,
  cf: ColorFormat,
  nema_gfx: bool,
  normalize_transparent: bool,
) -> Result<LvglImage> {
  let capacity = cf.ncolors();
  let w = rgba.width() as usize;

  let pixels: Vec<exoquant::Color> = rgba
    .pixels()
    .map(|p| {
      let [r, g, b, a] = if normalize_transparent {
        normalize_transparent_pixel(p.0)
      } else {
        p.0
      };
      exoquant::Color::new(r, g, b, a)
    })
    .collect();

  let optimizer = exoquant::optimizer::KMeans;
  let ditherer = exoquant::ditherer::FloydSteinberg::new();
  let (pal, indexes) = exoquant::convert_to_indexed(&pixels, w, capacity, &optimizer, &ditherer);

  let mut palette: Vec<[u8; 4]> = pal.iter().map(|c| [c.r, c.g, c.b, c.a]).collect();
  while palette.len() < capacity {
    palette.push([255, 255, 255, 0]);
  }

  let mut data = Vec::with_capacity(capacity * 4 + packed_len(indexes.len(), cf.bpp()));
  for [r, g, b, a] in &palette {
    data.extend_from_slice(&[*b, *g, *r, *a]);
  }

  let indexes_u8: Vec<u8> = indexes.to_vec();

  if cf == ColorFormat::I8 {
    if nema_gfx {
      data.extend(indexes_u8.iter().map(|x| (x >> 4) | ((x & 0x0f) << 4)));
    } else {
      data.extend_from_slice(&indexes_u8);
    }
  } else {
    pack_indices(&indexes_u8, cf.bpp(), w, &mut data);
  }
  LvglImage::from_data(cf, rgba.width() as u16, rgba.height() as u16, data, 0)
}

pub(super) fn try_from_indexed_png(
  data: &[u8],
  options: &ConvertOptions,
) -> Result<Option<LvglImage>> {
  let mode = match options.cf {
    ColorRequest::Auto => IndexedPngMode::Auto,
    ColorRequest::Optimized => IndexedPngMode::Optimized,
    ColorRequest::Explicit(cf) if cf.is_indexed() => IndexedPngMode::Explicit(cf),
    ColorRequest::Explicit(_) => return Ok(None),
  };
  let Some(metadata) = parse_indexed_png_metadata(data)? else {
    return Ok(None);
  };

  let cursor = Cursor::new(data);
  let mut decoder = PngDecoder::new(BufReader::new(cursor));
  decoder.set_transformations(Transformations::IDENTITY);
  let mut reader = decoder
    .read_info()
    .map_err(|e| LvglError::Format(format!("png decode error: {e}")))?;
  let palette_len = metadata.palette_rgb.len() / 3;
  if palette_len == 0 {
    return Ok(None);
  }

  let mut raw = vec![
    0;
    reader.output_buffer_size().ok_or_else(|| {
      LvglError::Format("png indexed output buffer size overflow".to_string())
    })?
  ];
  let frame = reader
    .next_frame(&mut raw)
    .map_err(|e| LvglError::Format(format!("png decode error: {e}")))?;

  validate_image_dimensions_u32(frame.width, frame.height)?;
  let indexes = unpack_png_indices(
    &raw[..frame.buffer_size()],
    metadata.bit_depth,
    frame.width as usize,
    frame.height as usize,
  )?;
  let w = frame.width as u16;
  let h = frame.height as u16;
  let original = build_indexed_image_from_palette(
    w,
    h,
    indexed_cf_for_palette_len(palette_len),
    &metadata.palette_rgb,
    metadata.trns.as_deref(),
    &indexes,
    options.nema_gfx,
  )?;

  let image = match mode {
    // Match the Python reference for AUTO: preserve indexed PNG palette/indexes as-is
    // and only pick the LVGL indexed tier from the source palette length.
    IndexedPngMode::Auto => original,
    IndexedPngMode::Explicit(cf) => {
      if palette_len > cf.ncolors() {
        return Ok(None);
      }
      build_indexed_image_from_palette(
        w,
        h,
        cf,
        &metadata.palette_rgb,
        metadata.trns.as_deref(),
        &indexes,
        options.nema_gfx,
      )?
    }
    IndexedPngMode::Optimized => {
      let optimized = optimize_indexed_png_palette(
        w,
        h,
        &metadata.palette_rgb,
        metadata.trns.as_deref(),
        &indexes,
        options.nema_gfx,
      )?;
      if optimized.data.len() < original.data.len() {
        optimized
      } else {
        original
      }
    }
  };

  Ok(Some(image))
}

pub(super) fn auto_indexed_cf(rgba: &RgbaImage, normalize_transparent: bool) -> ColorFormat {
  let mut colors = Vec::<[u8; 4]>::new();
  for p in rgba.pixels() {
    let pixel = if normalize_transparent {
      normalize_transparent_pixel(p.0)
    } else {
      p.0
    };
    if !colors.contains(&pixel) {
      colors.push(pixel);
      if colors.len() > 16 {
        return ColorFormat::I8;
      }
    }
  }
  match colors.len() {
    0..=2 => ColorFormat::I1,
    3..=4 => ColorFormat::I2,
    5..=16 => ColorFormat::I4,
    _ => ColorFormat::I8,
  }
}

fn unpack_png_indices(data: &[u8], bit_depth: PngBitDepth, w: usize, h: usize) -> Result<Vec<u8>> {
  let bpp = match bit_depth {
    PngBitDepth::One => 1,
    PngBitDepth::Two => 2,
    PngBitDepth::Four => 4,
    PngBitDepth::Eight => 8,
    _ => {
      return Err(LvglError::Format(format!(
        "unsupported indexed png bit depth: {}",
        bit_depth as u8
      )))
    }
  };
  let stride = (w * bpp).div_ceil(8);
  Ok(unpack_packed(data, bpp, w, h, stride, false))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum IndexedPngMode {
  Auto,
  Optimized,
  Explicit(ColorFormat),
}

fn indexed_cf_for_palette_len(palette_len: usize) -> ColorFormat {
  match palette_len {
    0..=2 => ColorFormat::I1,
    3..=4 => ColorFormat::I2,
    5..=16 => ColorFormat::I4,
    _ => ColorFormat::I8,
  }
}

fn build_indexed_image_from_palette(
  w: u16,
  h: u16,
  cf: ColorFormat,
  palette_rgb: &[u8],
  trns: Option<&[u8]>,
  indexes: &[u8],
  nema_gfx: bool,
) -> Result<LvglImage> {
  let palette_len = palette_rgb.len() / 3;
  let mut palette = Vec::with_capacity(palette_len);
  for i in 0..palette_len {
    let base = i * 3;
    palette.push([
      palette_rgb[base],
      palette_rgb[base + 1],
      palette_rgb[base + 2],
      trns.and_then(|alpha| alpha.get(i)).copied().unwrap_or(0xff),
    ]);
  }
  build_indexed_image_from_entries(w, h, cf, &palette, indexes, nema_gfx)
}

fn build_indexed_image_from_entries(
  w: u16,
  h: u16,
  cf: ColorFormat,
  palette: &[[u8; 4]],
  indexes: &[u8],
  nema_gfx: bool,
) -> Result<LvglImage> {
  if palette.len() > cf.ncolors() {
    return Err(LvglError::Parameter(format!(
      "palette too large: {}, capacity: {}",
      palette.len(),
      cf.ncolors()
    )));
  }
  if let Some(&bad) = indexes.iter().find(|&&i| i as usize >= palette.len()) {
    return Err(LvglError::Format(format!(
      "png index out of palette range: {}",
      bad
    )));
  }

  let mut data = Vec::with_capacity(cf.ncolors() * 4 + packed_len(indexes.len(), cf.bpp()));
  for [r, g, b, a] in palette {
    data.extend_from_slice(&[*b, *g, *r, *a]);
  }
  while data.len() < cf.ncolors() * 4 {
    data.extend_from_slice(&[255, 255, 255, 0]);
  }

  if cf == ColorFormat::I8 {
    if nema_gfx {
      data.extend(indexes.iter().map(|x| (x >> 4) | ((x & 0x0f) << 4)));
    } else {
      data.extend_from_slice(indexes);
    }
  } else {
    pack_indices(indexes, cf.bpp(), w as usize, &mut data);
  }

  LvglImage::from_data(cf, w, h, data, 0)
}

fn optimize_indexed_png_palette(
  w: u16,
  h: u16,
  palette_rgb: &[u8],
  trns: Option<&[u8]>,
  indexes: &[u8],
  nema_gfx: bool,
) -> Result<LvglImage> {
  let palette_len = palette_rgb.len() / 3;
  let mut old_palette = Vec::with_capacity(palette_len);
  for i in 0..palette_len {
    let base = i * 3;
    old_palette.push([
      palette_rgb[base],
      palette_rgb[base + 1],
      palette_rgb[base + 2],
      trns.and_then(|alpha| alpha.get(i)).copied().unwrap_or(0xff),
    ]);
  }

  let mut new_palette = Vec::<[u8; 4]>::new();
  let mut remap = [0u8; 256];
  let mut seen = [false; 256];
  for &idx in indexes {
    let idx = idx as usize;
    if seen[idx] {
      continue;
    }
    let entry = *old_palette
      .get(idx)
      .ok_or_else(|| LvglError::Format(format!("png index out of palette range: {idx}")))?;
    // Fully transparent entries are visually interchangeable in rendered output, so
    // OPTIMIZED can merge them onto the first transparent palette entry without
    // changing the visible result.
    let key = if entry[3] == 0 { [0, 0, 0, 0] } else { entry };
    let mapped = new_palette
      .iter()
      .position(|candidate| {
        let candidate_key = if candidate[3] == 0 {
          [0, 0, 0, 0]
        } else {
          *candidate
        };
        candidate_key == key
      })
      .map(|pos| pos as u8)
      .unwrap_or_else(|| {
        new_palette.push(entry);
        (new_palette.len() - 1) as u8
      });
    remap[idx] = mapped;
    seen[idx] = true;
  }

  let remapped_indexes = indexes
    .iter()
    .map(|&idx| {
      if !seen[idx as usize] {
        Err(LvglError::Format(format!(
          "png index out of palette range: {}",
          idx
        )))
      } else {
        Ok(remap[idx as usize])
      }
    })
    .collect::<Result<Vec<_>>>()?;
  let cf = indexed_cf_for_palette_len(new_palette.len());
  build_indexed_image_from_entries(w, h, cf, &new_palette, &remapped_indexes, nema_gfx)
}

struct IndexedPngMetadata {
  bit_depth: PngBitDepth,
  palette_rgb: Vec<u8>,
  trns: Option<Vec<u8>>,
}

fn parse_indexed_png_metadata(data: &[u8]) -> Result<Option<IndexedPngMetadata>> {
  if !is_png(data) {
    return Ok(None);
  }
  if data.len() < 33 {
    return Err(LvglError::Format("png is too short".to_string()));
  }
  let ihdr_len = u32::from_be_bytes([data[8], data[9], data[10], data[11]]) as usize;
  if ihdr_len != 13 || &data[12..16] != b"IHDR" {
    return Err(LvglError::Format("png has invalid IHDR chunk".to_string()));
  }

  let bit_depth = PngBitDepth::from_u8(data[24])
    .ok_or_else(|| LvglError::Format(format!("unsupported png bit depth: {}", data[24])))?;
  if data[25] != PngColorType::Indexed as u8 {
    return Ok(None);
  }

  let mut pos = 8usize;
  let mut palette_rgb = None;
  let mut trns = None;
  while pos + 12 <= data.len() {
    let len = u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
    let typ = &data[pos + 4..pos + 8];
    let chunk_data_start = pos + 8;
    let chunk_data_end = chunk_data_start
      .checked_add(len)
      .ok_or_else(|| LvglError::Format("png chunk length overflow".to_string()))?;
    let chunk_end = chunk_data_end
      .checked_add(4)
      .ok_or_else(|| LvglError::Format("png chunk length overflow".to_string()))?;
    if chunk_end > data.len() {
      return Err(LvglError::Format(
        "png chunk extends past end of file".to_string(),
      ));
    }

    match typ {
      b"PLTE" => {
        let palette = &data[chunk_data_start..chunk_data_end];
        if palette.is_empty() {
          return Err(LvglError::Format(
            "indexed png palette is empty".to_string(),
          ));
        }
        if !palette.len().is_multiple_of(3) {
          return Err(LvglError::Format(
            "indexed png palette length is not divisible by 3".to_string(),
          ));
        }
        palette_rgb = Some(palette.to_vec());
      }
      b"tRNS" => {
        trns = Some(data[chunk_data_start..chunk_data_end].to_vec());
      }
      b"IDAT" | b"IEND" => break,
      _ => {}
    }

    pos = chunk_end;
  }

  Ok(palette_rgb.map(|palette_rgb| IndexedPngMetadata {
    bit_depth,
    palette_rgb,
    trns,
  }))
}

fn normalize_transparent_pixel([r, g, b, a]: [u8; 4]) -> [u8; 4] {
  // Normalize fully transparent pixels before palette quantization so invisible RGB differences
  // do not consume multiple palette entries. The Python reference does not do this, but without
  // normalization a source image may end up with several distinct "transparent colors" that are
  // visually identical.
  if a == 0 {
    [0, 0, 0, 0]
  } else {
    [r, g, b, a]
  }
}

fn is_png(data: &[u8]) -> bool {
  data.len() >= 8 && data[..8] == [137, 80, 78, 71, 13, 10, 26, 10]
}
