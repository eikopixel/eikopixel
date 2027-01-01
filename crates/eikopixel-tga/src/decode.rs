//! TGA decoding into the eikopixel super-model: uncompressed and run-length
//! encoded Targa (types 1, 2, 3, 9, 10 and 11), honoring all four origin
//! corners.
//!
//! Implemented clean-room from the Truevision TGA 2.0 specification (Field
//! 3 image types, Field 5 image specification, Field 15/16 color map and
//! pixel data). See the repository `NOTICE`.

use crate::loss;
use crate::{error::Error, Tga};
use ::eikopixel::{ColorType, LossReport};

const HEADER_LEN: usize = 18;

fn err(msg: impl std::fmt::Display) -> Error {
    Error::Format(msg.to_string())
}

fn scale5(value: u16) -> u8 {
    ((value << 3) | (value >> 2)) as u8
}

/// Decode a 15/16-bit little-endian A1R5G5B5 pixel to RGBA.
fn rgb555(value: u16) -> [u8; 4] {
    [
        scale5((value >> 10) & 0x1f),
        scale5((value >> 5) & 0x1f),
        scale5(value & 0x1f),
        255,
    ]
}

fn u16_le(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

/// Decode a TGA stream into the decoded-image model.
pub(crate) fn decode_model(bytes: &[u8]) -> Result<Tga, Error> {
    if bytes.len() < HEADER_LEN {
        return Err(err("TGA header is truncated"));
    }
    let id_length = usize::from(bytes[0]);
    let color_map_type = bytes[1];
    let image_type = bytes[2];
    let color_map_first = u16_le(bytes, 3);
    let color_map_len = u16_le(bytes, 5);
    let color_map_depth = bytes[7];
    let width = u32::from(u16_le(bytes, 12));
    let height = u32::from(u16_le(bytes, 14));
    let pixel_depth = bytes[16];
    let descriptor = bytes[17];

    if descriptor & 0xc0 != 0 {
        return Err(err("TGA descriptor reserved bits are set"));
    }
    if color_map_type > 1 {
        return Err(Error::Unsupported(format!(
            "TGA colour map type {color_map_type} is not supported"
        )));
    }
    if !matches!(image_type, 1 | 2 | 3 | 9 | 10 | 11) {
        return Err(Error::Unsupported(format!(
            "TGA image type {image_type} is not supported (1, 2, 3, 9, 10 and 11 are)"
        )));
    }
    let rle = image_type >= 9;
    let base_type = if rle { image_type - 8 } else { image_type };
    crate::validate_dimensions(width, height)?;

    let cmap_entry_bytes = match color_map_depth {
        15 | 16 => 2,
        24 => 3,
        32 => 4,
        _ => 0,
    };
    if color_map_type == 0 {
        if color_map_len != 0 || color_map_depth != 0 {
            return Err(err(
                "TGA declares a colour map length or depth without a colour map",
            ));
        }
    } else if cmap_entry_bytes == 0 || color_map_len == 0 {
        return Err(err("TGA colour map has an invalid length or entry depth"));
    }
    if base_type == 1 && color_map_type != 1 {
        return Err(err("TGA colour-mapped image has no colour map"));
    }
    match base_type {
        1 => {
            if !matches!(pixel_depth, 8 | 16) {
                return Err(Error::Unsupported(format!(
                    "TGA colour-mapped index depth {pixel_depth} is not supported (8 and 16 are)"
                )));
            }
        }
        2 => {
            if !matches!(pixel_depth, 15 | 16 | 24 | 32) {
                return Err(Error::Unsupported(format!(
                    "TGA true-color depth {pixel_depth} is not supported (15, 16, 24 and 32 are)"
                )));
            }
        }
        3 => {
            if !matches!(pixel_depth, 8 | 16) {
                return Err(Error::Unsupported(format!(
                    "TGA grayscale depth {pixel_depth} is not supported (8 and 16 are)"
                )));
            }
        }
        _ => unreachable!(),
    }

    let cmap_bytes = if color_map_type == 1 {
        (color_map_len as usize)
            .checked_mul(cmap_entry_bytes)
            .ok_or_else(|| Error::LimitsExceeded("TGA colour map size overflows".to_string()))?
    } else {
        0
    };
    let cmap_start = HEADER_LEN
        .checked_add(id_length)
        .ok_or_else(|| Error::LimitsExceeded("TGA image ID offset overflows".to_string()))?;
    let data_start = cmap_start
        .checked_add(cmap_bytes)
        .ok_or_else(|| Error::LimitsExceeded("TGA colour map offset overflows".to_string()))?;
    if bytes.len() < data_start {
        return Err(err("TGA image ID or colour map is truncated"));
    }

    let mut report = LossReport::new();
    if id_length > 0 {
        report.push(format!(
            "{}: the TGA image ID field was not carried",
            loss::METADATA_DROPPED
        ));
    }

    // Parse the colour map entries to RGBA.
    let mut cmap: Vec<[u8; 4]> = Vec::new();
    if color_map_type == 1 {
        cmap.try_reserve_exact(color_map_len as usize)
            .map_err(|_| Error::LimitsExceeded("cannot allocate the TGA colour map".to_string()))?;
        for index in 0..color_map_len as usize {
            let at = cmap_start + index * cmap_entry_bytes;
            let entry = &bytes[at..at + cmap_entry_bytes];
            let rgba = match color_map_depth {
                15 => rgb555(u16_le(entry, 0)),
                16 => {
                    let value = u16_le(entry, 0);
                    let mut rgba = rgb555(value);
                    rgba[3] = if value & 0x8000 != 0 { 255 } else { 0 };
                    rgba
                }
                24 => [entry[2], entry[1], entry[0], 255],
                32 => [entry[2], entry[1], entry[0], entry[3]],
                _ => unreachable!(),
            };
            cmap.push(rgba);
        }
    }

    let alpha_bits = descriptor & 0x0f;
    let color_type = match base_type {
        1 => {
            if matches!(color_map_depth, 16 | 32) {
                ColorType::Rgba8
            } else {
                ColorType::Rgb8
            }
        }
        2 => match pixel_depth {
            15 => ColorType::Rgb8,
            16 if alpha_bits > 0 => ColorType::Rgba8,
            16 => ColorType::Rgb8,
            24 => ColorType::Rgb8,
            _ => ColorType::Rgba8,
        },
        3 => {
            if pixel_depth == 8 {
                ColorType::Gray8
            } else {
                ColorType::GrayAlpha8
            }
        }
        _ => unreachable!(),
    };
    let channels = color_type.channels();
    let raw_bpp = match base_type {
        1 => {
            if pixel_depth == 16 {
                2
            } else {
                1
            }
        }
        2 => usize::from(pixel_depth).div_ceil(8),
        3 => usize::from(pixel_depth) / 8,
        _ => unreachable!(),
    };

    let total = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| Error::LimitsExceeded("TGA pixel count overflows".to_string()))?;
    let output_len = total
        .checked_mul(channels)
        .ok_or_else(|| Error::LimitsExceeded("TGA pixel buffer size overflows".to_string()))?;
    let mut stored = Vec::new();
    stored.try_reserve_exact(output_len).map_err(|_| {
        Error::LimitsExceeded(format!("cannot allocate {output_len} bytes for TGA pixels"))
    })?;

    let data = &bytes[data_start..];
    let convert = |src: &[u8]| -> Result<[u8; 4], Error> {
        let rgba = match base_type {
            1 => {
                let index = if pixel_depth == 16 {
                    u32::from(u16_le(src, 0))
                } else {
                    u32::from(src[0])
                };
                if index < u32::from(color_map_first) {
                    return Err(err("TGA colour map index precedes the first entry"));
                }
                let relative = (index - u32::from(color_map_first)) as usize;
                *cmap.get(relative).ok_or_else(|| {
                    err(format!(
                        "TGA colour map index {index} is outside the {color_map_len}-entry map"
                    ))
                })?
            }
            2 => match pixel_depth {
                15 => rgb555(u16_le(src, 0)),
                16 => {
                    let value = u16_le(src, 0);
                    let mut rgba = rgb555(value);
                    rgba[3] = if alpha_bits > 0 && value & 0x8000 != 0 {
                        255
                    } else if alpha_bits > 0 {
                        0
                    } else {
                        255
                    };
                    rgba
                }
                24 => [src[2], src[1], src[0], 255],
                _ => [src[2], src[1], src[0], src[3]],
            },
            3 => {
                if pixel_depth == 8 {
                    [src[0], 0, 0, 255]
                } else {
                    [src[0], src[1], 0, 255]
                }
            }
            _ => unreachable!(),
        };
        let mut out = [0u8; 4];
        out[..channels].copy_from_slice(&rgba[..channels]);
        Ok(out)
    };

    if rle {
        let mut pos = 0usize;
        let mut produced = 0usize;
        while produced < total {
            let header = *data
                .get(pos)
                .ok_or_else(|| err("truncated TGA RLE stream"))?;
            pos += 1;
            let count = usize::from(header & 0x7f) + 1;
            if produced + count > total {
                return Err(err("TGA RLE packet overruns the image"));
            }
            if header & 0x80 != 0 {
                let end = pos
                    .checked_add(raw_bpp)
                    .ok_or_else(|| Error::LimitsExceeded("TGA RLE offset overflows".to_string()))?;
                let pixel = convert(
                    data.get(pos..end)
                        .ok_or_else(|| err("truncated TGA RLE stream"))?,
                )?;
                for _ in 0..count {
                    stored.extend_from_slice(&pixel[..channels]);
                }
                pos = end;
            } else {
                let count_bytes = count
                    .checked_mul(raw_bpp)
                    .ok_or_else(|| Error::LimitsExceeded("TGA RLE packet overflows".to_string()))?;
                let end = pos
                    .checked_add(count_bytes)
                    .ok_or_else(|| Error::LimitsExceeded("TGA RLE offset overflows".to_string()))?;
                let packet = data
                    .get(pos..end)
                    .ok_or_else(|| err("truncated TGA RLE stream"))?;
                for chunk in packet.chunks_exact(raw_bpp) {
                    let pixel = convert(chunk)?;
                    stored.extend_from_slice(&pixel[..channels]);
                }
                pos = end;
            }
            produced += count;
        }
    } else {
        let needed = total
            .checked_mul(raw_bpp)
            .ok_or_else(|| Error::LimitsExceeded("TGA pixel data size overflows".to_string()))?;
        if data.len() < needed {
            return Err(err(format!(
                "TGA pixel data needs {needed} bytes but the stream has {}",
                data.len()
            )));
        }
        for chunk in data[..needed].chunks_exact(raw_bpp) {
            let pixel = convert(chunk)?;
            stored.extend_from_slice(&pixel[..channels]);
        }
    }

    // Put the stored pixels into top-left order.
    let top_to_bottom = descriptor & 0x20 != 0;
    let right_to_left = descriptor & 0x10 != 0;
    let pixels = if top_to_bottom && !right_to_left {
        stored
    } else {
        let mut oriented = Vec::new();
        oriented
            .try_reserve_exact(output_len)
            .map_err(|_| Error::LimitsExceeded("cannot allocate TGA pixel output".to_string()))?;
        for y in 0..height as usize {
            let source_y = if top_to_bottom {
                y
            } else {
                height as usize - 1 - y
            };
            for x in 0..width as usize {
                let source_x = if right_to_left {
                    width as usize - 1 - x
                } else {
                    x
                };
                let at = (source_y * width as usize + source_x) * channels;
                oriented.extend_from_slice(&stored[at..at + channels]);
            }
        }
        oriented
    };

    Ok(Tga {
        width,
        height,
        color_type,
        pixels,
        icc_profile: None,
        loss: report,
    })
}
