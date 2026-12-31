//! JPEG XL decoding into the eikopixel super-model.

use crate::loss;
use crate::{error::Error, Jxl, MAX_METADATA_BYTES};
use ::eikopixel::{ColorType, IccProfile, LossReport};
use jxl_oxide::frame::Encoding;
use jxl_oxide::{FrameBufferSample, ImageStream, JxlImage, PixelFormat};

fn map_decode_error(error: Box<dyn std::error::Error + Send + Sync>) -> Error {
    let message = error.to_string();
    let lower = message.to_ascii_lowercase();
    if lower.contains("unsupported") || lower.contains("not supported") {
        Error::Unsupported(message)
    } else {
        Error::Format(message)
    }
}

fn has_jxl_signature(bytes: &[u8]) -> bool {
    (bytes.len() >= 2 && bytes[0] == 0xff && bytes[1] == 0x0a)
        || (bytes.len() >= 12 && &bytes[4..8] == b"JXL ")
}

fn read_samples<T>(stream: &mut ImageStream<'_>, count: usize) -> Result<Vec<T>, Error>
where
    T: FrameBufferSample + Default + Copy,
{
    let mut samples = vec![T::default(); count];
    let written = stream.write_to_buffer(&mut samples);
    if written != count {
        return Err(Error::Format(format!(
            "JPEG XL stream ended after {written} of {count} samples"
        )));
    }
    Ok(samples)
}

fn wide_to_bytes(samples: &[u16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * 2);
    for &sample in samples {
        out.extend_from_slice(&sample.to_be_bytes());
    }
    out
}

fn u16_to_u8(value: u16) -> u8 {
    ((u32::from(value) * 255 + u32::from(u16::MAX) / 2) / u32::from(u16::MAX)) as u8
}

/// Decode a JPEG XL stream into the decoded-image model.
pub(crate) fn decode_model(bytes: &[u8]) -> Result<Jxl, Error> {
    if !has_jxl_signature(bytes) {
        return Err(Error::Format(
            "JPEG XL signature (FF 0A or a JXL container box) is missing".to_string(),
        ));
    }

    let image = JxlImage::builder().read(bytes).map_err(map_decode_error)?;
    let width = image.width();
    let height = image.height();
    crate::validate_dimensions(width, height)?;

    let pixel_format = image.pixel_format();
    let keyframes = image.num_loaded_keyframes();
    let metadata = &image.image_header().metadata;
    let bits_per_sample = metadata.bit_depth.bits_per_sample();
    let xyb_encoded = metadata.xyb_encoded;
    let frame_encoding = image.frame_header(0).map(|header| header.encoding);

    let mut report = LossReport::new();
    if matches!(frame_encoding, Some(Encoding::VarDct)) || xyb_encoded {
        report.push(format!(
            "{}: JPEG XL lossy compression; decoded pixels approximate the source image",
            loss::LOSSY_COMPRESSION
        ));
    }
    if keyframes > 1 {
        report.push(format!(
            "{}: animated JPEG XL carries {keyframes} keyframes; only the first keyframe was decoded",
            loss::ANIMATION_FIRST_FRAME_ONLY
        ));
    }

    let mut icc_profile = None;
    if let Some(profile) = image.original_icc() {
        if profile.is_empty() {
            // An empty profile carries nothing; ignore it.
        } else if profile.len() <= MAX_METADATA_BYTES as usize {
            icc_profile = Some(IccProfile::new(profile.to_vec()));
        } else {
            report.push(format!(
                "{}: ICC profile of {} bytes exceeds the {MAX_METADATA_BYTES}-byte limit",
                loss::METADATA_DROPPED,
                profile.len()
            ));
        }
    }
    let aux = image.aux_boxes();
    let has_exif = aux
        .first_exif()
        .map(|data| data.has_data())
        .unwrap_or(false);
    let has_xml = aux.first_xml().has_data();
    if has_exif || has_xml {
        let mut present = Vec::new();
        if has_exif {
            present.push("EXIF");
        }
        if has_xml {
            present.push("XMP");
        }
        report.push(format!(
            "{}: {} metadata are not carried by eikopixel::Surface",
            loss::METADATA_DROPPED,
            present.join("/")
        ));
    }

    let render = image.render_frame(0).map_err(map_decode_error)?;
    let mut stream = render.stream();
    let stream_width = stream.width();
    let stream_height = stream.height();
    let stream_channels = stream.channels() as usize;
    if stream_width != width || stream_height != height {
        return Err(Error::Format(format!(
            "decoder produced a {stream_width}x{stream_height} frame for a {width}x{height} image"
        )));
    }
    let pixel_count = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| Error::LimitsExceeded("decoded pixel buffer size overflows".to_string()))?;
    let expected_channels = pixel_format.channels();
    if stream_channels != expected_channels {
        return Err(Error::Format(format!(
            "decoder produced {stream_channels} channels for {} layout (expected {expected_channels})",
            pixel_format_name(pixel_format)
        )));
    }
    let total = pixel_count
        .checked_mul(stream_channels)
        .ok_or_else(|| Error::LimitsExceeded("decoded sample buffer size overflows".to_string()))?;

    let wide = bits_per_sample > 8;
    let (color_type, pixels) = match pixel_format {
        PixelFormat::Gray | PixelFormat::Graya | PixelFormat::Rgb | PixelFormat::Rgba => {
            if wide {
                let samples = read_samples::<u16>(&mut stream, total)?;
                let color_type = match pixel_format {
                    PixelFormat::Gray => ColorType::Gray16,
                    PixelFormat::Graya => ColorType::GrayAlpha16,
                    PixelFormat::Rgb => ColorType::Rgb16,
                    PixelFormat::Rgba => ColorType::Rgba16,
                    _ => unreachable!(),
                };
                (color_type, wide_to_bytes(&samples))
            } else {
                let samples = read_samples::<u8>(&mut stream, total)?;
                let color_type = match pixel_format {
                    PixelFormat::Gray => ColorType::Gray8,
                    PixelFormat::Graya => ColorType::GrayAlpha8,
                    PixelFormat::Rgb => ColorType::Rgb8,
                    PixelFormat::Rgba => ColorType::Rgba8,
                    _ => unreachable!(),
                };
                (color_type, samples)
            }
        }
        PixelFormat::Cmyk | PixelFormat::Cmyka => {
            let with_alpha = pixel_format == PixelFormat::Cmyka;
            let mut bytes = if wide {
                report.push(format!(
                    "{}: {} {bits_per_sample}-bit channels were reduced to 8-bit",
                    loss::BIT_DEPTH_REDUCED,
                    pixel_format_name(pixel_format)
                ));
                let samples = read_samples::<u16>(&mut stream, total)?;
                samples.into_iter().map(u16_to_u8).collect::<Vec<u8>>()
            } else {
                read_samples::<u8>(&mut stream, total)?
            };
            let channels = if with_alpha { 5 } else { 4 };
            let mut cmyk = Vec::with_capacity(pixel_count * 4);
            for pixel in bytes.chunks_exact(channels) {
                cmyk.extend_from_slice(&pixel[..4]);
            }
            if with_alpha {
                report.push(format!(
                    "{}: the alpha channel of a CMYKA image was dropped",
                    loss::ALPHA_DROPPED
                ));
            }
            bytes = cmyk;
            (ColorType::Cmyk8, bytes)
        }
    };

    Ok(Jxl {
        width,
        height,
        color_type,
        pixels,
        icc_profile,
        loss: report,
    })
}

fn pixel_format_name(pixel_format: PixelFormat) -> &'static str {
    match pixel_format {
        PixelFormat::Gray => "gray",
        PixelFormat::Graya => "gray+alpha",
        PixelFormat::Rgb => "RGB",
        PixelFormat::Rgba => "RGBA",
        PixelFormat::Cmyk => "CMYK",
        PixelFormat::Cmyka => "CMYKA",
    }
}
