use img2lv::{image_to_bin, ColorFormat, ColorRequest, ConvertOptions};

fn main() -> img2lv::Result<()> {
  let path = std::env::args_os().nth(1).expect("provide an input image");
  let input = std::fs::read(path)?;
  let data = image_to_bin(
    &input,
    ConvertOptions {
      cf: ColorRequest::Explicit(ColorFormat::Rgb565),
      ..Default::default()
    },
  )?;
  std::fs::write("image.bin", data)?;
  Ok(())
}
