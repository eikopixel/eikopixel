//! TGA encoding from an eikopixel surface: RLE Targa types 10 and 11 (or
//! uncompressed types 2 and 3), rows bottom-up, alpha bits in the descriptor,
//! TGA 2.0 footer.
//!
//! Ported from `craft-image-codecs` (`crates/image-codecs/src/codecs/tga.rs`
//! in craft-libs), Copyright (c) 2026 ArtCraft Team and the craft-libs
//! contributors, MIT OR Apache-2.0. See the repository `NOTICE`.

use crate::error::Error;
use crate::loss;
use ::eikopixel::{ColorType, LossReport, Surface};

/// Most pixels one packet holds (a 7-bit count, plus one).
const MAX_PACKET: usize = 128;

/// The TGA 2.0 footer: no extension or developer area, then the signature.
const FOOTER: &[u8; 26] = b"\0\0\0\0\0\0\0\0TRUEVISION-XFILE.\0";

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

/// Convert any surface layout to one Targa stores natively, recording losses.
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
            let data = pixels_of(ColorType::Gray16)?;
            Ok((ColorType::Gray8, high_bytes(data, 1)))
        }
        ColorType::GrayAlpha16 => {
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            let data = pixels_of(ColorType::GrayAlpha16)?;
            Ok((ColorType::GrayAlpha8, high_bytes(data, 2)))
        }
        ColorType::Rgb16 => {
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            let data = pixels_of(ColorType::Rgb16)?;
            Ok((ColorType::Rgb8, high_bytes(data, 3)))
        }
        ColorType::Rgba16 => {
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            let data = pixels_of(ColorType::Rgba16)?;
            Ok((ColorType::Rgba8, high_bytes(data, 4)))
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
            let data = pixels_of(ColorType::Cmyk8)?;
            Ok((ColorType::Rgb8, cmyk_to_rgb(data)))
        }
    }
}

/// One scanline as run-length packets that end with it: a run of two or more
/// equal pixels is a run packet, anything else goes out in raw packets.
fn rle_row(row: &[u8], bpp: usize, out: &mut Vec<u8>) {
    let n = row.len() / bpp;
    let pixel = |i: usize| -> &[u8] { row.get(i * bpp..(i + 1) * bpp).unwrap_or(&[]) };
    let mut i = 0;
    while i < n {
        let mut run = 1;
        while i + run < n && run < MAX_PACKET && pixel(i + run) == pixel(i) {
            run += 1;
        }
        if run >= 2 {
            out.push(0x80 | (run - 1) as u8);
            out.extend_from_slice(pixel(i));
            i += run;
            continue;
        }
        // Raw until two equal pixels start a run, the packet is full or the row
        // ends. The first pixel always goes in: it differs from the one after
        // it, or it is the row's last.
        let start = i;
        while i < n
            && i - start < MAX_PACKET
            && !(i > start && i + 1 < n && pixel(i) == pixel(i + 1))
        {
            i += 1;
        }
        out.push((i - start - 1) as u8);
        out.extend_from_slice(row.get(start * bpp..i * bpp).unwrap_or(&[]));
    }
}

/// Encode a surface as a TGA stream.
pub(crate) fn encode_surface(surface: &Surface, rle: bool) -> Result<(Vec<u8>, LossReport), Error> {
    crate::validate_dimensions(surface.width, surface.height)?;

    let mut report = LossReport::new();
    let (color_type, pixels) = prepare(surface, &mut report)?;
    if surface.icc_profile.is_some() {
        report.push(format!(
            "{}: embedded ICC profile was not written (TGA carries no ICC metadata)",
            loss::METADATA_DROPPED
        ));
    }
    let (bpp, base_type, alpha_bits) = match color_type {
        ColorType::Gray8 => (1usize, 3u8, 0u8),
        ColorType::GrayAlpha8 => (2, 3, 8),
        ColorType::Rgb8 => (3, 2, 0),
        ColorType::Rgba8 => (4, 2, 8),
        other => {
            return Err(Error::InvalidSurface(format!(
                "{} is not a TGA layout",
                other.label()
            )))
        }
    };
    let image_type = if rle { base_type + 8 } else { base_type };
    let width = surface.width as u16;
    let height = surface.height as u16;
    let row_bytes = width as usize * bpp;

    let mut out = Vec::with_capacity(18 + pixels.len() + pixels.len() / MAX_PACKET + FOOTER.len());
    out.extend_from_slice(&[0, 0, image_type, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&[(bpp * 8) as u8, alpha_bits]);

    let mut px = vec![0u8; row_bytes];
    for y in (0..height as usize).rev() {
        px.copy_from_slice(&pixels[y * row_bytes..(y + 1) * row_bytes]);
        // Targa stores colour as BGR.
        if bpp >= 3 {
            for pixel in px.chunks_exact_mut(bpp) {
                pixel.swap(0, 2);
            }
        }
        if rle {
            rle_row(&px, bpp, &mut out);
        } else {
            out.extend_from_slice(&px);
        }
    }
    out.extend_from_slice(FOOTER);
    Ok((out, report))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Ported from craft-image-codecs tests/it/tga.rs and
    // crates/image-codecs/src/codecs/tga.rs (MIT OR Apache-2.0).

    #[test]
    fn run_packets_at_the_128_pixel_boundary() {
        for bpp in 1..=4 {
            for (pixels, headers) in [
                (1usize, vec![0u8]),
                (2, vec![0x81]),
                (127, vec![0xfe]),
                (128, vec![0xff]),
                (129, vec![0xff, 0]),
            ] {
                let pixel: Vec<u8> = (1..=bpp as u8).collect();
                let mut encoded = Vec::new();
                rle_row(&pixel.repeat(pixels), bpp, &mut encoded);
                let expected: Vec<u8> = headers
                    .into_iter()
                    .flat_map(|header| std::iter::once(header).chain(pixel.iter().copied()))
                    .collect();
                assert_eq!(encoded, expected, "{pixels} pixels, {bpp} bytes per pixel");
            }
        }
    }

    #[test]
    fn raw_packets_at_the_128_pixel_boundary() {
        for bpp in 1..=4 {
            for pixels in [1usize, 2, 127, 128, 129] {
                let row: Vec<u8> = (0..pixels).flat_map(|x| vec![x as u8; bpp]).collect();
                let mut encoded = Vec::new();
                rle_row(&row, bpp, &mut encoded);
                let mut expected = vec![(pixels.min(128) - 1) as u8];
                expected.extend_from_slice(&row[..pixels.min(128) * bpp]);
                if pixels > 128 {
                    expected.push(0);
                    expected.extend_from_slice(&row[128 * bpp..]);
                }
                assert_eq!(encoded, expected, "{pixels} pixels, {bpp} bytes per pixel");
            }
        }
    }

    #[test]
    fn raw_packets_stop_before_a_run_of_complete_pixels() {
        let a = [10, 20, 30, 40];
        let b = [10, 20, 30, 41];
        let c = [50, 60, 70, 80];
        let row = [a, b, c, c, a].concat();
        let mut encoded = Vec::new();
        rle_row(&row, 4, &mut encoded);
        assert_eq!(
            encoded,
            [
                vec![1],
                a.to_vec(),
                b.to_vec(),
                vec![0x81],
                c.to_vec(),
                vec![0],
                a.to_vec()
            ]
            .concat()
        );
    }
}
