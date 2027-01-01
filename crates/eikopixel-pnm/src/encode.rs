//! Netpbm encoding from an eikopixel surface: P5/P6/P7 by default, ASCII
//! P2/P3 with [`PnmFlavor::Ascii`], and PFM (`PF`/`Pf`) with
//! [`PnmFlavor::Float`].
//!
//! The writer follows `craft-image-codecs` (`crates/image-codecs/src/codecs/pnm.rs`
//! in craft-libs), Copyright (c) 2026 ArtCraft Team and the craft-libs
//! contributors, MIT OR Apache-2.0. See the repository `NOTICE`.

use crate::loss;
use crate::{error::Error, PnmFlavor};
use ::eikopixel::{ColorType, LossReport, Surface};

fn invalid(error: impl std::fmt::Display) -> Error {
    Error::InvalidSurface(error.to_string())
}

/// Reduce any surface layout to one the Netpbm family stores: indexed
/// surfaces expand through their palette; every other layout is stored as is.
fn prepare(surface: &Surface) -> Result<(ColorType, Vec<u8>), Error> {
    match surface.color_type {
        ColorType::Gray8
        | ColorType::GrayAlpha8
        | ColorType::Rgb8
        | ColorType::Rgba8
        | ColorType::Gray16
        | ColorType::GrayAlpha16
        | ColorType::Rgb16
        | ColorType::Rgba16
        | ColorType::Cmyk8 => {
            let bytes = surface
                .pixels_as(surface.color_type)
                .map_err(invalid)?
                .to_vec();
            Ok((surface.color_type, bytes))
        }
        ColorType::Indexed8 => {
            let indices = surface.indexed8_pixels().map_err(invalid)?;
            if surface.palette.is_empty() && !indices.is_empty() {
                return Err(Error::InvalidSurface(
                    "indexed surface has pixels but an empty palette".to_string(),
                ));
            }
            let has_alpha = surface.palette.iter().any(|entry| entry.alpha != 255);
            let channels = if has_alpha { 4 } else { 3 };
            let mut out = Vec::with_capacity(indices.len() * channels);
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
    }
}

fn maxval(color_type: ColorType) -> u32 {
    if color_type.channel_bits() == 16 {
        65535
    } else {
        255
    }
}

fn channels(color_type: ColorType) -> usize {
    color_type.channels()
}

fn push_header(out: &mut Vec<u8>, tag: &str, width: u32, height: u32, maxval: u32) {
    out.extend_from_slice(format!("{tag}\n{width} {height}\n{maxval}\n").as_bytes());
}

fn encode_pgm_or_ppm(
    out: &mut Vec<u8>,
    width: u32,
    height: u32,
    color_type: ColorType,
    pixels: &[u8],
    ascii: bool,
) {
    let gray = matches!(color_type, ColorType::Gray8 | ColorType::Gray16);
    let tag = match (gray, ascii) {
        (true, false) => "P5",
        (true, true) => "P2",
        (false, false) => "P6",
        (false, true) => "P3",
    };
    push_header(out, tag, width, height, maxval(color_type));
    if ascii {
        let channels = channels(color_type);
        let wide = color_type.channel_bits() == 16;
        for row in 0..height as usize {
            let row_start = row * width as usize * channels * if wide { 2 } else { 1 };
            for x in 0..width as usize {
                if x > 0 {
                    out.push(b' ');
                }
                for channel in 0..channels {
                    if channel > 0 {
                        out.push(b' ');
                    }
                    let at = row_start + (x * channels + channel) * if wide { 2 } else { 1 };
                    let value = if wide {
                        u32::from(u16::from_be_bytes([pixels[at], pixels[at + 1]]))
                    } else {
                        u32::from(pixels[at])
                    };
                    out.extend_from_slice(value.to_string().as_bytes());
                }
            }
            out.push(b'\n');
        }
    } else {
        out.extend_from_slice(pixels);
    }
}

fn pam_tuple(color_type: ColorType) -> Result<(&'static str, usize), Error> {
    match color_type {
        ColorType::GrayAlpha8 | ColorType::GrayAlpha16 => Ok(("GRAYSCALE_ALPHA", 2)),
        ColorType::Rgba8 | ColorType::Rgba16 => Ok(("RGB_ALPHA", 4)),
        ColorType::Cmyk8 => Ok(("CMYK", 4)),
        other => Err(Error::InvalidSurface(format!(
            "{} cannot be written as a PAM tuple",
            other.label()
        ))),
    }
}

fn encode_pam(
    out: &mut Vec<u8>,
    width: u32,
    height: u32,
    color_type: ColorType,
    pixels: &[u8],
) -> Result<(), Error> {
    let (tuple, depth) = pam_tuple(color_type)?;
    out.extend_from_slice(
        format!(
            "P7\nWIDTH {width}\nHEIGHT {height}\nDEPTH {depth}\nMAXVAL {}\nTUPLTYPE {tuple}\nENDHDR\n",
            maxval(color_type)
        )
        .as_bytes(),
    );
    out.extend_from_slice(pixels);
    Ok(())
}

fn encode_pfm(
    out: &mut Vec<u8>,
    width: u32,
    height: u32,
    color_type: ColorType,
    pixels: &[u8],
) -> Result<(), Error> {
    let gray = match color_type {
        ColorType::Gray8 | ColorType::Gray16 => true,
        ColorType::Rgb8 | ColorType::Rgb16 => false,
        other => {
            return Err(Error::InvalidSurface(format!(
                "PFM cannot store {}",
                other.label()
            )))
        }
    };
    let tag = if gray { "Pf" } else { "PF" };
    let channels = if gray { 1 } else { 3 };
    let wide = color_type.channel_bits() == 16;
    out.extend_from_slice(format!("{tag}\n{width} {height}\n-1.0\n").as_bytes());
    let row_values = width as usize * channels;
    for row in (0..height as usize).rev() {
        for index in 0..row_values {
            let normalized = if wide {
                let at = (row * row_values + index) * 2;
                f32::from(u16::from_be_bytes([pixels[at], pixels[at + 1]])) / 65535.0
            } else {
                f32::from(pixels[row * row_values + index]) / 255.0
            };
            out.extend_from_slice(&normalized.to_le_bytes());
        }
    }
    Ok(())
}

/// Encode a surface as a Netpbm stream.
pub(crate) fn encode_surface(
    surface: &Surface,
    flavor: PnmFlavor,
) -> Result<(Vec<u8>, LossReport), Error> {
    crate::validate_dimensions(surface.width, surface.height)?;

    let mut report = LossReport::new();
    let (color_type, pixels) = prepare(surface)?;
    if surface.icc_profile.is_some() {
        report.push(format!(
            "{}: embedded ICC profile was not written (Netpbm carries no ICC metadata)",
            loss::METADATA_DROPPED
        ));
    }

    let width = surface.width;
    let height = surface.height;
    let mut out = Vec::new();
    match flavor {
        PnmFlavor::Float => encode_pfm(&mut out, width, height, color_type, &pixels)?,
        PnmFlavor::Ascii => match color_type {
            ColorType::Gray8 | ColorType::Gray16 | ColorType::Rgb8 | ColorType::Rgb16 => {
                encode_pgm_or_ppm(&mut out, width, height, color_type, &pixels, true);
            }
            _ => encode_pam(&mut out, width, height, color_type, &pixels)?,
        },
        PnmFlavor::Auto => match color_type {
            ColorType::Gray8 | ColorType::Gray16 | ColorType::Rgb8 | ColorType::Rgb16 => {
                encode_pgm_or_ppm(&mut out, width, height, color_type, &pixels, false);
            }
            _ => encode_pam(&mut out, width, height, color_type, &pixels)?,
        },
    }
    Ok((out, report))
}
