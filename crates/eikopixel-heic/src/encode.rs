//! HEIC encoding from an eikopixel surface.

use crate::loss;
use crate::{error::Error, ChromaFormat, EncodeOptions, EncodeSpeed};
use ::eikopixel::{ColorType, LossReport, Surface};
use heifer::{
    encode_with_metadata_and_format, EncodeFormat, EncodeOptions as HeiferEncodeOptions,
    EncodeSpeed as HeiferEncodeSpeed, Image as HeiferImage, Metadata,
};

fn high_bytes(pixels: &[u8], input_channels: usize, output_channels: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixels.len() / 2 / input_channels * output_channels);
    for pixel in pixels.chunks_exact(input_channels * 2) {
        for channel in 0..output_channels {
            out.push(pixel[channel * 2]);
        }
    }
    out
}

fn push_rgb(samples: &mut Vec<u16>, rgb: &[u8]) {
    samples.reserve(rgb.len() / 3 * 4);
    for pixel in rgb.chunks_exact(3) {
        samples.extend_from_slice(&[
            u16::from(pixel[0]),
            u16::from(pixel[1]),
            u16::from(pixel[2]),
            255,
        ]);
    }
}

fn push_gray(samples: &mut Vec<u16>, gray: &[u8]) {
    samples.reserve(gray.len() * 4);
    for &value in gray {
        let value = u16::from(value);
        samples.extend_from_slice(&[value, value, value, 255]);
    }
}

fn push_gray_alpha(samples: &mut Vec<u16>, gray_alpha: &[u8]) -> bool {
    samples.reserve(gray_alpha.len() / 2 * 4);
    let mut has_alpha = false;
    for pixel in gray_alpha.chunks_exact(2) {
        let value = u16::from(pixel[0]);
        let alpha = pixel[1];
        has_alpha |= alpha != 255;
        samples.extend_from_slice(&[value, value, value, u16::from(alpha)]);
    }
    has_alpha
}

fn push_rgba(samples: &mut Vec<u16>, rgba: &[u8]) -> bool {
    samples.reserve(rgba.len());
    let mut has_alpha = false;
    for pixel in rgba.chunks_exact(4) {
        has_alpha |= pixel[3] != 255;
        samples.extend_from_slice(&[
            u16::from(pixel[0]),
            u16::from(pixel[1]),
            u16::from(pixel[2]),
            u16::from(pixel[3]),
        ]);
    }
    has_alpha
}

fn push_indexed(surface: &Surface, samples: &mut Vec<u16>) -> Result<bool, Error> {
    let indices = surface
        .indexed8_pixels()
        .map_err(|error| Error::InvalidSurface(error.to_string()))?;
    if surface.palette.is_empty() && !indices.is_empty() {
        return Err(Error::InvalidSurface(
            "indexed surface has pixels but an empty palette".to_string(),
        ));
    }
    let mut has_alpha = false;
    samples.reserve(indices.len() * 4);
    for &index in indices {
        let entry = surface.palette.get(usize::from(index)).ok_or_else(|| {
            Error::InvalidSurface(format!(
                "indexed surface references palette entry {index} but the palette has {} entries",
                surface.palette.len()
            ))
        })?;
        has_alpha |= entry.alpha != 255;
        samples.extend_from_slice(&[
            u16::from(entry.red),
            u16::from(entry.green),
            u16::from(entry.blue),
            u16::from(entry.alpha),
        ]);
    }
    Ok(has_alpha)
}

fn push_cmyk(cmyk: &[u8], samples: &mut Vec<u16>) {
    samples.reserve(cmyk.len());
    for pixel in cmyk.chunks_exact(4) {
        let k = u16::from(pixel[3]);
        for channel in &pixel[..3] {
            let value = u16::from(255 - channel) * (255 - k) / 255;
            samples.push(value);
        }
        samples.push(255);
    }
}

