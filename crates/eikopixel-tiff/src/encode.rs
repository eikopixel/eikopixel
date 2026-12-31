//! TIFF encoding from an eikopixel surface.

use crate::loss;
use crate::{error::Error, TiffCompression};
use ::eikopixel::{ColorType, LossReport, Surface};
use std::borrow::Cow;
use std::io::Cursor;
use tiff::encoder::colortype;
use tiff::encoder::{Compression, DeflateLevel, ImageEncoder, TiffEncoder, TiffValue};
use tiff::tags::{Tag, Type};
use tiff::TiffError;

/// A byte slice written as a TIFF UNDEFINED value (used for the ICC profile tag).
struct Undefined<'a>(&'a [u8]);

impl TiffValue for Undefined<'_> {
    const BYTE_LEN: u8 = 1;
    const FIELD_TYPE: Type = Type::UNDEFINED;

    fn count(&self) -> usize {
        self.0.len()
    }

    fn data(&self) -> Cow<'_, [u8]> {
        Cow::Borrowed(self.0)
    }
}

fn map_encode_error(error: TiffError) -> Error {
    match &error {
        TiffError::UnsupportedError(_) => Error::Unsupported(format!("{error}")),
        _ => Error::Encode(format!("{error}")),
    }
}

enum PixelLayout {
    Gray8(Vec<u8>),
    Rgb8(Vec<u8>),
    Rgba8(Vec<u8>),
    Cmyk8(Vec<u8>),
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

fn prepare_layout(surface: &Surface, report: &mut LossReport) -> Result<PixelLayout, Error> {
    let reduce = |report: &mut LossReport| {
        report.push(format!(
            "{}: 16-bit channels were reduced to 8-bit",
            loss::BIT_DEPTH_REDUCED
        ));
    };
    match surface.color_type {
        ColorType::Rgb8 => Ok(PixelLayout::Rgb8(
            surface
                .rgb8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?
                .to_vec(),
        )),
        ColorType::Rgba8 => Ok(PixelLayout::Rgba8(
            surface
                .rgba8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?
                .to_vec(),
        )),
        ColorType::Gray8 => Ok(PixelLayout::Gray8(
            surface
                .gray8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?
                .to_vec(),
        )),
        ColorType::GrayAlpha8 => {
            let data = surface
                .gray_alpha8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            let mut rgba = Vec::with_capacity(data.len() * 2);
            for pixel in data.chunks_exact(2) {
                rgba.extend_from_slice(&[pixel[0], pixel[0], pixel[0], pixel[1]]);
            }
            Ok(PixelLayout::Rgba8(rgba))
        }
        ColorType::Rgb16 => {
            let data = surface
                .rgb16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            reduce(report);
            Ok(PixelLayout::Rgb8(high_bytes(data, 3)))
        }
        ColorType::Rgba16 => {
            let data = surface
                .rgba16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            reduce(report);
            Ok(PixelLayout::Rgba8(high_bytes(data, 4)))
        }
        ColorType::Gray16 => {
            let data = surface
                .gray16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            reduce(report);
            Ok(PixelLayout::Gray8(high_bytes(data, 1)))
        }
        ColorType::GrayAlpha16 => {
            let data = surface
                .gray_alpha16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            reduce(report);
            let reduced = high_bytes(data, 2);
            let mut rgba = Vec::with_capacity(reduced.len() * 2);
            for pixel in reduced.chunks_exact(2) {
                rgba.extend_from_slice(&[pixel[0], pixel[0], pixel[0], pixel[1]]);
            }
            Ok(PixelLayout::Rgba8(rgba))
        }
        ColorType::Indexed8 => {
            let (data, has_alpha) = indexed_to_rgb(surface)?;
            if has_alpha {
                Ok(PixelLayout::Rgba8(data))
            } else {
                Ok(PixelLayout::Rgb8(data))
            }
        }
        ColorType::Cmyk8 => Ok(PixelLayout::Cmyk8(
            surface
                .cmyk8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?
                .to_vec(),
        )),
    }
}

fn compression_option(compression: TiffCompression) -> Compression {
    match compression {
        TiffCompression::Uncompressed => Compression::Uncompressed,
        TiffCompression::Lzw => Compression::Lzw,
        TiffCompression::Deflate => Compression::Deflate(DeflateLevel::Balanced),
    }
}

fn write_image<C: tiff::encoder::colortype::ColorType, W: std::io::Write + std::io::Seek>(
    encoder: &mut TiffEncoder<W>,
    width: u32,
    height: u32,
    data: &[C::Inner],
    icc: Option<&[u8]>,
) -> Result<(), Error>
where
    [C::Inner]: TiffValue,
{
    let mut image: ImageEncoder<'_, W, C, tiff::encoder::TiffKindStandard> = encoder
        .new_image::<C>(width, height)
        .map_err(map_encode_error)?;
    if let Some(profile) = icc {
        image
            .encoder()
            .write_tag(Tag::IccProfile, Undefined(profile))
            .map_err(map_encode_error)?;
    }
    image.write_data(data).map_err(map_encode_error)
}

/// Encode a surface as a TIFF stream.
pub(crate) fn encode_surface(
    surface: &Surface,
    compression: TiffCompression,
) -> Result<(Vec<u8>, LossReport), Error> {
    crate::validate_dimensions(surface.width, surface.height)?;

    let mut report = LossReport::new();
    let layout = prepare_layout(surface, &mut report)?;
    let icc = surface
        .icc_profile
        .as_ref()
        .map(|profile| profile.data.as_slice());

    let mut cursor = Cursor::new(Vec::new());
    {
        let mut encoder = TiffEncoder::new(&mut cursor).map_err(map_encode_error)?;
        encoder = encoder.with_compression(compression_option(compression));
        match &layout {
            PixelLayout::Gray8(data) => write_image::<colortype::Gray8, _>(
                &mut encoder,
                surface.width,
                surface.height,
                data,
                icc,
            )?,
            PixelLayout::Rgb8(data) => write_image::<colortype::RGB8, _>(
                &mut encoder,
                surface.width,
                surface.height,
                data,
                icc,
            )?,
            PixelLayout::Rgba8(data) => write_image::<colortype::RGBA8, _>(
                &mut encoder,
                surface.width,
                surface.height,
                data,
                icc,
            )?,
            PixelLayout::Cmyk8(data) => write_image::<colortype::CMYK8, _>(
                &mut encoder,
                surface.width,
                surface.height,
                data,
                icc,
            )?,
        }
    }

    Ok((cursor.into_inner(), report))
}
