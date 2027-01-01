//! QOI decoding into the eikopixel super-model.
//!
//! The QOI chunk stream (index, diff, luma, run, RGB and RGBA operations)
//! is implemented clean-room from the Quite OK Image format specification:
//! <https://qoiformat.org/qoi-specification.pdf>. No third-party code.

use crate::{error::Error, Qoi};
use ::eikopixel::{ColorSpace, ColorType, LossReport};

fn err(msg: impl std::fmt::Display) -> Error {
    Error::Format(msg.to_string())
}

fn hash(pixel: [u8; 4]) -> usize {
    ((u32::from(pixel[0]) * 3
        + u32::from(pixel[1]) * 5
        + u32::from(pixel[2]) * 7
        + u32::from(pixel[3]) * 11)
        % 64) as usize
}

fn add_wrapping(value: u8, delta: i16) -> u8 {
    value.wrapping_add(delta as i8 as u8)
}

/// Decode a QOI stream into the decoded-image model.
pub(crate) fn decode_model(bytes: &[u8]) -> Result<Qoi, Error> {
    if bytes.len() < 14 {
        return Err(err("QOI header is truncated"));
    }
    if &bytes[..4] != b"qoif" {
        return Err(err("QOI signature (qoif) is missing"));
    }
    let width = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    let height = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    let channels = bytes[12];
    let colorspace = bytes[13];
    if !matches!(channels, 3 | 4) {
        return Err(err(format!("QOI channel count {channels} is not 3 or 4")));
    }
    if colorspace > 1 {
        return Err(err(format!(
            "QOI colour space flag {colorspace} is not 0 or 1"
        )));
    }
    crate::validate_dimensions(width, height)?;
    let color_type = if channels == 4 {
        ColorType::Rgba8
    } else {
        ColorType::Rgb8
    };
    let total = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| Error::LimitsExceeded("QOI pixel count overflows".to_string()))?;
    let output_len = total
        .checked_mul(usize::from(channels))
        .ok_or_else(|| Error::LimitsExceeded("QOI pixel buffer size overflows".to_string()))?;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(output_len).map_err(|_| {
        Error::LimitsExceeded(format!("cannot allocate {output_len} bytes for QOI pixels"))
    })?;

    let mut index = [[0u8; 4]; 64];
    let mut px = [0u8, 0, 0, 255];
    let mut pos = 14usize;
    let mut produced = 0usize;
    let push_pixel = |pixels: &mut Vec<u8>, px: [u8; 4]| {
        if channels == 4 {
            pixels.extend_from_slice(&px);
        } else {
            pixels.extend_from_slice(&px[..3]);
        }
    };

    while produced < total {
        let b = *bytes
            .get(pos)
            .ok_or_else(|| err("truncated QOI chunk stream"))?;
        pos += 1;
        match b {
            0xfe => {
                let rgb = bytes
                    .get(pos..pos + 3)
                    .ok_or_else(|| err("truncated QOI RGB chunk"))?;
                px[0] = rgb[0];
                px[1] = rgb[1];
                px[2] = rgb[2];
                pos += 3;
                push_pixel(&mut pixels, px);
                produced += 1;
            }
            0xff => {
                let rgba = bytes
                    .get(pos..pos + 4)
                    .ok_or_else(|| err("truncated QOI RGBA chunk"))?;
                px = [rgba[0], rgba[1], rgba[2], rgba[3]];
                pos += 4;
                push_pixel(&mut pixels, px);
                produced += 1;
            }
            _ => match b >> 6 {
                0 => {
                    px = index[usize::from(b & 0x3f)];
                    push_pixel(&mut pixels, px);
                    produced += 1;
                }
                1 => {
                    px[0] = add_wrapping(px[0], i16::from((b >> 4) & 0x03) - 2);
                    px[1] = add_wrapping(px[1], i16::from((b >> 2) & 0x03) - 2);
                    px[2] = add_wrapping(px[2], i16::from(b & 0x03) - 2);
                    push_pixel(&mut pixels, px);
                    produced += 1;
                }
                2 => {
                    let b2 = *bytes
                        .get(pos)
                        .ok_or_else(|| err("truncated QOI luma chunk"))?;
                    pos += 1;
                    let vg = i16::from(b & 0x3f) - 32;
                    px[0] = add_wrapping(px[0], vg - 8 + i16::from((b2 >> 4) & 0x0f));
                    px[1] = add_wrapping(px[1], vg);
                    px[2] = add_wrapping(px[2], vg - 8 + i16::from(b2 & 0x0f));
                    push_pixel(&mut pixels, px);
                    produced += 1;
                }
                _ => {
                    let count = usize::from(b & 0x3f) + 1;
                    if produced + count > total {
                        return Err(err("QOI run overruns the image"));
                    }
                    for _ in 0..count {
                        push_pixel(&mut pixels, px);
                    }
                    produced += count;
                }
            },
        }
        index[hash(px)] = px;
    }

    Ok(Qoi {
        width,
        height,
        color_type,
        pixels,
        icc_profile: None,
        color_space: if colorspace == 1 {
            ColorSpace::Unspecified
        } else {
            ColorSpace::Srgb
        },
        loss: LossReport::new(),
    })
}
