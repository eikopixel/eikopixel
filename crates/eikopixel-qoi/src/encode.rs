//! QOI encoding from an eikopixel surface.
//!
//! The QOI chunk stream (index, diff, luma, run, RGB and RGBA operations) is
//! implemented clean-room from the Quite OK Image format specification:
//! <https://qoiformat.org/qoi-specification.pdf>. No third-party code.

use crate::error::Error;
use crate::loss;
use ::eikopixel::{ColorType, LossReport, Surface};

/// Maximum run length in one QOI_OP_RUN chunk.
const MAX_RUN: u8 = 62;

fn hash(pixel: [u8; 4]) -> usize {
    ((u32::from(pixel[0]) * 3
        + u32::from(pixel[1]) * 5
        + u32::from(pixel[2]) * 7
        + u32::from(pixel[3]) * 11)
        % 64) as usize
}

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

/// Reduce any surface layout to the RGB-8 or RGBA-8 layout QOI stores,
/// recording losses.
fn prepare(surface: &Surface, report: &mut LossReport) -> Result<(ColorType, Vec<u8>), Error> {
    let pixels_of = |color_type: ColorType| -> Result<&[u8], Error> {
        surface
            .pixels_as(color_type)
            .map_err(|error| Error::InvalidSurface(error.to_string()))
    };
    match surface.color_type {
        ColorType::Rgb8 => Ok((ColorType::Rgb8, pixels_of(ColorType::Rgb8)?.to_vec())),
        ColorType::Rgba8 => Ok((ColorType::Rgba8, pixels_of(ColorType::Rgba8)?.to_vec())),
        ColorType::Gray8 => {
            let data = pixels_of(ColorType::Gray8)?;
            let mut out = Vec::with_capacity(data.len() * 3);
            for &value in data {
                out.extend_from_slice(&[value, value, value]);
            }
            Ok((ColorType::Rgb8, out))
        }
        ColorType::GrayAlpha8 => {
            let data = pixels_of(ColorType::GrayAlpha8)?;
            let mut out = Vec::with_capacity(data.len() * 2);
            for pixel in data.chunks_exact(2) {
                out.extend_from_slice(&[pixel[0], pixel[0], pixel[0], pixel[1]]);
            }
            Ok((ColorType::Rgba8, out))
        }
        ColorType::Gray16 => {
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            let data = high_bytes(pixels_of(ColorType::Gray16)?, 1);
            let mut out = Vec::with_capacity(data.len() * 3);
            for &value in &data {
                out.extend_from_slice(&[value, value, value]);
            }
            Ok((ColorType::Rgb8, out))
        }
        ColorType::GrayAlpha16 => {
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            let data = high_bytes(pixels_of(ColorType::GrayAlpha16)?, 2);
            let mut out = Vec::with_capacity(data.len() * 2);
            for pixel in data.chunks_exact(2) {
                out.extend_from_slice(&[pixel[0], pixel[0], pixel[0], pixel[1]]);
            }
            Ok((ColorType::Rgba8, out))
        }
        ColorType::Rgb16 => {
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            Ok((ColorType::Rgb8, high_bytes(pixels_of(ColorType::Rgb16)?, 3)))
        }
        ColorType::Rgba16 => {
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            Ok((
                ColorType::Rgba8,
                high_bytes(pixels_of(ColorType::Rgba16)?, 4),
            ))
        }
        ColorType::Indexed8 => {
            let indices = pixels_of(ColorType::Indexed8)?;
            if surface.palette.is_empty() && !indices.is_empty() {
                return Err(Error::InvalidSurface(
                    "indexed surface has pixels but an empty palette".to_string(),
                ));
            }
            let has_alpha = surface.palette.iter().any(|entry| entry.alpha != 255);
            let mut out = Vec::with_capacity(indices.len() * if has_alpha { 4 } else { 3 });
            for &index in indices {
                let entry = surface.palette.get(usize::from(index)).ok_or_else(|| {
                    Error::InvalidSurface(format!(
                        "indexed surface references palette entry {index} but the palette has {} entries",
                        surface.palette.len()
                    ))
                })?;
                out.push(entry.red);
                out.push(entry.green);
                out.push(entry.blue);
                if has_alpha {
                    out.push(entry.alpha);
                }
            }
            Ok((
                if has_alpha {
                    ColorType::Rgba8
                } else {
                    ColorType::Rgb8
                },
                out,
            ))
        }
        ColorType::Cmyk8 => {
            report.push(format!(
                "{}: CMYK was converted to RGB",
                loss::COLORSPACE_CONVERTED
            ));
            Ok((ColorType::Rgb8, cmyk_to_rgb(pixels_of(ColorType::Cmyk8)?)))
        }
    }
}

