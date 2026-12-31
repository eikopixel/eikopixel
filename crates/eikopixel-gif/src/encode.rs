//! GIF encoding from an eikopixel surface: single-frame indexed output.

use crate::loss;
use crate::{error::Error, EncodeOptions};
use ::eikopixel::{ColorType, LossReport, Surface};
use color_quant::NeuQuant;
use std::collections::{BTreeMap, BTreeSet};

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

/// Convert any surface layout to tightly packed RGBA-8.
fn to_rgba8(surface: &Surface, report: &mut LossReport) -> Result<Vec<u8>, Error> {
    let bits = |report: &mut LossReport| {
        report.push(format!(
            "{}: 16-bit channels were reduced to 8-bit",
            loss::BIT_DEPTH_REDUCED
        ));
    };
    match surface.color_type {
        ColorType::Rgba8 => Ok(surface
            .rgba8_pixels()
            .map_err(|error| Error::InvalidSurface(error.to_string()))?
            .to_vec()),
        ColorType::Rgb8 => {
            let data = surface
                .rgb8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            let mut out = Vec::with_capacity(data.len() / 3 * 4);
            for pixel in data.chunks_exact(3) {
                out.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
            }
            Ok(out)
        }
        ColorType::Gray8 => {
            let data = surface
                .gray8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            let mut out = Vec::with_capacity(data.len() * 4);
            for &value in data {
                out.extend_from_slice(&[value, value, value, 255]);
            }
            Ok(out)
        }
        ColorType::GrayAlpha8 => {
            let data = surface
                .gray_alpha8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            let mut out = Vec::with_capacity(data.len() * 2);
            for pixel in data.chunks_exact(2) {
                out.extend_from_slice(&[pixel[0], pixel[0], pixel[0], pixel[1]]);
            }
            Ok(out)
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
            Ok(out)
        }
        ColorType::Rgba16 => {
            let data = surface
                .rgba16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            bits(report);
            Ok(high_bytes(data, 4))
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
            Ok(out)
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
            Ok(out)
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
            Ok(out)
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
            Ok(out)
        }
    }
}

struct Quantized {
    palette: Vec<u8>,
    indices: Vec<u8>,
    transparent_index: Option<u8>,
}

fn exact_palette(
    rgba: &[u8],
    colors: &BTreeSet<(u8, u8, u8)>,
    is_transparent: impl Fn(u8) -> bool,
) -> Quantized {
    let ordered: Vec<(u8, u8, u8)> = colors.iter().copied().collect();
    let lookup: BTreeMap<(u8, u8, u8), u8> = ordered
        .iter()
        .enumerate()
        .map(|(index, color)| (*color, index as u8))
        .collect();
    let any_transparent = rgba.chunks_exact(4).any(|pixel| is_transparent(pixel[3]));
    let transparent_index = any_transparent.then_some(ordered.len() as u8);
    let mut palette = Vec::with_capacity((ordered.len() + usize::from(any_transparent)) * 3);
    for (red, green, blue) in &ordered {
        palette.extend_from_slice(&[*red, *green, *blue]);
    }
    if any_transparent {
        palette.extend_from_slice(&[0, 0, 0]);
    }
    let indices = rgba
        .chunks_exact(4)
        .map(|pixel| {
            if is_transparent(pixel[3]) {
                transparent_index.expect("transparent index assigned when any pixel is transparent")
            } else {
                lookup[&(pixel[0], pixel[1], pixel[2])]
            }
        })
        .collect();
    Quantized {
        palette,
        indices,
        transparent_index,
    }
}

