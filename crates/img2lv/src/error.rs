use thiserror::Error;
pub type Result<T> = std::result::Result<T, LvglError>;

#[derive(Debug, Error)]
pub enum LvglError {
  #[error("invalid color format: {0}")]
  InvalidColorFormat(String),
  #[error("invalid compression method: {0}")]
  InvalidCompression(String),
  #[error("format error: {0}")]
  Format(String),
  #[error("parameter error: {0}")]
  Parameter(String),
  #[error("image error: {0}")]
  Image(#[from] image::ImageError),
  #[error("io error: {0}")]
  Io(#[from] std::io::Error),
  #[cfg(not(target_arch = "wasm32"))]
  #[error("regex error: {0}")]
  Regex(#[from] regex::Error),
}
