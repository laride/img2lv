#![doc = include_str!("../README.md")]
mod convert;
mod error;
mod format;

pub use convert::{image_to_bin, image_to_c, lvgl_info, lvgl_to_png, lvgl_to_rgba};
pub use error::{LvglError, Result};
pub use format::{
  ColorFormat, ColorRequest, CompressMethod, ConvertOptions, ImageInfo, InputFormat,
};
