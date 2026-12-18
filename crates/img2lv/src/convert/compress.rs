use super::{ColorFormat, CompressMethod, LvglError, Result};
use lz4_flex::block::{compress as lz4_compress, decompress as lz4_decompress};
pub(super) fn compress_wrapped(
  cf: ColorFormat,
  method: CompressMethod,
  data: &[u8],
) -> Result<Vec<u8>> {
  if method == CompressMethod::None {
    return Ok(data.to_vec());
  }
  let compressed = match method {
    CompressMethod::None => unreachable!(),
    CompressMethod::Rle => rle_compress(data, cf.bpp().div_ceil(8)),
    CompressMethod::Lz4 => lz4_compress(data),
  };
  let mut out = Vec::with_capacity(12 + compressed.len());
  out.extend_from_slice(&(method as u32).to_le_bytes());
  out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
  out.extend_from_slice(&(data.len() as u32).to_le_bytes());
  out.extend_from_slice(&compressed);
  Ok(out)
}

pub(super) fn decompress_wrapped(data: &[u8], cf: ColorFormat) -> Result<Vec<u8>> {
  if data.len() < 12 {
    return Err(LvglError::Format(
      "compressed payload is too short".to_string(),
    ));
  }
  let method = CompressMethod::from_u32(u32::from_le_bytes([data[0], data[1], data[2], data[3]]))?;
  let compressed_len = u32::from_le_bytes([data[4], data[5], data[6], data[7]]) as usize;
  let raw_len = u32::from_le_bytes([data[8], data[9], data[10], data[11]]) as usize;
  if data.len() < 12 + compressed_len {
    return Err(LvglError::Format(
      "compressed payload length mismatch".to_string(),
    ));
  }
  let payload = &data[12..12 + compressed_len];
  let out = match method {
    CompressMethod::None => payload.to_vec(),
    CompressMethod::Rle => rle_decompress(payload, cf.bpp().div_ceil(8), raw_len)?,
    CompressMethod::Lz4 => {
      lz4_decompress(payload, raw_len).map_err(|e| LvglError::Format(e.to_string()))?
    }
  };
  Ok(out)
}

fn rle_compress(data: &[u8], blksize: usize) -> Vec<u8> {
  let blksize = blksize.max(1);
  let mut padded = data.to_vec();
  let rem = padded.len() % blksize;
  if rem != 0 {
    padded.resize(padded.len() + blksize - rem, 0);
  }
  let mut out = Vec::new();
  let mut index = 0usize;
  while index < padded.len() {
    let repeat = repeat_count(&padded[index..], blksize);
    if repeat < 16 {
      let nonrepeat = nonrepeat_count(&padded[index..], blksize, 16);
      out.push(nonrepeat as u8 | 0x80);
      out.extend_from_slice(&padded[index..index + nonrepeat * blksize]);
      index += nonrepeat * blksize;
    } else {
      out.push(repeat as u8);
      out.extend_from_slice(&padded[index..index + blksize]);
      index += repeat * blksize;
    }
  }
  out
}

fn rle_decompress(data: &[u8], blksize: usize, raw_len: usize) -> Result<Vec<u8>> {
  let mut out = Vec::with_capacity(raw_len);
  let mut index = 0usize;
  while index < data.len() {
    let ctrl = data[index];
    index += 1;
    let count = (ctrl & 0x7f) as usize;
    if ctrl & 0x80 != 0 {
      let len = count * blksize;
      if index + len > data.len() {
        return Err(LvglError::Format("invalid RLE literal run".to_string()));
      }
      out.extend_from_slice(&data[index..index + len]);
      index += len;
    } else {
      if index + blksize > data.len() {
        return Err(LvglError::Format("invalid RLE repeated run".to_string()));
      }
      let block = &data[index..index + blksize];
      for _ in 0..count {
        out.extend_from_slice(block);
      }
      index += blksize;
    }
  }
  out.truncate(raw_len);
  Ok(out)
}

fn repeat_count(data: &[u8], blksize: usize) -> usize {
  if data.len() < blksize {
    return 0;
  }
  let first = &data[..blksize];
  let mut count = 0usize;
  for chunk in data.chunks_exact(blksize) {
    if chunk == first {
      count += 1;
      if count == 127 {
        break;
      }
    } else {
      break;
    }
  }
  count
}

fn nonrepeat_count(data: &[u8], blksize: usize, threshold: usize) -> usize {
  if data.len() < blksize {
    return 0;
  }
  let chunks: Vec<&[u8]> = data.chunks_exact(blksize).collect();
  let mut pre = chunks[0];
  let mut nonrepeat = 0usize;
  let mut repeat = 0usize;
  for chunk in chunks {
    if chunk == pre {
      repeat += 1;
      if repeat > threshold {
        // The trailing run is long enough to be a standalone repeat run; exclude
        // it so the caller can emit it separately as a more compact repeat block.
        return nonrepeat.min(127);
      }
    } else {
      pre = chunk;
      nonrepeat += 1 + repeat;
      repeat = 0;
      if nonrepeat >= 127 {
        return 127;
      }
    }
  }
  (nonrepeat + repeat).min(127)
}
