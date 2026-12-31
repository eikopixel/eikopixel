//! WebP encoding from an eikopixel surface.

use crate::loss;
use crate::{error::Error, EncodeOptions};
use ::eikopixel::{ColorType, LossReport, Surface};
use image_webp::{ColorType as WebpColorType, EncoderParams, WebPEncoder};
use std::borrow::Cow;

struct EncoderInput<'a> {
    color_type: WebpColorType,
    data: Cow<'a, [u8]>,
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

fn indexed_to_rgb(surface: &Surface) -> Result<(Vec<u8>, bool), Error> {
    let indices = surface
        .indexed8_pixels()
        .map_err(|error| Error::InvalidSurface(error.to_string()))?;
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
        out.extend_from_slice(&[entry.red, entry.green, entry.blue]);
        if has_alpha {
            out.push(entry.alpha);
        }
    }
    Ok((out, has_alpha))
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

fn prepare_input<'a>(
    surface: &'a Surface,
    report: &mut LossReport,
) -> Result<EncoderInput<'a>, Error> {
    match surface.color_type {
        ColorType::Gray8 => Ok(EncoderInput {
            color_type: WebpColorType::L8,
            data: Cow::Borrowed(
                surface
                    .gray8_pixels()
                    .map_err(|error| Error::InvalidSurface(error.to_string()))?,
            ),
        }),
        ColorType::GrayAlpha8 => Ok(EncoderInput {
            color_type: WebpColorType::La8,
            data: Cow::Borrowed(
                surface
                    .gray_alpha8_pixels()
                    .map_err(|error| Error::InvalidSurface(error.to_string()))?,
            ),
        }),
        ColorType::Rgb8 => Ok(EncoderInput {
            color_type: WebpColorType::Rgb8,
            data: Cow::Borrowed(
                surface
                    .rgb8_pixels()
                    .map_err(|error| Error::InvalidSurface(error.to_string()))?,
            ),
        }),
        ColorType::Rgba8 => Ok(EncoderInput {
            color_type: WebpColorType::Rgba8,
            data: Cow::Borrowed(
                surface
                    .rgba8_pixels()
                    .map_err(|error| Error::InvalidSurface(error.to_string()))?,
            ),
        }),
        ColorType::Gray16 => {
            let data = surface
                .gray16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            Ok(EncoderInput {
                color_type: WebpColorType::L8,
                data: Cow::Owned(high_bytes(data, 1)),
            })
        }
        ColorType::GrayAlpha16 => {
            let data = surface
                .gray_alpha16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            Ok(EncoderInput {
                color_type: WebpColorType::La8,
                data: Cow::Owned(high_bytes(data, 2)),
            })
        }
        ColorType::Rgb16 => {
            let data = surface
                .rgb16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            Ok(EncoderInput {
                color_type: WebpColorType::Rgb8,
                data: Cow::Owned(high_bytes(data, 3)),
            })
        }
        ColorType::Rgba16 => {
            let data = surface
                .rgba16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            Ok(EncoderInput {
                color_type: WebpColorType::Rgba8,
                data: Cow::Owned(high_bytes(data, 4)),
            })
        }
        ColorType::Indexed8 => {
            let (data, has_alpha) = indexed_to_rgb(surface)?;
            Ok(EncoderInput {
                color_type: if has_alpha {
                    WebpColorType::Rgba8
                } else {
                    WebpColorType::Rgb8
                },
                data: Cow::Owned(data),
            })
        }
        ColorType::Cmyk8 => {
            let data = surface
                .cmyk8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            report.push(format!(
                "{}: CMYK was converted to RGB",
                loss::COLORSPACE_CONVERTED
            ));
            Ok(EncoderInput {
                color_type: WebpColorType::Rgb8,
                data: Cow::Owned(cmyk_to_rgb(data)),
            })
        }
    }
}

/// Encode a surface as a WebP stream.
pub(crate) fn encode_surface(
    surface: &Surface,
    options: &EncodeOptions,
) -> Result<(Vec<u8>, LossReport), Error> {
    if options.quality > 100 {
        return Err(Error::Encode(format!(
            "quality {} is out of range (must be 0..=100)",
            options.quality
        )));
    }
    crate::validate_dimensions(surface.width, surface.height)?;

    let mut report = LossReport::new();
    if options.lossy {
        report.push(format!(
            "{}: lossy WebP (VP8) encoding at quality {}",
            loss::LOSSY_COMPRESSION,
            options.quality
        ));
    }
    let input = prepare_input(surface, &mut report)?;

    let mut out = Vec::new();
    {
        let mut encoder = WebPEncoder::new(&mut out);
        let mut params = EncoderParams::default();
        params.use_predictor_transform = options.use_predictor_transform;
        params.use_lossy = options.lossy;
        params.lossy_quality = options.quality;
        encoder.set_params(params);
        if let Some(profile) = &surface.icc_profile {
            encoder.set_icc_profile(profile.data.clone());
        }
        encoder
            .encode(&input.data, surface.width, surface.height, input.color_type)
            .map_err(|error| Error::Encode(format!("{error}")))?;
    }

    Ok((out, report))
}
