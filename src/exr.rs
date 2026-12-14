//! Minimal OpenEXR writer: uncompressed scanline, half-float RGBA
//! (issue #17, D-004 decision — see DEVELOPMENT_LOG.md 2026-12-13).
//!
//! Hand-rolled following the OpenEXR file format spec: magic +
//! version, header attributes (channels/compression/dataWindow/
//! displayWindow/lineOrder/pixelAspectRatio/screenWindowCenter/
//! screenWindowWidth), one scanline chunk per row (compression=none),
//! channels stored alphabetically (A, B, G, R), each channel's pixels
//! left-to-right within the chunk. Input is raw half-float bits in
//! RGBA order (straight from the `Rgba16Float` render target
//! readback) — no float conversion happens in the writer.

use std::path::Path;

/// OpenEXR magic 20000630 (0x01312f76); little-endian bytes on disk
/// are 76 2f 31 01.
const MAGIC: i32 = 20000630;
const VERSION: u32 = 2;
const PIXEL_HALF: i32 = 1;

fn attr_header(buf: &mut Vec<u8>, name: &str, ty: &str, value: &[u8]) {
    buf.extend_from_slice(name.as_bytes());
    buf.push(0);
    buf.extend_from_slice(ty.as_bytes());
    buf.push(0);
    buf.extend_from_slice(&(value.len() as i32).to_le_bytes());
    buf.extend_from_slice(value);
}

fn box2i(xmin: i32, ymin: i32, xmax: i32, ymax: i32) -> Vec<u8> {
    let mut v = Vec::with_capacity(16);
    for n in [xmin, ymin, xmax, ymax] {
        v.extend_from_slice(&n.to_le_bytes());
    }
    v
}

/// Serialise an RGBA half-float image (row-major, top row first,
/// 4 u16 per pixel in R,G,B,A order) as an uncompressed scanline EXR.
pub fn encode_exr(rgba_half: &[u16], width: u32, height: u32) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 {
        return Err("frame size is zero".to_string());
    }
    let expect = (width as usize)
        .checked_mul(height as usize)
        .and_then(|v| v.checked_mul(4))
        .ok_or_else(|| "frame size overflow".to_string())?;
    if rgba_half.len() != expect {
        return Err("frame size mismatch".to_string());
    }
    let mut buf: Vec<u8> = Vec::with_capacity(4096 + expect * 2);

    buf.extend_from_slice(&MAGIC.to_le_bytes());
    buf.extend_from_slice(&VERSION.to_le_bytes());

    // Header attributes (alphabetical).
    // channels: chlist, alphabetical A,B,G,R; each entry:
    // name\0, pixel type i32, pLinear u8, reserved 3x u8,
    // xSampling i32, ySampling i32. Terminated by an empty name.
    let mut channels: Vec<u8> = Vec::new();
    for name in ["A", "B", "G", "R"] {
        channels.extend_from_slice(name.as_bytes());
        channels.push(0);
        channels.extend_from_slice(&PIXEL_HALF.to_le_bytes());
        channels.push(0); // pLinear
        channels.extend_from_slice(&[0, 0, 0]); // reserved
        channels.extend_from_slice(&1i32.to_le_bytes()); // xSampling
        channels.extend_from_slice(&1i32.to_le_bytes()); // ySampling
    }
    channels.push(0);
    attr_header(&mut buf, "channels", "chlist", &channels);
    attr_header(&mut buf, "compression", "compression", &[0]); // 0 = none
    let window = box2i(0, 0, width as i32 - 1, height as i32 - 1);
    attr_header(&mut buf, "dataWindow", "box2i", &window);
    attr_header(&mut buf, "displayWindow", "box2i", &window);
    attr_header(&mut buf, "lineOrder", "string", b"increasing y");
    attr_header(&mut buf, "pixelAspectRatio", "float", &1.0f32.to_le_bytes());
    let mut center = Vec::with_capacity(8);
    center.extend_from_slice(&0.0f32.to_le_bytes());
    center.extend_from_slice(&0.0f32.to_le_bytes());
    attr_header(&mut buf, "screenWindowCenter", "v2f", &center);
    attr_header(
        &mut buf,
        "screenWindowWidth",
        "float",
        &1.0f32.to_le_bytes(),
    );
    buf.push(0); // end of header

    // Chunk offset table (patched once chunk positions are known).
    let table_pos = buf.len();
    buf.resize(table_pos + height as usize * 8, 0);
    let chunk_bytes = width as usize * 2 * 4;
    // Channel source indices in file order: A=3, B=2, G=1, R=0.
    for y in 0..height as usize {
        let chunk_pos = buf.len() as u64;
        buf[table_pos + y * 8..table_pos + y * 8 + 8].copy_from_slice(&chunk_pos.to_le_bytes());
        buf.extend_from_slice(&(y as i32).to_le_bytes());
        buf.extend_from_slice(&(chunk_bytes as u32).to_le_bytes());
        let row = &rgba_half[y * width as usize * 4..(y + 1) * width as usize * 4];
        for ch in [3usize, 2, 1, 0] {
            for x in 0..width as usize {
                buf.extend_from_slice(&row[x * 4 + ch].to_le_bytes());
            }
        }
    }
    Ok(buf)
}

