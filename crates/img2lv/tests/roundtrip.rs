use img2lv::*;

#[test]
fn compressed_c_and_bin_have_identical_pixels_and_metadata() {
  let source = b"P6\n2 1\n255\n\xff\0\0\0\xff\0";
  for compress in [
    CompressMethod::None,
    CompressMethod::Rle,
    CompressMethod::Lz4,
  ] {
    let options = ConvertOptions {
      cf: ColorRequest::Explicit(ColorFormat::Argb8888),
      align: 16,
      compress,
      premultiply: true,
      ..Default::default()
    };
    let bin = image_to_bin(source, options).unwrap();
    let c = image_to_c(source, "icon", options).unwrap();
    let info = lvgl_info(&bin, InputFormat::Bin).unwrap();
    assert_eq!((info.width, info.height, info.stride), (2, 1, 16));
    assert!(info.premultiplied);
    assert_eq!(info.compressed, compress != CompressMethod::None);
    assert_eq!(lvgl_info(c.as_bytes(), InputFormat::CArray).unwrap(), info);
    for (data, fmt) in [
      (&bin[..], InputFormat::Bin),
      (c.as_bytes(), InputFormat::CArray),
    ] {
      assert_eq!(
        lvgl_to_rgba(data, fmt).unwrap(),
        [255, 0, 0, 255, 0, 255, 0, 255]
      );
      assert!(lvgl_to_png(data, fmt).unwrap().starts_with(b"\x89PNG"));
    }
  }
}

#[test]
fn invalid_resources_return_errors() {
  for fmt in [InputFormat::Bin, InputFormat::CArray] {
    assert!(lvgl_info(b"bad", fmt).is_err());
    assert!(lvgl_to_rgba(b"bad", fmt).is_err());
  }
}

#[test]
fn explicit_symbols_are_never_rewritten() {
  let source = b"P6\n1 1\n255\n\xff\0\0";
  for name in ["for", "_Atomic", "constexpr", "2icon", "bad-name", ""] {
    assert!(matches!(
      image_to_c(source, name, Default::default()),
      Err(LvglError::Parameter(_))
    ));
  }
  assert!(image_to_c(source, "int.ppm", Default::default()).is_err());
  assert!(image_to_c(source, "Int_2", Default::default()).is_ok());
}

#[test]
fn metadata_distinguishes_straight_and_intrinsically_premultiplied_pixels() {
  let source = b"P6\n1 1\n255\n\xff\0\0";
  for (cf, expected) in [
    (ColorFormat::Argb8888, false),
    (ColorFormat::Argb8888Premultiplied, true),
  ] {
    let options = ConvertOptions {
      cf: ColorRequest::Explicit(cf),
      ..Default::default()
    };
    let bin = image_to_bin(source, options).unwrap();
    let c = image_to_c(source, "icon", options).unwrap();
    let info = lvgl_info(&bin, InputFormat::Bin).unwrap();
    assert_eq!(info.premultiplied, expected);
    assert_eq!(lvgl_info(c.as_bytes(), InputFormat::CArray).unwrap(), info);
  }
}

#[test]
fn automatic_symbols_are_portable_and_stable() {
  for (file, symbol) in [
    (r"C:\icons\logo.dark.png", "logo_dark"),
    ("icon-name.png", "icon_name"),
    ("my icon.png", "my_icon"),
    ("int.png", "img_int"),
    ("123.png", "img_123"),
  ] {
    assert_eq!(generate_c_symbol(file), symbol);
  }
  let icon = generate_c_symbol("图标.png");
  assert_eq!(icon, generate_c_symbol("icons/图标.jpg"));
  assert_ne!(icon, generate_c_symbol("按钮.png"));
  for name in [icon, generate_c_symbol(""), generate_c_symbol("☆.png")] {
    assert!(name.starts_with("img_"));
    validate_c_identifier(&name).unwrap();
  }
}
