use clap::{Args, Parser, Subcommand};
use img2lv::{ColorRequest, CompressMethod, ConvertOptions};
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(version, about)]
pub struct Cli {
  #[command(subcommand)]
  pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
  /// Convert images to LVGL binary or C resources
  Encode {
    #[command(flatten)]
    files: Files,
    #[arg(long, value_parser=["bin","c"])]
    format: Option<String>,
    /// C symbol for single-file C output
    #[arg(long)]
    name: Option<String>,
    /// LVGL color format, AUTO or OPTIMIZED
    #[arg(long, default_value="I8",value_parser=ColorRequest::parse)]
    cf: ColorRequest,
    #[arg(long,default_value="none",value_parser=["none","rle","lz4"])]
    compress: String,
    #[arg(long,default_value="1",value_parser=clap::value_parser!(u16).range(1..))]
    align: u16,
    /// RGB background in 0xRRGGBB notation
    #[arg(long,default_value="0x000000",value_parser=color)]
    background: u32,
    #[arg(long)]
    premultiply: bool,
    #[arg(long)]
    rgb565_dither: bool,
    #[arg(long)]
    nema_gfx: bool,
  },
  /// Decode LVGL .bin or .c resources into PNG or raw RGBA8
  Decode {
    #[command(flatten)]
    files: Files,
    #[arg(long,value_parser=["png","rgba"])]
    format: Option<String>,
  },
  /// Inspect LVGL .bin or .c resources
  Info {
    input: PathBuf,
    #[arg(long)]
    json: bool,
  },
}

#[derive(Args)]
pub struct Files {
  /// Input file or directory (recursive)
  pub input: PathBuf,
  /// Destination file or output directory for batch conversion
  #[arg(short, long)]
  pub output: PathBuf,
  /// Replace existing output files
  #[arg(long)]
  pub force: bool,
}

fn color(s: &str) -> Result<u32, String> {
  let value = s
    .strip_prefix("0x")
    .or_else(|| s.strip_prefix("0X"))
    .unwrap_or(s);
  u32::from_str_radix(value, 16)
    .ok()
    .filter(|n| *n <= 0xffffff)
    .ok_or_else(|| "expected 0xRRGGBB".into())
}

pub fn extension(path: &Path) -> String {
  path
    .extension()
    .unwrap_or_default()
    .to_string_lossy()
    .to_ascii_lowercase()
}

pub enum Action {
  Encode(ConvertOptions, Option<String>),
  Decode,
  Info(bool),
}
pub struct Job {
  pub input: PathBuf,
  pub output: Option<PathBuf>,
  pub force: bool,
  pub format: String,
  pub action: Action,
}

impl Command {
  pub fn resolve(self) -> Result<Job, String> {
    let (files, format, action) = match self {
      Self::Info { input, json } => {
        return Ok(Job {
          input,
          output: None,
          force: false,
          format: String::new(),
          action: Action::Info(json),
        })
      }
      Self::Decode { files, format } => (files, format, Action::Decode),
      Self::Encode {
        files,
        format,
        name,
        cf,
        compress,
        align,
        background,
        premultiply,
        rgb565_dither,
        nema_gfx,
      } => {
        let compress = match compress.as_str() {
          "rle" => CompressMethod::Rle,
          "lz4" => CompressMethod::Lz4,
          _ => CompressMethod::None,
        };
        (
          files,
          format,
          Action::Encode(
            ConvertOptions {
              cf,
              compress,
              align: align.into(),
              background,
              premultiply,
              rgb565_dither,
              nema_gfx,
            },
            name,
          ),
        )
      }
    };
    let batch = files.input.is_dir();
    let allowed = if matches!(action, Action::Decode) {
      ["png", "rgba"]
    } else {
      ["bin", "c"]
    };
    let format = format.unwrap_or_else(|| {
      if batch {
        allowed[0].into()
      } else {
        extension(&files.output)
      }
    });
    if !allowed.contains(&format.as_str()) {
      return Err(format!(
        "expected output format {} or {}",
        allowed[0], allowed[1]
      ));
    }
    if let Action::Encode(_, Some(name)) = &action {
      if batch || format != "c" {
        return Err("--name requires single-file C output".into());
      }
      if name.is_empty()
        || name.starts_with(|c: char| c.is_ascii_digit())
        || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
      {
        return Err("invalid C symbol".into());
      }
    }
    Ok(Job {
      input: files.input,
      output: Some(files.output),
      force: files.force,
      format,
      action,
    })
  }
}