/// Write an RGBA half-float image as an `.exr` file (see module docs).
pub fn write_exr(path: &Path, rgba_half: &[u16], width: u32, height: u32) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let bytes = encode_exr(rgba_half, width, height)?;
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

/// f32 → half bits (round-to-nearest-even via the standard bit
/// trick). Used by tests and future import paths; the exporter
/// itself passes GPU half bits through untouched.
#[allow(dead_code)]
pub fn encode_f16(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let mut exp = ((bits >> 23) & 0xff) as i32 - 112;
    let frac = bits & 0x7fffff;
    if exp >= 31 {
        return sign | 0x7c00; // inf/nan -> inf (payload dropped)
    }
    if exp <= 0 {
        if exp < -10 {
            return sign;
        }
        // Subnormal: fold the implicit bit in and shift right.
        let m = frac | 0x800000;
        let shift = 14 - exp;
        let half_frac = (m >> shift) as u16;
        // Round to nearest even on the discarded bits.
        let rem = m & ((1u32 << shift) - 1);
        let halfway = 1u32 << (shift - 1);
        let rounded =
            half_frac + u16::from(rem > halfway || (rem == halfway && half_frac % 2 == 1));
        return sign | rounded;
    }
    let mut half_frac = (frac >> 13) as u16;
    // Round to nearest even using the dropped 13 bits.
    let rem = frac & 0x1fff;
    if rem > 0x1000 || (rem == 0x1000 && half_frac % 2 == 1) {
        half_frac = half_frac.wrapping_add(1);
        if half_frac == 0x400 {
            exp += 1;
            half_frac = 0;
            if exp >= 31 {
                return sign | 0x7c00;
            }
        }
    }
    sign | ((exp as u16) << 10) | half_frac
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk_offset(buf: &[u8], table_pos: usize, y: usize) -> usize {
        u64::from_le_bytes(
            buf[table_pos + y * 8..table_pos + y * 8 + 8]
                .try_into()
                .unwrap(),
        ) as usize
    }

    #[test]
    fn encode_f16_known_values() {
        assert_eq!(decode_roundtrip(0.0), 0.0);
        assert_eq!(decode_roundtrip(1.0), 1.0);
        assert_eq!(decode_roundtrip(-2.5), -2.5);
        assert_eq!(decode_roundtrip(0.5), 0.5);
        assert_eq!(decode_roundtrip(65504.0), 65504.0);
        assert_eq!(decode_roundtrip(0.000061035157), 0.000061035157f32); // 2^-14
        assert_eq!(encode_f16(1.0), 0x3c00);
        assert_eq!(encode_f16(-2.5), 0xc100);
        assert_eq!(encode_f16(0.0), 0x0000);
        assert_eq!(encode_f16(f32::INFINITY), 0x7c00);
        assert_eq!(encode_f16(1e-8), 0x0000);
    }

    fn decode_roundtrip(v: f32) -> f32 {
        // Minimal local half decode for the test (engine has its own).
        let bits = encode_f16(v);
        let sign = if bits >> 15 == 1 { -1.0 } else { 1.0 };
        let exp = ((bits >> 10) & 0x1f) as i32;
        let frac = (bits & 0x3ff) as f32;
        let mag = if exp == 0 {
            (frac / 1024.0) * 2f32.powi(-14)
        } else if exp == 31 {
            f32::INFINITY
        } else {
            (1.0 + frac / 1024.0) * 2f32.powi(exp - 15)
        };
        sign * mag
    }

    #[test]
    fn header_and_chunks_follow_spec() {
        // 2x2 image, distinct value per channel/pixel so channel-major
        // ordering and offsets are observable.
        let px: Vec<u16> = [
            (1.0f32, 0.5f32, 0.25f32, 1.0f32), // row0 px0 R,G,B,A
            (0.0, 0.0, 0.0, 1.0),              // row0 px1
            (2.0, 0.0, 0.0, 0.5),              // row1 px0 (HDR red > 1)
            (0.0, 1.0, 0.0, 1.0),              // row1 px1
        ]
        .iter()
        .flat_map(|(r, g, b, a)| {
            [
                encode_f16(*r),
                encode_f16(*g),
                encode_f16(*b),
                encode_f16(*a),
            ]
        })
        .collect();
        let buf = encode_exr(&px, 2, 2).expect("encode");
        // Magic (spec bytes 76 2f 31 01) + version.
        assert_eq!(&buf[0..4], &[0x76, 0x2f, 0x31, 0x01]);
        assert_eq!(u32::from_le_bytes(buf[4..8].try_into().unwrap()), 2);
        // Header must advertise no compression and a 2x2 window; the
        // chunk table starts right after the terminating zero byte.
        let text = String::from_utf8_lossy(&buf[8..buf.len().min(512)]);
        for needle in [
            "channels",
            "compression",
            "dataWindow",
            "displayWindow",
            "lineOrder",
        ] {
            assert!(text.contains(needle), "header missing {needle}");
        }
        // Find table: first chunk's y=0 record is unique enough via
        // the known total size: 2 chunks * (8 + 16 bytes) + header.
        let chunk_bytes = 2 * 2 * 4;
        let table_pos = buf.len() - 2 * (8 + chunk_bytes) - 2 * 8;
        // Chunk 0 at its table offset: y=0, size=16, channel-major
        // A,A,B,B,G,G,R,R for row 0.
        let c0 = chunk_offset(&buf, table_pos, 0);
        assert_eq!(c0, table_pos + 16);
        assert_eq!(i32::from_le_bytes(buf[c0..c0 + 4].try_into().unwrap()), 0);
        assert_eq!(
            u32::from_le_bytes(buf[c0 + 4..c0 + 8].try_into().unwrap()) as usize,
            chunk_bytes
        );
        let halves: Vec<u16> = (0..8)
            .map(|i| u16::from_le_bytes(buf[c0 + 8 + i * 2..c0 + 10 + i * 2].try_into().unwrap()))
            .collect();
        assert_eq!(
            halves,
            vec![
                encode_f16(1.0),
                encode_f16(1.0), // A row0
                encode_f16(0.25),
                encode_f16(0.0), // B row0
                encode_f16(0.5),
                encode_f16(0.0), // G row0
                encode_f16(1.0),
                encode_f16(0.0), // R row0
            ]
        );
        // Chunk 1: y=1, HDR red 2.0 (0x4000) in the R block.
        let c1 = chunk_offset(&buf, table_pos, 1);
        assert_eq!(i32::from_le_bytes(buf[c1..c1 + 4].try_into().unwrap()), 1);
        let r_block = &buf[c1 + 8 + 12..c1 + 8 + 16];
        assert_eq!(
            u16::from_le_bytes(r_block[0..2].try_into().unwrap()),
            encode_f16(2.0)
        );
        assert_eq!(c1 + 8 + chunk_bytes, buf.len(), "last chunk ends at EOF");
        // Bad inputs are errors, not panics.
        assert!(encode_exr(&px, 0, 2).is_err());
        assert!(encode_exr(&px[..4], 2, 2).is_err());
    }
}
