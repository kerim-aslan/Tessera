//! Zero-dependency pure-Rust RGBA8 PNG encoder for headless offscreen snapshots.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;

/// Encodes tightly-packed `width * height * 4` RGBA8 pixel bytes into a valid PNG byte stream.
pub fn encode_png_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "PNG dimensions overflow".to_string())?;
    if width == 0 || height == 0 {
        return Err("PNG dimensions must be non-zero".to_string());
    }
    if rgba.len() < expected {
        return Err(format!(
            "RGBA buffer too small: got {}, expected {}",
            rgba.len(),
            expected
        ));
    }

    // Build raw filtered scanlines (filter type 0 = None per row).
    let row_bytes = width as usize * 4;
    let raw_len = height as usize * (1 + row_bytes);
    let mut raw = Vec::with_capacity(raw_len);
    for y in 0..height as usize {
        raw.push(0u8); // filter None
        let start = y * row_bytes;
        raw.extend_from_slice(&rgba[start..start + row_bytes]);
    }

    // Wrap raw scanlines in a valid zlib stream using uncompressed DEFLATE stored blocks.
    let zlib = zlib_store(&raw);

    let mut out = Vec::with_capacity(zlib.len() + 128);
    // PNG file signature
    out.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

    // IHDR chunk
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // color type RGBA
    ihdr[10] = 0; // compression method
    ihdr[11] = 0; // filter method
    ihdr[12] = 0; // interlace none
    write_chunk(&mut out, b"IHDR", &ihdr);

    // IDAT chunk
    write_chunk(&mut out, b"IDAT", &zlib);

    // IEND chunk
    write_chunk(&mut out, b"IEND", &[]);

    Ok(out)
}

/// Writes tightly-packed RGBA8 pixels to a PNG file on disk.
pub fn write_png_rgba(path: impl AsRef<Path>, width: u32, height: u32, rgba: &[u8]) -> io::Result<()> {
    let bytes = encode_png_rgba(width, height, rgba)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    if let Some(parent) = path.as_ref().parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let file = File::create(path)?;
    let mut writer = BufWriter::new(file);
    writer.write_all(&bytes)?;
    writer.flush()
}

fn write_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let mut crc = crc32_update(0xFFFF_FFFF, chunk_type);
    crc = crc32_update(crc, data);
    out.extend_from_slice(&(!crc).to_be_bytes());
}

fn zlib_store(data: &[u8]) -> Vec<u8> {
    const MAX_BLOCK: usize = 65535;
    let blocks = data.len().div_ceil(MAX_BLOCK).max(1);
    let mut out = Vec::with_capacity(2 + data.len() + blocks * 5 + 4);
    // Zlib header: CMF=0x78 (32K window, deflate), FLG=0x01 (no dict, FCHECK valid: 0x7801 % 31 == 0)
    out.push(0x78);
    out.push(0x01);

    let mut offset = 0usize;
    loop {
        let remaining = data.len() - offset;
        let len = remaining.min(MAX_BLOCK);
        let is_final = offset + len >= data.len();
        out.push(if is_final { 0x01 } else { 0x00 });
        let len_u16 = len as u16;
        out.extend_from_slice(&len_u16.to_le_bytes());
        out.extend_from_slice(&(!len_u16).to_le_bytes());
        out.extend_from_slice(&data[offset..offset + len]);
        offset += len;
        if is_final {
            break;
        }
    }

    let adler = adler32(data);
    out.extend_from_slice(&adler.to_be_bytes());
    out
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in data {
        a = (a + byte as u32) % MOD;
        b = (b + a) % MOD;
    }
    (b << 16) | a
}

fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_valid_png_signature_and_chunks() {
        let rgba = [
            255, 180, 200, 255, 180, 190, 254, 255, // row 0
            166, 227, 161, 255, 250, 179, 135, 255, // row 1
        ];
        let png = encode_png_rgba(2, 2, &rgba).unwrap();
        assert_eq!(&png[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
    }
}
