//! DDS encoding from an eikopixel surface: an uncompressed legacy 2D texture
//! (luminance, luminance + alpha, BGRX RGBA or BGRA), adapted from the
//! legacy pixel-format table of `craft-dds` (`crates/dds/src/lib.rs` in
//! craft-libs), Copyright (c) 2026 ArtCraft Team and the craft-libs
//! contributors, MIT OR Apache-2.0. See the repository `NOTICE`.

use crate::error::Error;
use crate::loss;
use ::eikopixel::{ColorType, LossReport, Surface};

const HEADER: usize = 128;
const DDSD_CAPS: u32 = 0x1;
const DDSD_HEIGHT: u32 = 0x2;
const DDSD_WIDTH: u32 = 0x4;
const DDSD_PITCH: u32 = 0x8;
const DDSD_PIXELFORMAT: u32 = 0x1000;
const DDPF_ALPHAPIXELS: u32 = 0x1;
const DDPF_RGB: u32 = 0x40;
const DDPF_LUMINANCE: u32 = 0x2_0000;
const DDSCAPS_TEXTURE: u32 = 0x1000;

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

/// Convert any surface layout to an uncompressed DDS layout (`Gray8`,
/// `GrayAlpha8`, `Rgb8` or `Rgba8`), recording losses.
fn prepare(surface: &Surface, report: &mut LossReport) -> Result<(ColorType, Vec<u8>), Error> {
    let pixels_of = |color_type: ColorType| -> Result<&[u8], Error> {
        surface
            .pixels_as(color_type)
            .map_err(|error| Error::InvalidSurface(error.to_string()))
    };
    match surface.color_type {
        ColorType::Gray8 => Ok((ColorType::Gray8, pixels_of(ColorType::Gray8)?.to_vec())),
        ColorType::GrayAlpha8 => Ok((
            ColorType::GrayAlpha8,
            pixels_of(ColorType::GrayAlpha8)?.to_vec(),
        )),
        ColorType::Rgb8 => Ok((ColorType::Rgb8, pixels_of(ColorType::Rgb8)?.to_vec())),
        ColorType::Rgba8 => Ok((ColorType::Rgba8, pixels_of(ColorType::Rgba8)?.to_vec())),
        ColorType::Gray16 => {
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            Ok((
                ColorType::Gray8,
                high_bytes(pixels_of(ColorType::Gray16)?, 1),
            ))
        }
        ColorType::GrayAlpha16 => {
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            Ok((
                ColorType::GrayAlpha8,
                high_bytes(pixels_of(ColorType::GrayAlpha16)?, 2),
            ))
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

fn put_u32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

/// Encode a surface as an uncompressed legacy DDS texture.
pub(crate) fn encode_surface(
    surface: &Surface,
    _options: &crate::EncodeOptions,
) -> Result<(Vec<u8>, LossReport), Error> {
    crate::validate_dimensions(surface.width, surface.height)?;

    let mut report = LossReport::new();
    let (color_type, pixels) = prepare(surface, &mut report)?;
    if surface.icc_profile.is_some() {
        report.push(format!(
            "{}: embedded ICC profile was not written (DDS carries no ICC metadata)",
            loss::METADATA_DROPPED
        ));
    }

    let (pixel_flags, bits, masks, storage): (u32, u32, [u32; 4], Vec<u8>) = match color_type {
        ColorType::Gray8 => (DDPF_LUMINANCE, 8, [0xff, 0, 0, 0], pixels),
        ColorType::GrayAlpha8 => (
            DDPF_LUMINANCE | DDPF_ALPHAPIXELS,
            16,
            [0xff, 0, 0, 0xff00],
            pixels,
        ),
        ColorType::Rgb8 => {
            // BGRX, with the unused byte set to 255.
            let mut out = Vec::with_capacity(pixels.len() / 3 * 4);
            for pixel in pixels.chunks_exact(3) {
                out.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
            }
            (DDPF_RGB, 32, [0xff_0000, 0xff00, 0xff, 0], out)
        }
        ColorType::Rgba8 => {
            // BGRA.
            let mut out = Vec::with_capacity(pixels.len());
            for pixel in pixels.chunks_exact(4) {
                out.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
            }
            (
                DDPF_RGB | DDPF_ALPHAPIXELS,
                32,
                [0xff_0000, 0xff00, 0xff, 0xff00_0000],
                out,
            )
        }
        other => {
            return Err(Error::InvalidSurface(format!(
                "{} is not an uncompressed DDS layout",
                other.label()
            )))
        }
    };
    let row_bytes = surface.width as usize * (bits as usize / 8);
    let pitch = u32::try_from(row_bytes)
        .map_err(|_| Error::LimitsExceeded("DDS row pitch exceeds u32".to_string()))?;
    let mut out = vec![0u8; HEADER + storage.len()];
    out[..4].copy_from_slice(b"DDS ");
    put_u32(&mut out, 4, 124);
    put_u32(
        &mut out,
        8,
        DDSD_CAPS | DDSD_HEIGHT | DDSD_WIDTH | DDSD_PIXELFORMAT | DDSD_PITCH,
    );
    put_u32(&mut out, 12, surface.height);
    put_u32(&mut out, 16, surface.width);
    put_u32(&mut out, 20, pitch);
    put_u32(&mut out, 28, 1);
    put_u32(&mut out, 76, 32);
    put_u32(&mut out, 80, pixel_flags);
    put_u32(&mut out, 88, bits);
    for (index, mask) in masks.into_iter().enumerate() {
        put_u32(&mut out, 92 + 4 * index, mask);
    }
    put_u32(&mut out, 108, DDSCAPS_TEXTURE);
    out[HEADER..].copy_from_slice(&storage);
    Ok((out, report))
}
