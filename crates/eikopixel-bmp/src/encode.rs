//! BMP encoding from an eikopixel surface: 24-bit BI_RGB RGB and 32-bit
//! BITMAPV4HEADER BI_BITFIELDS RGBA.

use crate::loss;
use crate::{error::Error, BmpBitDepth};
use ::eikopixel::{ColorType, LossReport, Surface};

const FILE_HEADER_SIZE: usize = 14;
const INFO_HEADER_SIZE: usize = 40;
const V4_HEADER_SIZE: usize = 108;

fn high_bytes(pixels: &[u8], channels: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixels.len() / 2);
    for pixel in pixels.chunks_exact(channels * 2) {
        for channel in 0..channels {
            out.push(pixel[channel * 2]);
        }
    }
    out
}

fn cmyk_to_rgb(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() / 4 * 3);
    for pixel in data.chunks_exact(4) {
        let k = u16::from(pixel[3]);
        for channel in &pixel[..3] {
            let value = u16::from(255 - channel) * (255 - k) / 255;
            out.push(value as u8);
        }
    }
    out
}

/// Convert any surface layout to RGBA-8; returns the pixels and whether the
/// source carried an alpha channel.
fn to_rgba8(surface: &Surface, report: &mut LossReport) -> Result<(Vec<u8>, bool), Error> {
    let bits = |report: &mut LossReport| {
        report.push(format!(
            "{}: 16-bit channels were reduced to 8-bit",
            loss::BIT_DEPTH_REDUCED
        ));
    };
    match surface.color_type {
        ColorType::Rgba8 => Ok((
            surface
                .rgba8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?
                .to_vec(),
            true,
        )),
        ColorType::Rgb8 => {
            let data = surface
                .rgb8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            let mut out = Vec::with_capacity(data.len() / 3 * 4);
            for pixel in data.chunks_exact(3) {
                out.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
            }
            Ok((out, false))
        }
        ColorType::Gray8 => {
            let data = surface
                .gray8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            let mut out = Vec::with_capacity(data.len() * 4);
            for &value in data {
                out.extend_from_slice(&[value, value, value, 255]);
            }
            Ok((out, false))
        }
        ColorType::GrayAlpha8 => {
            let data = surface
                .gray_alpha8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            let mut out = Vec::with_capacity(data.len() * 2);
            for pixel in data.chunks_exact(2) {
                out.extend_from_slice(&[pixel[0], pixel[0], pixel[0], pixel[1]]);
            }
            Ok((out, true))
        }
        ColorType::Rgb16 => {
            let data = surface
                .rgb16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            bits(report);
            let mut out = Vec::with_capacity(data.len() / 2 / 3 * 4);
            for pixel in high_bytes(data, 3).chunks_exact(3) {
                out.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
            }
            Ok((out, false))
        }
        ColorType::Rgba16 => {
            let data = surface
                .rgba16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            bits(report);
            Ok((high_bytes(data, 4), true))
        }
        ColorType::Gray16 => {
            let data = surface
                .gray16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            bits(report);
            let mut out = Vec::with_capacity(data.len());
            for value in high_bytes(data, 1) {
                out.extend_from_slice(&[value, value, value, 255]);
            }
            Ok((out, false))
        }
        ColorType::GrayAlpha16 => {
            let data = surface
                .gray_alpha16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            bits(report);
            let reduced = high_bytes(data, 2);
            let mut out = Vec::with_capacity(reduced.len() * 2);
            for pixel in reduced.chunks_exact(2) {
                out.extend_from_slice(&[pixel[0], pixel[0], pixel[0], pixel[1]]);
            }
            Ok((out, true))
        }
        ColorType::Indexed8 => {
            let indices = surface
                .indexed8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            if surface.palette.is_empty() && !indices.is_empty() {
                return Err(Error::InvalidSurface(
                    "indexed surface has pixels but an empty palette".to_string(),
                ));
            }
            let has_alpha = surface.palette.iter().any(|entry| entry.alpha != 255);
            let mut out = Vec::with_capacity(indices.len() * 4);
            for &index in indices {
                let entry = surface.palette.get(usize::from(index)).ok_or_else(|| {
                    Error::InvalidSurface(format!(
                        "indexed surface references palette entry {index} but the palette has {} entries",
                        surface.palette.len()
                    ))
                })?;
                out.extend_from_slice(&[entry.red, entry.green, entry.blue, entry.alpha]);
            }
            Ok((out, has_alpha))
        }
        ColorType::Cmyk8 => {
            let data = surface
                .cmyk8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            report.push(format!(
                "{}: CMYK was converted to RGB",
                loss::COLORSPACE_CONVERTED
            ));
            let rgb = cmyk_to_rgb(data);
            let mut out = Vec::with_capacity(rgb.len() / 3 * 4);
            for pixel in rgb.chunks_exact(3) {
                out.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
            }
            Ok((out, false))
        }
    }
}

fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_i32(out: &mut Vec<u8>, value: i32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn encode_rgb24(rgba: &[u8], width: usize, height: usize) -> Result<Vec<u8>, Error> {
    let stride = (width * 3).div_ceil(4) * 4;
    let image_size = stride
        .checked_mul(height)
        .ok_or_else(|| Error::LimitsExceeded("BMP image data size overflows".to_string()))?;
    let file_size = FILE_HEADER_SIZE + INFO_HEADER_SIZE + image_size;
    let file_size_u32 = u32::try_from(file_size)
        .map_err(|_| Error::LimitsExceeded("BMP file size exceeds u32".to_string()))?;
    let image_size_u32 = u32::try_from(image_size)
        .map_err(|_| Error::LimitsExceeded("BMP image data size exceeds u32".to_string()))?;
    let width_i32 = i32::try_from(width)
        .map_err(|_| Error::LimitsExceeded("BMP width exceeds i32".to_string()))?;
    let height_i32 = i32::try_from(height)
        .map_err(|_| Error::LimitsExceeded("BMP height exceeds i32".to_string()))?;

    let mut out = Vec::with_capacity(file_size);
    out.extend_from_slice(b"BM");
    push_u32(&mut out, file_size_u32);
    push_u32(&mut out, 0);
    push_u32(&mut out, (FILE_HEADER_SIZE + INFO_HEADER_SIZE) as u32);
    push_u32(&mut out, INFO_HEADER_SIZE as u32);
    push_i32(&mut out, width_i32);
    push_i32(&mut out, height_i32);
    push_u16(&mut out, 1);
    push_u16(&mut out, 24);
    push_u32(&mut out, 0);
    push_u32(&mut out, image_size_u32);
    push_i32(&mut out, 2835);
    push_i32(&mut out, 2835);
    push_u32(&mut out, 0);
    push_u32(&mut out, 0);

    for y in (0..height).rev() {
        let row = &rgba[y * width * 4..(y + 1) * width * 4];
        let row_start = out.len();
        for pixel in row.chunks_exact(4) {
            out.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
        }
        out.resize(row_start + stride, 0);
    }
    Ok(out)
}

fn encode_rgba32(rgba: &[u8], width: usize, height: usize) -> Result<Vec<u8>, Error> {
    let stride = width
        .checked_mul(4)
        .ok_or_else(|| Error::LimitsExceeded("BMP row width overflows".to_string()))?;
    let image_size = stride
        .checked_mul(height)
        .ok_or_else(|| Error::LimitsExceeded("BMP image data size overflows".to_string()))?;
    let file_size = FILE_HEADER_SIZE + V4_HEADER_SIZE + image_size;
    let file_size_u32 = u32::try_from(file_size)
        .map_err(|_| Error::LimitsExceeded("BMP file size exceeds u32".to_string()))?;
    let image_size_u32 = u32::try_from(image_size)
        .map_err(|_| Error::LimitsExceeded("BMP image data size exceeds u32".to_string()))?;
    let width_i32 = i32::try_from(width)
        .map_err(|_| Error::LimitsExceeded("BMP width exceeds i32".to_string()))?;
    let height_i32 = i32::try_from(height)
        .map_err(|_| Error::LimitsExceeded("BMP height exceeds i32".to_string()))?;

    let mut out = Vec::with_capacity(file_size);
    out.extend_from_slice(b"BM");
    push_u32(&mut out, file_size_u32);
    push_u32(&mut out, 0);
    push_u32(&mut out, (FILE_HEADER_SIZE + V4_HEADER_SIZE) as u32);
    push_u32(&mut out, V4_HEADER_SIZE as u32);
    push_i32(&mut out, width_i32);
    push_i32(&mut out, height_i32);
    push_u16(&mut out, 1);
    push_u16(&mut out, 32);
    push_u32(&mut out, 3); // BI_BITFIELDS
    push_u32(&mut out, image_size_u32);
    push_i32(&mut out, 2835);
    push_i32(&mut out, 2835);
    push_u32(&mut out, 0);
    push_u32(&mut out, 0);
    // BITMAPV4HEADER: colour and alpha masks.
    push_u32(&mut out, 0x00FF_0000); // red
    push_u32(&mut out, 0x0000_FF00); // green
    push_u32(&mut out, 0x0000_00FF); // blue
    push_u32(&mut out, 0xFF00_0000); // alpha
    push_u32(&mut out, 0x7352_4742); // LCS_sRGB ("BGRs")
    out.resize(out.len() + 36, 0); // CIE XYZ endpoints
    push_u32(&mut out, 0); // gamma red
    push_u32(&mut out, 0); // gamma green
    push_u32(&mut out, 0); // gamma blue
    debug_assert_eq!(out.len(), FILE_HEADER_SIZE + V4_HEADER_SIZE);

    for y in (0..height).rev() {
        let row = &rgba[y * width * 4..(y + 1) * width * 4];
        for pixel in row.chunks_exact(4) {
            out.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
        }
    }
    Ok(out)
}

/// Encode a surface as a BMP stream.
pub(crate) fn encode_surface(
    surface: &Surface,
    bit_depth: BmpBitDepth,
) -> Result<(Vec<u8>, LossReport), Error> {
    crate::validate_dimensions(surface.width, surface.height)?;

    let mut report = LossReport::new();
    let (rgba, had_alpha) = to_rgba8(surface, &mut report)?;
    let any_non_opaque = rgba.chunks_exact(4).any(|pixel| pixel[3] != 255);
    let use_32 = match bit_depth {
        BmpBitDepth::Auto => any_non_opaque,
        BmpBitDepth::Rgb24 => false,
        BmpBitDepth::Rgba32 => true,
    };
    if !use_32 && had_alpha && (any_non_opaque || bit_depth == BmpBitDepth::Rgb24) {
        report.push(format!(
            "{}: 24-bit BMP has no alpha channel; the alpha channel was dropped",
            loss::ALPHA_DROPPED
        ));
    }
    if surface.icc_profile.is_some() {
        report.push(format!(
            "{}: embedded ICC profile was not written (BMP V5 profile is not emitted)",
            loss::METADATA_DROPPED
        ));
    }

    let width = surface.width as usize;
    let height = surface.height as usize;
    let bytes = if use_32 {
        encode_rgba32(&rgba, width, height)?
    } else {
        encode_rgb24(&rgba, width, height)?
    };
    Ok((bytes, report))
}
