use crate::{LvglError, Result};
/// Concrete LVGL v9 pixel formats.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum ColorFormat {
  Unknown = 0x00,
  Raw = 0x01,
  RawAlpha = 0x02,
  L8 = 0x06,
  I1 = 0x07,
  I2 = 0x08,
  I4 = 0x09,
  I8 = 0x0A,
  A1 = 0x0B,
  A2 = 0x0C,
  A4 = 0x0D,
  A8 = 0x0E,
  Rgb888 = 0x0F,
  Argb8888 = 0x10,
  Xrgb8888 = 0x11,
  Rgb565 = 0x12,
  Argb8565 = 0x13,
  Rgb565A8 = 0x14,
  Al88 = 0x15,
  Argb8888Premultiplied = 0x1A,
  Rgb565Swapped = 0x1B,
}

impl ColorFormat {
  pub fn parse(value: &str) -> Result<Self> {
    let normalized = value.trim().to_ascii_uppercase();
    let cf = match normalized.as_str() {
      "UNKNOWN" => Self::Unknown,
      "RAW" => Self::Raw,
      "RAW_ALPHA" => Self::RawAlpha,
      "L8" => Self::L8,
      "I1" => Self::I1,
      "I2" => Self::I2,
      "I4" => Self::I4,
      "I8" => Self::I8,
      "A1" => Self::A1,
      "A2" => Self::A2,
      "A4" => Self::A4,
      "A8" => Self::A8,
      "AL88" => Self::Al88,
      "ARGB8888" => Self::Argb8888,
      "XRGB8888" => Self::Xrgb8888,
      "RGB565" => Self::Rgb565,
      "RGB565_SWAPPED" => Self::Rgb565Swapped,
      "RGB565A8" => Self::Rgb565A8,
      "ARGB8565" => Self::Argb8565,
      "RGB888" => Self::Rgb888,
      "ARGB8888_PREMULTIPLIED" => Self::Argb8888Premultiplied,
      _ => return Err(LvglError::InvalidColorFormat(value.to_string())),
    };
    Ok(cf)
  }

  pub fn from_byte(value: u8) -> Result<Self> {
    let cf = match value & 0x1f {
      0x00 => Self::Unknown,
      0x01 => Self::Raw,
      0x02 => Self::RawAlpha,
      0x06 => Self::L8,
      0x07 => Self::I1,
      0x08 => Self::I2,
      0x09 => Self::I4,
      0x0A => Self::I8,
      0x0B => Self::A1,
      0x0C => Self::A2,
      0x0D => Self::A4,
      0x0E => Self::A8,
      0x0F => Self::Rgb888,
      0x10 => Self::Argb8888,
      0x11 => Self::Xrgb8888,
      0x12 => Self::Rgb565,
      0x13 => Self::Argb8565,
      0x14 => Self::Rgb565A8,
      0x15 => Self::Al88,
      0x1A => Self::Argb8888Premultiplied,
      0x1B => Self::Rgb565Swapped,
      _ => return Err(LvglError::InvalidColorFormat(format!("0x{value:02x}"))),
    };
    Ok(cf)
  }

