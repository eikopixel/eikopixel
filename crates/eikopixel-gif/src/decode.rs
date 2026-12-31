//! GIF decoding into the eikopixel super-model (first frame only).

use crate::loss;
use crate::{error::Error, Gif, MAX_FRAME_BYTES};
use ::eikopixel::{IccProfile, LossReport};
use gif::{ColorOutput, DecodeOptions, DecodingError, MemoryLimit};
use std::io::Cursor;
use std::num::NonZeroU64;

fn map_decoding_error(error: DecodingError) -> Error {
    match error {
        DecodingError::MemoryLimit | DecodingError::OutOfMemory => {
            Error::LimitsExceeded(format!("GIF decoder memory limit: {error}"))
        }
        other => Error::Format(format!("{other}")),
    }
}

/// Decode the first frame of a GIF stream into the decoded-image model.
pub(crate) fn decode_model(bytes: &[u8]) -> Result<Gif, Error> {
    if bytes.len() < 6 || (&bytes[..6] != b"GIF87a" && &bytes[..6] != b"GIF89a") {
        return Err(Error::Format(
            "GIF signature (GIF87a or GIF89a) is missing".to_string(),
        ));
    }

    let mut options = DecodeOptions::new();
    options.set_color_output(ColorOutput::RGBA);
    options.set_memory_limit(MemoryLimit::Bytes(
        NonZeroU64::new(MAX_FRAME_BYTES).expect("non-zero frame limit"),
    ));
    options.check_frame_consistency(true);
    options.check_lzw_end_code(true);

    let mut decoder = options
        .read_info(Cursor::new(bytes))
        .map_err(map_decoding_error)?;
    let width = u32::from(decoder.width());
    let height = u32::from(decoder.height());
    crate::validate_dimensions(width, height)?;

    let icc_profile = decoder.icc_profile().map(IccProfile::new);
    let has_xmp = decoder.xmp_metadata().is_some();

    let (canvas, multi_frame) = {
        let frame = decoder
            .read_next_frame()
            .map_err(map_decoding_error)?
            .ok_or_else(|| Error::Format("GIF contains no image frames".to_string()))?;
        let frame_width = usize::from(frame.width);
        let frame_height = usize::from(frame.height);
        let expected = frame_width
            .checked_mul(frame_height)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| Error::LimitsExceeded("GIF frame buffer size overflows".to_string()))?;
        if frame.buffer.len() != expected {
            return Err(Error::Format(format!(
                "GIF frame is {} bytes, expected {expected}",
                frame.buffer.len()
            )));
        }
        let left = usize::from(frame.left);
        let top = usize::from(frame.top);
        let (canvas_width, canvas_height) = (width as usize, height as usize);
        if left + frame_width > canvas_width || top + frame_height > canvas_height {
            return Err(Error::Format(format!(
                "GIF frame {frame_width}x{frame_height} at ({left},{top}) exceeds the {width}x{height} logical screen"
            )));
        }
        let frame_pixels = frame.buffer.to_vec();
        let mut canvas = vec![0u8; canvas_width * canvas_height * 4];
        for row in 0..frame_height {
            let source = &frame_pixels[row * frame_width * 4..(row + 1) * frame_width * 4];
            let dest = ((top + row) * canvas_width + left) * 4;
            canvas[dest..dest + frame_width * 4].copy_from_slice(source);
        }
        let multi_frame = decoder
            .next_frame_info()
            .map_err(map_decoding_error)?
            .is_some();
        (canvas, multi_frame)
    };

    let mut report = LossReport::new();
    if multi_frame {
        report.push(format!(
            "{}: animated GIF carries additional frames; only the first frame was decoded",
            loss::ANIMATION_FIRST_FRAME_ONLY
        ));
    }
    if has_xmp {
        report.push(format!(
            "{}: XMP metadata is not carried by eikopixel::Surface",
            loss::METADATA_DROPPED
        ));
    }

    Ok(Gif {
        width,
        height,
        pixels: canvas,
        icc_profile,
        loss: report,
    })
}