fn encode_pixel(out: &mut Vec<u8>, px: [u8; 4], prev: [u8; 4]) {
    // RGB and RGBA chunks update the visible colour channels; when alpha is
    // unchanged, the 3-channel RGB op is preferred.
    let vr = i16::from(px[0]) - i16::from(prev[0]);
    let vg = i16::from(px[1]) - i16::from(prev[1]);
    let vb = i16::from(px[2]) - i16::from(prev[2]);
    if px[3] == prev[3] {
        if (-2..=1).contains(&vr) && (-2..=1).contains(&vg) && (-2..=1).contains(&vb) {
            out.push(0x40 | (((vr + 2) as u8) << 4) | (((vg + 2) as u8) << 2) | (vb + 2) as u8);
            return;
        }
        let vr_dg = vr - vg;
        let vb_dg = vb - vg;
        if (-32..=31).contains(&vg) && (-8..=7).contains(&vr_dg) && (-8..=7).contains(&vb_dg) {
            out.push(0x80 | (vg + 32) as u8);
            out.push((((vr_dg + 8) as u8) << 4) | (vb_dg + 8) as u8);
            return;
        }
        out.push(0xfe);
        out.extend_from_slice(&px[..3]);
    } else {
        out.push(0xff);
        out.extend_from_slice(&px);
    }
}

/// Encode a surface as a QOI stream.
pub(crate) fn encode_surface(
    surface: &Surface,
    _options: &crate::EncodeOptions,
) -> Result<(Vec<u8>, LossReport), Error> {
    crate::validate_dimensions(surface.width, surface.height)?;

    let mut report = LossReport::new();
    let (color_type, pixels) = prepare(surface, &mut report)?;
    if surface.icc_profile.is_some() {
        report.push(format!(
            "{}: embedded ICC profile was not written (QOI carries no metadata)",
            loss::METADATA_DROPPED
        ));
    }
    let channels = if color_type == ColorType::Rgba8 { 4 } else { 3 };
    let mut out = Vec::with_capacity(14 + pixels.len() + 8);
    out.extend_from_slice(b"qoif");
    out.extend_from_slice(&surface.width.to_be_bytes());
    out.extend_from_slice(&surface.height.to_be_bytes());
    out.push(channels as u8);
    out.push(0); // sRGB with linear alpha

    let mut index = [[0u8; 4]; 64];
    let mut prev = [0u8, 0, 0, 255];
    let mut run = 0u8;
    for chunk in pixels.chunks_exact(channels) {
        let px = if channels == 4 {
            [chunk[0], chunk[1], chunk[2], chunk[3]]
        } else {
            [chunk[0], chunk[1], chunk[2], 255]
        };
        if px == prev {
            run += 1;
            if run == MAX_RUN {
                out.push(0xc0 | (run - 1));
                run = 0;
            }
            continue;
        }
        if run > 0 {
            out.push(0xc0 | (run - 1));
            run = 0;
        }
        let slot = hash(px);
        if index[slot] == px {
            out.push(slot as u8);
        } else {
            index[slot] = px;
            encode_pixel(&mut out, px, prev);
        }
        prev = px;
    }
    if run > 0 {
        out.push(0xc0 | (run - 1));
    }
    out.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]);
    Ok((out, report))
}
