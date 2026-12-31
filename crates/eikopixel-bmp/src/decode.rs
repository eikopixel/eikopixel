//! BMP decoding into the eikopixel super-model: 24-bit BI_RGB RGB and 32-bit
//! BI_RGB / BI_BITFIELDS RGBA, bottom-up or top-down.

use crate::loss;
use crate::{error::Error, Bmp};
use ::eikopixel::LossReport;

const FILE_HEADER_SIZE: usize = 14;
const INFO_HEADER_SIZE: usize = 40;
const V2_HEADER_SIZE: usize = 52;
const V3_HEADER_SIZE: usize = 56;
const V4_HEADER_SIZE: usize = 108;
const V5_HEADER_SIZE: usize = 124;

fn read_u16(bytes: &[u8], offset: usize) -> Result<u16, Error> {
    let slice = bytes
        .get(offset..offset + 2)
        .ok_or_else(|| Error::Format("BMP header is truncated".to_string()))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, Error> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| Error::Format("BMP header is truncated".to_string()))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_i32(bytes: &[u8], offset: usize) -> Result<i32, Error> {
    Ok(read_u32(bytes, offset)? as i32)
}

fn extract_channel(value: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let bits = mask.count_ones();
    let raw = (value & mask) >> shift;
    if bits >= 8 {
        (raw >> (bits - 8)) as u8
    } else {
        let max = (1u32 << bits) - 1;
        ((raw * 255 + max / 2) / max) as u8
    }
}

fn row_stride(width: usize, bits_per_pixel: usize) -> Result<usize, Error> {
    let bytes = width
        .checked_mul(bits_per_pixel / 8)
        .ok_or_else(|| Error::LimitsExceeded("BMP row width overflows".to_string()))?;
    bytes
        .checked_add(3)
        .map(|padded| (padded / 4) * 4)
        .ok_or_else(|| Error::LimitsExceeded("BMP row stride overflows".to_string()))
}

struct Masks {
    red: u32,
    green: u32,
    blue: u32,
    alpha: u32,
}

fn parse_masks(
    bytes: &[u8],
    header_size: usize,
    compression: u32,
    pixel_offset: usize,
) -> Result<Masks, Error> {
    if compression != 3 {
        return Ok(Masks {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 0,
        });
    }
    let (red, green, blue, alpha) = if header_size >= V2_HEADER_SIZE {
        let red = read_u32(bytes, FILE_HEADER_SIZE + 40)?;
        let green = read_u32(bytes, FILE_HEADER_SIZE + 44)?;
        let blue = read_u32(bytes, FILE_HEADER_SIZE + 48)?;
        let alpha = if header_size >= V3_HEADER_SIZE {
            read_u32(bytes, FILE_HEADER_SIZE + 52)?
        } else {
            0
        };
        (red, green, blue, alpha)
    } else {
        // A 40-byte BITMAPINFOHEADER with BI_BITFIELDS stores the three colour
        // masks immediately after the header. Some writers append an alpha
        // mask as well; it is present when the pixel data starts after it.
        let red = read_u32(bytes, FILE_HEADER_SIZE + header_size)?;
        let green = read_u32(bytes, FILE_HEADER_SIZE + header_size + 4)?;
        let blue = read_u32(bytes, FILE_HEADER_SIZE + header_size + 8)?;
        let masks_end = FILE_HEADER_SIZE + header_size + 12;
        let alpha = if pixel_offset >= masks_end + 4 {
            read_u32(bytes, masks_end)?
        } else {
            0
        };
        (red, green, blue, alpha)
    };
    if red == 0 || green == 0 || blue == 0 {
        return Err(Error::Format(
            "BI_BITFIELDS bitmap has a zero colour mask".to_string(),
        ));
    }
    Ok(Masks {
        red,
        green,
        blue,
        alpha,
    })
}

