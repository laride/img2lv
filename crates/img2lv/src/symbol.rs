use crate::{LvglError, Result};

/// Derive an ASCII C identifier from the final filename component.
/// Both Unix and Windows separators are recognized on every platform.
///
/// ```
/// use img2lv::generate_c_symbol;
/// assert_eq!(generate_c_symbol("icons/my-logo.png"), "my_logo");
/// assert_eq!(generate_c_symbol("123.png"), "img_123");
/// assert_eq!(generate_c_symbol("for.png"), "img_for");
/// ```
pub fn generate_c_symbol(filename: &str) -> String {
  let basename = filename.rsplit(['/', '\\']).next().unwrap_or_default();
  let stem = std::path::Path::new(basename)
    .file_stem()
    .and_then(|s| s.to_str())
    .unwrap_or_default();
  let mut symbol = stem.replace(['-', '.'], "_");
  if validate_c_identifier(&symbol).is_ok() {
    return symbol;
  }
  if !stem.bytes().any(|b| b.is_ascii_alphanumeric()) {
    // Stable FNV-1a over UTF-8 keeps non-Latin stems distinct across targets.
    let hash = stem.bytes().fold(0x811c9dc5u32, |h, b| {
      (h ^ u32::from(b)).wrapping_mul(0x01000193)
    });
    return format!("img_{hash:08x}");
  }
  symbol = stem
    .chars()
    .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
    .collect();
  if validate_c_identifier(&symbol).is_err() {
    symbol.insert_str(0, "img_");
  }
  symbol
}

/// Check that a generated variable name is an ASCII identifier and not a C keyword.
pub fn validate_c_identifier(name: &str) -> Result<()> {
  // C through C23, including the original underscore-prefixed spellings.
  const KEYWORDS: &[&str] = &[
    "alignas",
    "alignof",
    "auto",
    "bool",
    "break",
    "case",
    "char",
    "const",
    "constexpr",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extern",
    "false",
    "float",
    "for",
    "goto",
    "if",
    "inline",
    "int",
    "long",
    "nullptr",
    "register",
    "restrict",
    "return",
    "short",
    "signed",
    "sizeof",
    "static",
    "static_assert",
    "struct",
    "switch",
    "thread_local",
    "true",
    "typedef",
    "typeof",
    "typeof_unqual",
    "union",
    "unsigned",
    "void",
    "volatile",
    "while",
    "_Alignas",
    "_Alignof",
    "_Atomic",
    "_BitInt",
    "_Bool",
    "_Complex",
    "_Decimal32",
    "_Decimal64",
    "_Decimal128",
    "_Generic",
    "_Imaginary",
    "_Noreturn",
    "_Static_assert",
    "_Thread_local",
  ];
  if name.is_empty()
    || name.as_bytes()[0].is_ascii_digit()
    || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    || KEYWORDS.contains(&name)
  {
    return Err(LvglError::Parameter(format!(
      "invalid C identifier: {name:?}"
    )));
  }
  Ok(())
}