  pub fn name(self) -> &'static str {
    match self {
      Self::Unknown => "UNKNOWN",
      Self::Raw => "RAW",
      Self::RawAlpha => "RAW_ALPHA",
      Self::L8 => "L8",
      Self::I1 => "I1",
      Self::I2 => "I2",
      Self::I4 => "I4",
      Self::I8 => "I8",
      Self::A1 => "A1",
      Self::A2 => "A2",
      Self::A4 => "A4",
      Self::A8 => "A8",
      Self::Rgb888 => "RGB888",
      Self::Argb8888 => "ARGB8888",
      Self::Xrgb8888 => "XRGB8888",
      Self::Rgb565 => "RGB565",
      Self::Argb8565 => "ARGB8565",
      Self::Rgb565A8 => "RGB565A8",
      Self::Al88 => "AL88",
      Self::Argb8888Premultiplied => "ARGB8888_PREMULTIPLIED",
      Self::Rgb565Swapped => "RGB565_SWAPPED",
    }
  }

  pub fn bpp(self) -> usize {
    match self {
      Self::I1 | Self::A1 => 1,
      Self::I2 | Self::A2 => 2,
      Self::I4 | Self::A4 => 4,
      Self::L8 | Self::I8 | Self::A8 => 8,
      Self::Al88 | Self::Rgb565 | Self::Rgb565Swapped | Self::Rgb565A8 => 16,
      Self::Rgb888 | Self::Argb8565 => 24,
      Self::Argb8888 | Self::Xrgb8888 | Self::Argb8888Premultiplied => 32,
      _ => 0,
    }
  }

  pub fn ncolors(self) -> usize {
    match self {
      Self::I1 => 2,
      Self::I2 => 4,
      Self::I4 => 16,
      Self::I8 => 256,
      _ => 0,
    }
  }

  pub fn has_alpha(self) -> bool {
    matches!(
      self,
      Self::I1
        | Self::I2
        | Self::I4
        | Self::I8
        | Self::A1
        | Self::A2
        | Self::A4
        | Self::A8
        | Self::Al88
        | Self::Argb8888
        | Self::Xrgb8888
        | Self::Argb8565
        | Self::Rgb565A8
        | Self::Argb8888Premultiplied
    )
  }

  pub fn supports_premultiply(self) -> bool {
    matches!(
      self,
      Self::I1 | Self::I2 | Self::I4 | Self::I8 | Self::Argb8888 | Self::Argb8565 | Self::Rgb565A8
    )
  }

  pub fn is_indexed(self) -> bool {
    self.ncolors() != 0
  }

  pub fn is_alpha_only(self) -> bool {
    matches!(self, Self::A1 | Self::A2 | Self::A4 | Self::A8)
  }

  pub fn is_colormap(self) -> bool {
    matches!(
      self,
      Self::Argb8888
        | Self::Rgb888
        | Self::Xrgb8888
        | Self::Rgb565A8
        | Self::Argb8565
        | Self::Rgb565
        | Self::Rgb565Swapped
        | Self::Argb8888Premultiplied
    )
  }
}

/// Select an indexed format automatically or request a specific format.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ColorRequest {
  Auto,
  Optimized,
  Explicit(ColorFormat),
}

impl ColorRequest {
  pub fn parse(value: &str) -> Result<Self> {
    let normalized = value.trim().to_ascii_uppercase();
    match normalized.as_str() {
      "AUTO" => Ok(Self::Auto),
      "OPTIMIZED" => Ok(Self::Optimized),
      _ => Ok(Self::Explicit(ColorFormat::parse(value)?)),
    }
  }
}

/// Compression method for the encoded pixel payload.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum CompressMethod {
  None = 0x00,
  Rle = 0x01,
  Lz4 = 0x02,
}

impl CompressMethod {
  pub fn from_u32(value: u32) -> Result<Self> {
    match value {
      0 => Ok(Self::None),
      1 => Ok(Self::Rle),
      2 => Ok(Self::Lz4),
      _ => Err(LvglError::InvalidCompression(value.to_string())),
    }
  }
}

/// Encoding settings. Defaults to uncompressed I8 with no padding.
#[derive(Clone, Copy, Debug)]
pub struct ConvertOptions {
  pub cf: ColorRequest,
  /// RGB background packed as 0xRRGGBB, black by default.
  pub background: u32,
  /// Positive row alignment in bytes, 1 by default.
  pub align: usize,
  /// Multiply RGB channels by alpha before encoding.
  pub premultiply: bool,
  pub compress: CompressMethod,
  /// Apply ordered dithering to RGB565 pixels.
  pub rgb565_dither: bool,
  /// Use the Nema GFX palette index layout.
  pub nema_gfx: bool,
}

impl Default for ConvertOptions {
  fn default() -> Self {
    Self {
      cf: ColorRequest::Explicit(ColorFormat::I8),
      background: 0,
      align: 1,
      premultiply: false,
      compress: CompressMethod::None,
      rgb565_dither: false,
      nema_gfx: false,
    }
  }
}

/// Representation of an LVGL resource supplied for decoding.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputFormat {
  Bin,
  CArray,
}

/// Metadata of a parsed LVGL image. Stride is measured in bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ImageInfo {
  pub width: u16,
  pub height: u16,
  pub cf: ColorFormat,
  pub stride: u16,
  pub compressed: bool,
  pub premultiplied: bool,
}