/// Decode a BMP stream into the decoded-image model.
pub(crate) fn decode_model(bytes: &[u8]) -> Result<Bmp, Error> {
    if bytes.len() < FILE_HEADER_SIZE || &bytes[..2] != b"BM" {
        return Err(Error::Format(
            "BMP file signature (BM) is missing".to_string(),
        ));
    }
    let pixel_offset = read_u32(bytes, 10)? as usize;
    if bytes.len() < FILE_HEADER_SIZE + 4 {
        return Err(Error::Format(
            "BMP DIB header size is truncated".to_string(),
        ));
    }
    let header_size = read_u32(bytes, FILE_HEADER_SIZE)? as usize;
    if !matches!(
        header_size,
        INFO_HEADER_SIZE | V2_HEADER_SIZE | V3_HEADER_SIZE | V4_HEADER_SIZE | V5_HEADER_SIZE
    ) {
        return Err(Error::Unsupported(format!(
            "BMP DIB header size {header_size} is not supported (40, 52, 56, 108 or 124)"
        )));
    }
    if bytes.len() < FILE_HEADER_SIZE + header_size {
        return Err(Error::Format(format!(
            "BMP header declares {header_size} bytes but the stream is truncated"
        )));
    }

    let width = read_i32(bytes, FILE_HEADER_SIZE + 4)?;
    let height = read_i32(bytes, FILE_HEADER_SIZE + 8)?;
    let planes = read_u16(bytes, FILE_HEADER_SIZE + 12)?;
    let bits_per_pixel = read_u16(bytes, FILE_HEADER_SIZE + 14)?;
    let compression = read_u32(bytes, FILE_HEADER_SIZE + 16)?;

    if width <= 0 || height == 0 {
        return Err(Error::Format(format!(
            "BMP has invalid dimensions {width}x{height}"
        )));
    }
    if planes != 1 {
        return Err(Error::Format(format!(
            "BMP declares {planes} colour planes (expected 1)"
        )));
    }
    let width_u32 = width as u32;
    let height_i64 = i64::from(height);
    let top_down = height_i64 < 0;
    let height_u32 = height_i64.unsigned_abs() as u32;
    crate::validate_dimensions(width_u32, height_u32)?;

    let bits = usize::from(bits_per_pixel);
    match (bits, compression) {
        (24, 0) | (32, 0) | (32, 3) => {}
        (24, _) => {
            return Err(Error::Unsupported(format!(
                "24-bit BMP with compression {compression} is not supported"
            )));
        }
        (32, _) => {
            return Err(Error::Unsupported(format!(
                "32-bit BMP with compression {compression} is not supported"
            )));
        }
        _ => {
            return Err(Error::Unsupported(format!(
                "{bits_per_pixel}-bit BMP is not supported (24-bit and 32-bit only)"
            )));
        }
    }

    let header_end = FILE_HEADER_SIZE + header_size;
    if pixel_offset < header_end {
        return Err(Error::Format(format!(
            "BMP pixel offset {pixel_offset} overlaps the {header_size}-byte DIB header"
        )));
    }
    let masks = parse_masks(bytes, header_size, compression, pixel_offset)?;

    let width_usize = width_u32 as usize;
    let height_usize = height_u32 as usize;
    let stride = row_stride(width_usize, bits)?;
    let data_len = stride
        .checked_mul(height_usize)
        .ok_or_else(|| Error::LimitsExceeded("BMP image data size overflows".to_string()))?;
    let data_end = pixel_offset
        .checked_add(data_len)
        .ok_or_else(|| Error::LimitsExceeded("BMP pixel data offset overflows".to_string()))?;
    if data_end > bytes.len() {
        return Err(Error::Format(format!(
            "BMP pixel data needs {data_len} bytes at offset {pixel_offset} but the stream is {} bytes",
            bytes.len()
        )));
    }

    let mut report = LossReport::new();
    if header_size == V5_HEADER_SIZE {
        let profile_size = read_u32(bytes, FILE_HEADER_SIZE + 116)?;
        if profile_size != 0 {
            report.push(format!(
                "{}: BMP V5 embedded ICC profile was not carried",
                loss::METADATA_DROPPED
            ));
        }
    }

    let (color_type, pixels) = if bits == 24 {
        let mut out = Vec::with_capacity(width_usize * height_usize * 3);
        for y in 0..height_usize {
            let source_row = if top_down { y } else { height_usize - 1 - y };
            let start = pixel_offset + source_row * stride;
            let row = &bytes[start..start + width_usize * 3];
            for pixel in row.chunks_exact(3) {
                out.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
            }
        }
        (::eikopixel::ColorType::Rgb8, out)
    } else {
        let mut out = Vec::with_capacity(width_usize * height_usize * 4);
        if compression == 0 {
            let mut any_alpha = false;
            let mut raw = Vec::with_capacity(width_usize * height_usize * 4);
            for y in 0..height_usize {
                let source_row = if top_down { y } else { height_usize - 1 - y };
                let start = pixel_offset + source_row * stride;
                let row = &bytes[start..start + width_usize * 4];
                for pixel in row.chunks_exact(4) {
                    if pixel[3] != 0 {
                        any_alpha = true;
                    }
                    raw.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
                }
            }
            if !any_alpha {
                // BI_RGB 32-bit bitmaps commonly leave the fourth byte zero;
                // that is a reserved byte, not a fully transparent alpha.
                for pixel in raw.chunks_exact_mut(4) {
                    pixel[3] = 255;
                }
            }
            out = raw;
        } else {
            for y in 0..height_usize {
                let source_row = if top_down { y } else { height_usize - 1 - y };
                let start = pixel_offset + source_row * stride;
                let row = &bytes[start..start + width_usize * 4];
                for pixel in row.chunks_exact(4) {
                    let value = u32::from_le_bytes([pixel[0], pixel[1], pixel[2], pixel[3]]);
                    out.extend_from_slice(&[
                        extract_channel(value, masks.red),
                        extract_channel(value, masks.green),
                        extract_channel(value, masks.blue),
                        if masks.alpha == 0 {
                            255
                        } else {
                            extract_channel(value, masks.alpha)
                        },
                    ]);
                }
            }
        }
        (::eikopixel::ColorType::Rgba8, out)
    };

    Ok(Bmp {
        width: width_u32,
        height: height_u32,
        color_type,
        pixels,
        icc_profile: None,
        loss: report,
    })
}