fn quantize(
    rgba: &[u8],
    palette_len: usize,
    speed: u8,
    is_transparent: impl Fn(u8) -> bool,
) -> Quantized {
    let mut training = Vec::new();
    for pixel in rgba.chunks_exact(4) {
        if !is_transparent(pixel[3]) {
            training.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
        }
    }
    let quantizer = NeuQuant::new(i32::from(speed), palette_len, &training);
    let mut palette = quantizer.color_map_rgb();
    let any_transparent = rgba.chunks_exact(4).any(|pixel| is_transparent(pixel[3]));
    let transparent_index = any_transparent.then_some(palette_len as u8);
    if any_transparent {
        palette.extend_from_slice(&[0, 0, 0]);
    }
    let indices = rgba
        .chunks_exact(4)
        .map(|pixel| {
            if is_transparent(pixel[3]) {
                transparent_index.expect("transparent index assigned when any pixel is transparent")
            } else {
                quantizer.index_of(&[pixel[0], pixel[1], pixel[2], 255]) as u8
            }
        })
        .collect();
    Quantized {
        palette,
        indices,
        transparent_index,
    }
}

pub(crate) fn encode_surface(
    surface: &Surface,
    options: &EncodeOptions,
) -> Result<(Vec<u8>, LossReport), Error> {
    if !(1..=30).contains(&options.speed) {
        return Err(Error::Encode(format!(
            "speed {} is out of range (must be 1..=30)",
            options.speed
        )));
    }
    if !(1..=255).contains(&options.alpha_threshold) {
        return Err(Error::Encode(format!(
            "alpha_threshold {} is out of range (must be 1..=255)",
            options.alpha_threshold
        )));
    }
    crate::validate_dimensions(surface.width, surface.height)?;

    let mut report = LossReport::new();
    let rgba = to_rgba8(surface, &mut report)?;
    let threshold = options.alpha_threshold;
    let is_transparent = |alpha: u8| alpha < threshold;

    let mut semi_transparent = false;
    for pixel in rgba.chunks_exact(4) {
        if pixel[3] != 0 && pixel[3] != 255 {
            semi_transparent = true;
            break;
        }
    }
    if semi_transparent {
        report.push(format!(
            "{}: semi-transparent alpha was reduced to 1-bit transparency (threshold {threshold})",
            loss::ALPHA_BINARIZED
        ));
    }

    let any_transparent = rgba.chunks_exact(4).any(|pixel| is_transparent(pixel[3]));
    let max_opaque_colors = if any_transparent { 255 } else { 256 };

    let mut unique: BTreeSet<(u8, u8, u8)> = BTreeSet::new();
    let mut overflow = false;
    for pixel in rgba.chunks_exact(4) {
        if is_transparent(pixel[3]) {
            continue;
        }
        unique.insert((pixel[0], pixel[1], pixel[2]));
        if unique.len() > max_opaque_colors {
            overflow = true;
            break;
        }
    }

    let quantized = if overflow {
        report.push(format!(
            "{}: more than {max_opaque_colors} unique colours were reduced to a {max_opaque_colors}-entry palette",
            loss::PALETTE_QUANTISATION
        ));
        quantize(&rgba, max_opaque_colors, options.speed, is_transparent)
    } else {
        exact_palette(&rgba, &unique, is_transparent)
    };

    if surface.icc_profile.is_some() {
        report.push(format!(
            "{}: embedded ICC profile was not written (GIF ICC extension is not emitted)",
            loss::METADATA_DROPPED
        ));
    }

    let width = u16::try_from(surface.width)
        .map_err(|_| Error::LimitsExceeded("width does not fit a GIF u16 dimension".to_string()))?;
    let height = u16::try_from(surface.height).map_err(|_| {
        Error::LimitsExceeded("height does not fit a GIF u16 dimension".to_string())
    })?;

    let mut out = Vec::new();
    let mut encoder = gif::Encoder::new(&mut out, width, height, &quantized.palette)
        .map_err(|error| Error::Encode(format!("{error}")))?;
    let frame = gif::Frame::from_indexed_pixels(
        width,
        height,
        quantized.indices,
        quantized.transparent_index,
    );
    encoder
        .write_frame(&frame)
        .map_err(|error| Error::Encode(format!("{error}")))?;
    encoder
        .into_inner()
        .map_err(|error| Error::Encode(format!("{error}")))?;

    Ok((out, report))
}
