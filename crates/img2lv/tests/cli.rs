use std::{
  fs,
  path::Path,
  process::{Command, Output},
};
const PIXEL: &[u8] = b"P6\n1 1\n255\n\xff\0\0";

fn cli(dir: &Path, args: &[&str], code: i32) -> Output {
  let result = Command::new(env!("CARGO_BIN_EXE_img2lv"))
    .current_dir(dir)
    .args(args)
    .output()
    .unwrap();
  assert_eq!(result.status.code(), Some(code), "{result:?}");
  result
}

#[test]
fn batch_handles_failures_and_preserves_paths() {
  let dir = tempfile::tempdir().unwrap();
  let d = dir.path();
  fs::create_dir_all(d.join("in/icons")).unwrap();
  cli(d, &["encode", "in", "-o", "out"], 1);
  fs::write(d.join("in/bad.png"), b"bad").unwrap();
  fs::write(d.join("in/icons/red.ppm"), PIXEL).unwrap();
  let output = cli(
    d,
    &[
      "encode", "in", "-o", "out", "--format", "c", "--cf", "RGB565",
    ],
    1,
  );
  assert!(String::from_utf8_lossy(&output.stderr).contains("1 succeeded, 1 failed"));
  let result = cli(d, &["info", "out", "--json"], 0);
  let info: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
  assert_eq!(info[0]["cf"], "RGB565");
  cli(d, &["decode", "out", "-o", "pixels", "--format", "rgba"], 0);
  assert_eq!(
    fs::read(d.join("pixels/icons/red.rgba")).unwrap(),
    [255, 0, 0, 255]
  );
}

#[test]
fn preflight_and_overwrite_policy() {
  let dir = tempfile::tempdir().unwrap();
  let d = dir.path();
  fs::create_dir(d.join("in")).unwrap();
  for name in ["a-b.ppm", "a_b.ppm", "a-b.png"] {
    fs::write(d.join("in").join(name), PIXEL).unwrap();
  }
  cli(d, &["encode", "in", "-o", "out"], 1);
  fs::remove_file(d.join("in/a-b.png")).unwrap();
  cli(d, &["encode", "in", "-o", "out", "--format", "c"], 1);
  assert!(!d.join("out").exists());
  cli(d, &["encode", "in", "-o", "out", "--name", "x"], 2);
  fs::write(d.join("one.bin"), b"old").unwrap();
  cli(d, &["encode", "in/a-b.ppm", "-o", "one.bin"], 1);
  assert_eq!(fs::read(d.join("one.bin")).unwrap(), b"old");
  cli(d, &["encode", "in/a-b.ppm", "-o", "one.bin", "--force"], 0);
  assert_eq!(
    fs::read(d.join("one.bin")).unwrap(),
    img2lv::image_to_bin(PIXEL, Default::default()).unwrap()
  );
  cli(
    d,
    &[
      "encode",
      "in/a-b.ppm",
      "-o",
      "in/a-b.ppm",
      "--format",
      "bin",
      "--force",
    ],
    1,
  );
}

#[test]
fn file_directory_conflicts_abort_before_writing() {
  let dir = tempfile::tempdir().unwrap();
  let d = dir.path();
  fs::create_dir_all(d.join("in/icons.bin")).unwrap();
  fs::write(d.join("in/icons.ppm"), PIXEL).unwrap();
  fs::write(d.join("in/icons.bin/red.ppm"), PIXEL).unwrap();
  cli(d, &["encode", "in", "-o", "out"], 1);
  assert!(!d.join("out").exists());
}

#[test]
fn keyword_is_a_usage_error_before_writing() {
  let dir = tempfile::tempdir().unwrap();
  let d = dir.path();
  fs::write(d.join("icon.ppm"), PIXEL).unwrap();
  let result = cli(
    d,
    &["encode", "icon.ppm", "-o", "icon.c", "--name", "int"],
    2,
  );
  assert!(String::from_utf8_lossy(&result.stderr).contains("invalid C identifier"));
  assert!(!d.join("icon.c").exists());
}

#[test]
fn batch_skips_unsupported_formats_and_reports_intrinsic_premultiplication() {
  let dir = tempfile::tempdir().unwrap();
  let d = dir.path();
  fs::create_dir(d.join("in")).unwrap();
  fs::write(d.join("in/icon.ppm"), PIXEL).unwrap();
  for name in ["icon.TGA", "icon.avif"] {
    fs::write(d.join("in").join(name), []).unwrap();
  }
  cli(
    d,
    &[
      "encode",
      "in",
      "-o",
      "out",
      "--cf",
      "ARGB8888_PREMULTIPLIED",
    ],
    0,
  );
  let result = cli(d, &["info", "out", "--json"], 0);
  let rows: Vec<serde_json::Value> = serde_json::from_slice(&result.stdout).unwrap();
  assert_eq!(rows.len(), 1);
  assert_eq!(rows[0]["premultiplied"], true);
}

#[cfg(unix)]
#[test]
fn force_rejects_aliased_output_directories_before_writing() {
  let dir = tempfile::tempdir().unwrap();
  let d = dir.path();
  for sub in ["a", "b"] {
    let path = d.join("in").join(sub);
    fs::create_dir_all(&path).unwrap();
    fs::write(path.join("icon.ppm"), PIXEL).unwrap();
  }
  fs::create_dir_all(d.join("out/a")).unwrap();
  std::os::unix::fs::symlink("a", d.join("out/b")).unwrap();
  let dest = d.join("out/a/icon.bin");
  fs::write(&dest, b"original").unwrap();
  cli(d, &["encode", "in", "-o", "out", "--force"], 1);
  assert_eq!(fs::read(dest).unwrap(), b"original");
}

#[test]
fn only_automatically_repaired_symbols_warn() {
  let dir = tempfile::tempdir().unwrap();
  let d = dir.path();
  for (input, expected, warning) in [
    ("my-icon.ppm", "my_icon", false),
    ("my icon.ppm", "my_icon", true),
    ("for.ppm", "img_for", true),
  ] {
    fs::write(d.join(input), PIXEL).unwrap();
    let result = cli(d, &["encode", input, "-o", "icon.c", "--force"], 0);
    let err = String::from_utf8(result.stderr).unwrap();
    assert_eq!(err.contains("warning:"), warning);
    if warning {
      assert!(err.contains(input) && err.contains(expected));
    }
    assert!(fs::read_to_string(d.join("icon.c"))
      .unwrap()
      .contains(&format!("lv_image_dsc_t {expected} =")));
  }
  let result = cli(
    d,
    &["encode", "for.ppm", "-o", "custom.c", "--name", "custom"],
    0,
  );
  assert!(result.stderr.is_empty());
  assert!(fs::read_to_string(d.join("custom.c"))
    .unwrap()
    .contains("lv_image_dsc_t custom ="));
}