/// Build the RGBA-16 sample buffer handed to the HEIC encoder.
fn prepare_samples(surface: &Surface, report: &mut LossReport) -> Result<(Vec<u16>, bool), Error> {
    let pixel_count = (surface.width as usize)
        .checked_mul(surface.height as usize)
        .ok_or_else(|| Error::LimitsExceeded("pixel count overflows".to_string()))?;
    let mut samples = Vec::with_capacity(pixel_count.saturating_mul(4));
    let has_alpha = match surface.color_type {
        ColorType::Rgb8 => {
            let data = surface
                .rgb8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            push_rgb(&mut samples, data);
            false
        }
        ColorType::Rgba8 => {
            let data = surface
                .rgba8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            push_rgba(&mut samples, data)
        }
        ColorType::Gray8 => {
            let data = surface
                .gray8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            push_gray(&mut samples, data);
            false
        }
        ColorType::GrayAlpha8 => {
            let data = surface
                .gray_alpha8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            push_gray_alpha(&mut samples, data)
        }
        ColorType::Rgb16 => {
            let data = surface
                .rgb16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            push_rgb(&mut samples, &high_bytes(data, 3, 3));
            false
        }
        ColorType::Rgba16 => {
            let data = surface
                .rgba16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            push_rgba(&mut samples, &high_bytes(data, 4, 4))
        }
        ColorType::Gray16 => {
            let data = surface
                .gray16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            push_gray(&mut samples, &high_bytes(data, 1, 1));
            false
        }
        ColorType::GrayAlpha16 => {
            let data = surface
                .gray_alpha16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            push_gray_alpha(&mut samples, &high_bytes(data, 2, 2))
        }
        ColorType::Indexed8 => push_indexed(surface, &mut samples)?,
        ColorType::Cmyk8 => {
            let data = surface
                .cmyk8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            report.push(format!(
                "{}: CMYK was converted to RGB",
                loss::COLORSPACE_CONVERTED
            ));
            push_cmyk(data, &mut samples);
            false
        }
    };
    Ok((samples, has_alpha))
}

fn heifer_format(format: ChromaFormat) -> EncodeFormat {
    match format {
        ChromaFormat::Ycbcr420 => EncodeFormat::Ycbcr420,
        ChromaFormat::Ycbcr422 => EncodeFormat::Ycbcr422,
        ChromaFormat::Ycbcr444 => EncodeFormat::Ycbcr444,
        ChromaFormat::Lossless => EncodeFormat::Lossless,
    }
}

fn heifer_speed(speed: EncodeSpeed) -> HeiferEncodeSpeed {
    match speed {
        EncodeSpeed::Fast => HeiferEncodeSpeed::Fast,
        EncodeSpeed::Medium => HeiferEncodeSpeed::Medium,
        EncodeSpeed::Slow => HeiferEncodeSpeed::Slow,
    }
}

/// Encode a surface as a HEIC stream.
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
    if options.chroma_format != ChromaFormat::Lossless {
        report.push(format!(
            "{}: HEIC lossy compression at quality {}",
            loss::LOSSY_COMPRESSION,
            options.quality
        ));
    }
    match options.chroma_format {
        ChromaFormat::Ycbcr420 | ChromaFormat::Ycbcr422 => {
            report.push(format!(
                "{}: {} chroma subsampling",
                loss::CHROMA_SUBSAMPLING,
                options.chroma_format.label()
            ));
        }
        ChromaFormat::Ycbcr444 | ChromaFormat::Lossless => {}
    }

    let (samples, has_alpha) = prepare_samples(surface, &mut report)?;
    let metadata = match &surface.icc_profile {
        Some(profile) if !profile.data.is_empty() => {
            Metadata::new().with_icc_profile(profile.data.clone())
        }
        _ => Metadata::new(),
    };

    let image = HeiferImage {
        width: surface.width,
        height: surface.height,
        bit_depth: 8,
        has_alpha,
        data: samples,
    };
    let heifer_options = HeiferEncodeOptions::new()
        .with_quality(options.quality)
        .with_speed(heifer_speed(options.speed));
    let bytes = encode_with_metadata_and_format(
        &image,
        &metadata,
        heifer_format(options.chroma_format),
        &heifer_options,
    )
    .map_err(|error| Error::Encode(format!("{error}")))?;

    Ok((bytes, report))
}
