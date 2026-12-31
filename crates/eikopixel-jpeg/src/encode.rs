//! JPEG encoding from an eikopixel surface.

use crate::loss;
use crate::{error::Error, ChromaSubsampling, EncodeOptions};
use ::eikopixel::{ColorType, LossReport, Surface};
use jpeg_encoder::{ChromaSubsamplingMethod, ColorType as JpegColorType, SamplingFactor};
use std::borrow::Cow;

fn sampling_factor(subsampling: ChromaSubsampling) -> SamplingFactor {
    match subsampling {
        ChromaSubsampling::R444 => SamplingFactor::R_4_4_4,
        ChromaSubsampling::R422 => SamplingFactor::R_4_2_2,
        ChromaSubsampling::R420 => SamplingFactor::R_4_2_0,
    }
}

/// Packed input handed to the JPEG encoder.
struct EncoderInput<'a> {
    color_type: JpegColorType,
    data: Cow<'a, [u8]>,
    /// Whether the input is YCbCr/RGB and therefore subject to chroma subsampling.
    chroma_loss: bool,
}

fn high_bytes(pixels: &[u8], input_channels: usize, output_channels: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixels.len() / 2 / input_channels * output_channels);
    for pixel in pixels.chunks_exact(input_channels * 2) {
        for channel in 0..output_channels {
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
    let mut out = Vec::with_capacity(indices.len() * 3);
    for &index in indices {
        let entry = surface.palette.get(usize::from(index)).ok_or_else(|| {
            Error::InvalidSurface(format!(
                "indexed surface references palette entry {index} but the palette has {} entries",
                surface.palette.len()
            ))
        })?;
        out.extend_from_slice(&[entry.red, entry.green, entry.blue]);
    }
    Ok((out, has_alpha))
}

fn prepare_input<'a>(
    surface: &'a Surface,
    report: &mut LossReport,
) -> Result<EncoderInput<'a>, Error> {
    match surface.color_type {
        ColorType::Rgb8 => {
            let data = surface
                .rgb8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            Ok(EncoderInput {
                color_type: JpegColorType::Rgb,
                data: Cow::Borrowed(data),
                chroma_loss: true,
            })
        }
        ColorType::Rgba8 => {
            let data = surface
                .rgba8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            report.push(format!(
                "{}: JPEG has no alpha channel; the alpha channel was dropped",
                loss::ALPHA_DROPPED
            ));
            Ok(EncoderInput {
                color_type: JpegColorType::Rgba,
                data: Cow::Borrowed(data),
                chroma_loss: true,
            })
        }
        ColorType::Gray8 => {
            let data = surface
                .gray8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            Ok(EncoderInput {
                color_type: JpegColorType::Luma,
                data: Cow::Borrowed(data),
                chroma_loss: false,
            })
        }
        ColorType::GrayAlpha8 => {
            let data = surface
                .gray_alpha8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            let luma: Vec<u8> = data.chunks_exact(2).map(|pixel| pixel[0]).collect();
            report.push(format!(
                "{}: JPEG has no alpha channel; the alpha channel was dropped",
                loss::ALPHA_DROPPED
            ));
            Ok(EncoderInput {
                color_type: JpegColorType::Luma,
                data: Cow::Owned(luma),
                chroma_loss: false,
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
                color_type: JpegColorType::Rgb,
                data: Cow::Owned(high_bytes(data, 3, 3)),
                chroma_loss: true,
            })
        }
        ColorType::Rgba16 => {
            let data = surface
                .rgba16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            report.push(format!(
                "{}: JPEG has no alpha channel; the alpha channel was dropped",
                loss::ALPHA_DROPPED
            ));
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            Ok(EncoderInput {
                color_type: JpegColorType::Rgb,
                data: Cow::Owned(high_bytes(data, 4, 3)),
                chroma_loss: true,
            })
        }
        ColorType::Gray16 => {
            let data = surface
                .gray16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            Ok(EncoderInput {
                color_type: JpegColorType::Luma,
                data: Cow::Owned(high_bytes(data, 1, 1)),
                chroma_loss: false,
            })
        }
        ColorType::GrayAlpha16 => {
            let data = surface
                .gray_alpha16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            report.push(format!(
                "{}: JPEG has no alpha channel; the alpha channel was dropped",
                loss::ALPHA_DROPPED
            ));
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            Ok(EncoderInput {
                color_type: JpegColorType::Luma,
                data: Cow::Owned(high_bytes(data, 2, 1)),
                chroma_loss: false,
            })
        }
        ColorType::Indexed8 => {
            let (data, has_alpha) = indexed_to_rgb(surface)?;
            if has_alpha {
                report.push(format!(
                    "{}: JPEG has no alpha channel; palette transparency was dropped",
                    loss::ALPHA_DROPPED
                ));
            }
            Ok(EncoderInput {
                color_type: JpegColorType::Rgb,
                data: Cow::Owned(data),
                chroma_loss: true,
            })
        }
        ColorType::Cmyk8 => {
            let data = surface
                .cmyk8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            Ok(EncoderInput {
                color_type: JpegColorType::Cmyk,
                data: Cow::Borrowed(data),
                chroma_loss: false,
            })
        }
    }
}

/// Encode a surface as a JPEG stream.
pub(crate) fn encode_surface(
    surface: &Surface,
    options: &EncodeOptions,
) -> Result<(Vec<u8>, LossReport), Error> {
    if !(1..=100).contains(&options.quality) {
        return Err(Error::Encode(format!(
            "quality {} is out of range (must be 1..=100)",
            options.quality
        )));
    }
    crate::validate_dimensions(surface.width, surface.height)?;

    let mut report = LossReport::new();
    report.push(format!(
        "{}: JPEG is a lossy format (quality {})",
        loss::LOSSY_COMPRESSION,
        options.quality
    ));

    let input = prepare_input(surface, &mut report)?;
    if input.chroma_loss && options.chroma_subsampling != ChromaSubsampling::R444 {
        report.push(format!(
            "{}: {} chroma subsampling",
            loss::CHROMA_SUBSAMPLING,
            options.chroma_subsampling.label()
        ));
    }

    let mut out = Vec::new();
    {
        let mut encoder = jpeg_encoder::Encoder::new(&mut out, options.quality);
        if input.chroma_loss {
            encoder.set_sampling_factor(sampling_factor(options.chroma_subsampling));
            encoder.set_chroma_subsampling_method(ChromaSubsamplingMethod::Average);
        } else {
            encoder.set_sampling_factor(SamplingFactor::R_4_4_4);
        }
        encoder.set_progressive(options.progressive);
        encoder.set_optimized_huffman_tables(options.optimize_huffman_tables);
        if let Some(interval) = options.restart_interval {
            encoder.set_restart_interval(interval);
        }
        if let Some(profile) = &surface.icc_profile {
            if let Err(error) = encoder.add_icc_profile(&profile.data) {
                report.push(format!(
                    "{}: ICC profile could not be embedded ({error})",
                    loss::METADATA_DROPPED
                ));
            }
        }
        let width = u16::try_from(surface.width).map_err(|_| {
            Error::LimitsExceeded("width does not fit the JPEG u16 dimension".to_string())
        })?;
        let height = u16::try_from(surface.height).map_err(|_| {
            Error::LimitsExceeded("height does not fit the JPEG u16 dimension".to_string())
        })?;
        encoder
            .encode(&input.data, width, height, input.color_type)
            .map_err(|error| Error::Encode(format!("{error}")))?;
    }

    Ok((out, report))
}
