//! Netpbm decoding into the eikopixel super-model: P1–P6 (PBM/PGM/PPM, ASCII
//! and binary), P7 (PAM, including the common `CMYK`/`CMYK_ALPHA` tuple
//! types) and PFM (`PF` colour / `Pf` gray float).
//!
//! Ported from `craft-image-codecs` (`crates/image-codecs/src/codecs/pnm.rs`
//! in craft-libs), Copyright (c) 2026 ArtCraft Team and the craft-libs
//! contributors, MIT OR Apache-2.0. See the repository `NOTICE`.

use crate::loss;
use crate::{error::Error, Pnm};
use ::eikopixel::{ColorType, LossReport};

fn err(msg: impl std::fmt::Display) -> Error {
    Error::Format(msg.to_string())
}

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn skip_ws_and_comments(&mut self) {
        while self.pos < self.b.len() {
            let c = self.b[self.pos];
            if c == b'#' {
                while self.pos < self.b.len()
                    && self.b[self.pos] != b'\n'
                    && self.b[self.pos] != b'\r'
                {
                    self.pos += 1;
                }
            } else if c.is_ascii_whitespace() {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn token(&mut self) -> Result<&'a [u8], Error> {
        self.skip_ws_and_comments();
        let start = self.pos;
        while self.pos < self.b.len()
            && !self.b[self.pos].is_ascii_whitespace()
            && self.b[self.pos] != b'#'
        {
            self.pos += 1;
        }
        if start == self.pos {
            return Err(err("unexpected end of header"));
        }
        Ok(&self.b[start..self.pos])
    }

    fn uint(&mut self) -> Result<u32, Error> {
        let t = self.token()?;
        std::str::from_utf8(t)
            .ok()
            .and_then(|s| s.parse::<u32>().ok())
            .ok_or_else(|| err("invalid integer in header"))
    }

    /// Consume the single whitespace byte that separates header and raster.
    fn single_ws(&mut self) -> Result<(), Error> {
        match self.b.get(self.pos) {
            Some(c) if c.is_ascii_whitespace() => {
                self.pos += 1;
                Ok(())
            }
            _ => Err(err("missing whitespace after header")),
        }
    }

    /// P4–P6 permit a comment before the single raster separator.
    ///
    /// Netpbm PBM specification (7 November 2025), also referenced by PGM and
    /// PPM: <https://netpbm.sourceforge.net/doc/pbm.html>
    fn raw_pnm_separator(&mut self) -> Result<(), Error> {
        if self.b.get(self.pos) == Some(&b'#') {
            // The terminating CR or LF is the separator, not part of
            // the comment. Everything after it belongs to the raster.
            while self.pos < self.b.len() && self.b[self.pos] != b'\n' && self.b[self.pos] != b'\r'
            {
                self.pos += 1;
            }
        }
        self.single_ws()
    }

    /// PAM ends its header with an LF-terminated line, unlike P4–P6's single
    /// separator.
    fn pam_endhdr(&mut self) -> Result<(), Error> {
        while let Some(&c) = self.b.get(self.pos) {
            self.pos += 1;
            if c == b'\n' {
                // Stop at the first LF: whitespace and '#' after it are raster bytes.
                return Ok(());
            }
            if !c.is_ascii_whitespace() {
                return Err(err("unexpected data after PAM ENDHDR"));
            }
        }
        Err(err("unterminated PAM ENDHDR line"))
    }

    fn rest(&self) -> &'a [u8] {
        &self.b[self.pos.min(self.b.len())..]
    }
}

/// Whether a maxval selects 16-bit samples (256..=65535) rather than 8-bit
/// (1..=255).
fn wide_for_maxval(maxval: u32) -> Result<bool, Error> {
    match maxval {
        1..=255 => Ok(false),
        256..=65535 => Ok(true),
        _ => Err(err(format!("invalid maxval {maxval}"))),
    }
}

/// The decoded raster, built straight in the output representation. It is the
/// only buffer sized by the header, so the dimension limits budget all of it.
struct Samples {
    maxval: u32,
    wide: bool,
    bytes: Vec<u8>,
}

impl Samples {
    /// Reserve room for `cap` samples (callers bound `cap` by the file length
    /// where the header alone could overstate it).
    fn with_capacity(maxval: u32, cap: usize) -> Result<Self, Error> {
        let wide = wide_for_maxval(maxval)?;
        let sample_bytes = if wide { 2 } else { 1 };
        let len = cap
            .checked_mul(sample_bytes)
            .ok_or_else(|| Error::LimitsExceeded(format!("{cap} samples do not fit in memory")))?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(len).map_err(|_| {
            Error::LimitsExceeded(format!("cannot allocate {len} bytes for the image"))
        })?;
        Ok(Samples {
            maxval,
            wide,
            bytes,
        })
    }

    /// Append one raw value in `[0, maxval]`, rescaled to the full range of
    /// the output sample.
    fn push(&mut self, value: u32) -> Result<(), Error> {
        let maxval = self.maxval;
        if value > maxval {
            return Err(err("sample exceeds maxval"));
        }
        if self.wide {
            let scaled: u16 = if maxval == 65535 {
                value as u16
            } else {
                ((u64::from(value) * 65535 + u64::from(maxval) / 2) / u64::from(maxval)) as u16
            };
            self.bytes.extend_from_slice(&scaled.to_be_bytes());
        } else {
            let scaled: u8 = if maxval == 255 {
                value as u8
            } else {
                ((value * 255 + maxval / 2) / maxval) as u8
            };
            self.bytes.push(scaled);
        }
        Ok(())
    }

    fn into_model(self, width: u32, height: u32, color_type: ColorType) -> Pnm {
        Pnm {
            width,
            height,
            color_type,
            pixels: self.bytes,
            icc_profile: None,
            loss: LossReport::new(),
        }
    }
}

/// `w × h × channels` samples, checked against overflow.
fn sample_count(w: u32, h: u32, channels: usize) -> Result<usize, Error> {
    (w as usize)
        .checked_mul(h as usize)
        .and_then(|pixels| pixels.checked_mul(channels))
        .ok_or_else(|| {
            Error::LimitsExceeded(format!("{w}x{h}x{channels} samples do not fit in memory"))
        })
}

fn read_binary(data: &[u8], count: usize, maxval: u32) -> Result<Samples, Error> {
    let wide = wide_for_maxval(maxval)?;
    let byte_count = if wide {
        count
            .checked_mul(2)
            .ok_or_else(|| Error::LimitsExceeded("raster size overflows".to_string()))?
    } else {
        count
    };
    if data.len() < byte_count {
        return Err(err("truncated raster"));
    }
    let mut out = Samples::with_capacity(maxval, count)?;
    let raw = &data[..byte_count];
    if wide {
        for pair in raw.chunks_exact(2) {
            out.push(u32::from(u16::from_be_bytes([pair[0], pair[1]])))?;
        }
    } else {
        for &value in raw {
            out.push(u32::from(value))?;
        }
    }
    Ok(out)
}

/// The decoded raster, built straight in the output representation.
pub(crate) fn decode_model(bytes: &[u8]) -> Result<Pnm, Error> {
    if bytes.len() < 2 || bytes[0] != b'P' {
        return Err(err("not a Netpbm file"));
    }
    let kind = bytes[1];
    let mut r = Reader { b: bytes, pos: 2 };
    match kind {
        b'1' | b'4' => {
            let (w, h) = (r.uint()?, r.uint()?);
            crate::validate_dimensions(w, h)?;
            let n = sample_count(w, h, 1)?;
            let px = if kind == b'4' {
                r.raw_pnm_separator()?;
                let row = (w as usize).div_ceil(8);
                let data = r.rest();
                let needed = row.checked_mul(h as usize).ok_or_else(|| {
                    Error::LimitsExceeded("PBM raster size overflows".to_string())
                })?;
                if data.len() < needed {
                    return Err(err("truncated raster"));
                }
                let mut out = Vec::new();
                out.try_reserve_exact(n)
                    .map_err(|_| Error::LimitsExceeded("cannot allocate PBM raster".to_string()))?;
                for y in 0..h as usize {
                    for x in 0..w as usize {
                        let bit = (data[y * row + x / 8] >> (7 - x % 8)) & 1;
                        out.push(if bit == 1 { 0 } else { 255 });
                    }
                }
                out
            } else {
                // Each ASCII pixel takes at least a byte, so the file bounds the reservation.
                let mut out = Vec::new();
                let cap = n.min(r.rest().len());
                out.try_reserve_exact(cap)
                    .map_err(|_| Error::LimitsExceeded("cannot allocate PBM raster".to_string()))?;
                while out.len() < n {
                    r.skip_ws_and_comments();
                    match r.b.get(r.pos) {
                        Some(b'0') => out.push(255),
                        Some(b'1') => out.push(0),
                        Some(_) => return Err(err("invalid PBM digit")),
                        None => return Err(err("truncated raster")),
                    }
                    r.pos += 1;
                }
                out
            };
            Ok(Pnm {
                width: w,
                height: h,
                color_type: ColorType::Gray8,
                pixels: px,
                icc_profile: None,
                loss: LossReport::new(),
            })
        }
        b'2' | b'3' | b'5' | b'6' => {
            let (w, h, maxval) = (r.uint()?, r.uint()?, r.uint()?);
            let gray = matches!(kind, b'2' | b'5');
            let wide = wide_for_maxval(maxval)?;
            crate::validate_dimensions(w, h)?;
            let color_type = match (gray, wide) {
                (true, false) => ColorType::Gray8,
                (true, true) => ColorType::Gray16,
                (false, false) => ColorType::Rgb8,
                (false, true) => ColorType::Rgb16,
            };
            let channels = if gray { 1 } else { 3 };
            let n = sample_count(w, h, channels)?;
            let samples = if matches!(kind, b'5' | b'6') {
                r.raw_pnm_separator()?;
                read_binary(r.rest(), n, maxval)?
            } else {
                // Each ASCII sample is a digit and a separator, so the file bounds the reservation.
                let mut samples = Samples::with_capacity(maxval, n.min(r.rest().len() / 2 + 1))?;
                for _ in 0..n {
                    let value = r.uint()?;
                    samples.push(value)?;
                }
                samples
            };
            Ok(samples.into_model(w, h, color_type))
        }
        b'7' => decode_pam(&mut r),
        b'F' | b'f' => decode_pfm(&mut r, kind == b'f'),
        _ => Err(err("unknown Netpbm subtype")),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PamLayout {
    Gray,
    GrayAlpha,
    Rgb,
    Rgba,
    Cmyk,
    CmykAlpha,
}

fn decode_pam(r: &mut Reader<'_>) -> Result<Pnm, Error> {
    let (mut width, mut height, mut depth, mut maxval) = (None, None, None, None);
    let mut tupltype = String::new();
    loop {
        let tok = r.token()?;
        match tok {
            b"WIDTH" => width = Some(r.uint()?),
            b"HEIGHT" => height = Some(r.uint()?),
            b"DEPTH" => depth = Some(r.uint()?),
            b"MAXVAL" => maxval = Some(r.uint()?),
            b"TUPLTYPE" => {
                let t = r.token()?;
                if !tupltype.is_empty() {
                    tupltype.push(' ');
                }
                tupltype.push_str(std::str::from_utf8(t).map_err(|_| err("bad TUPLTYPE"))?);
            }
            b"ENDHDR" => break,
            _ => return Err(err("unknown PAM header field")),
        }
    }
    r.pam_endhdr()?;
    let (width, height, depth, maxval) = match (width, height, depth, maxval) {
        (Some(w), Some(h), Some(d), Some(m)) => (w, h, d, m),
        _ => return Err(err("incomplete PAM header")),
    };
    let layout = match (tupltype.as_str(), depth) {
        ("BLACKANDWHITE" | "GRAYSCALE", 1) | ("", 1) => PamLayout::Gray,
        ("BLACKANDWHITE_ALPHA" | "GRAYSCALE_ALPHA", 2) | ("", 2) => PamLayout::GrayAlpha,
        ("RGB", 3) | ("", 3) => PamLayout::Rgb,
        ("RGB_ALPHA", 4) | ("", 4) => PamLayout::Rgba,
        ("CMYK", 4) => PamLayout::Cmyk,
        ("CMYK_ALPHA", 5) => PamLayout::CmykAlpha,
        (t, d) => {
            return Err(Error::Unsupported(format!(
                "PAM tuple type {t:?} with depth {d}"
            )))
        }
    };
    crate::validate_dimensions(width, height)?;
    let wide = wide_for_maxval(maxval)?;
    let channels = depth as usize;
    let count = sample_count(width, height, channels)?;
    let samples = read_binary(r.rest(), count, maxval)?;
    let mut report = LossReport::new();

    let (color_type, pixels) = match layout {
        PamLayout::Gray => (
            if wide {
                ColorType::Gray16
            } else {
                ColorType::Gray8
            },
            samples.bytes,
        ),
        PamLayout::GrayAlpha => (
            if wide {
                ColorType::GrayAlpha16
            } else {
                ColorType::GrayAlpha8
            },
            samples.bytes,
        ),
        PamLayout::Rgb => (
            if wide {
                ColorType::Rgb16
            } else {
                ColorType::Rgb8
            },
            samples.bytes,
        ),
        PamLayout::Rgba => (
            if wide {
                ColorType::Rgba16
            } else {
                ColorType::Rgba8
            },
            samples.bytes,
        ),
        PamLayout::Cmyk => {
            if wide {
                report.push(format!(
                    "{}: 16-bit CMYK samples were reduced to 8-bit",
                    loss::BIT_DEPTH_REDUCED
                ));
                let mut out = Vec::with_capacity(count / 4 * 4);
                for pair in samples.bytes.chunks_exact(2) {
                    out.push(pair[0]);
                }
                (ColorType::Cmyk8, out)
            } else {
                (ColorType::Cmyk8, samples.bytes)
            }
        }
        PamLayout::CmykAlpha => {
            if wide {
                report.push(format!(
                    "{}: 16-bit CMYK_ALPHA samples were reduced to 8-bit",
                    loss::BIT_DEPTH_REDUCED
                ));
            }
            report.push(format!(
                "{}: PAM CMYK_ALPHA was converted to RGBA",
                loss::COLORSPACE_CONVERTED
            ));
            let step = if wide { 2 } else { 1 };
            let mut out = Vec::with_capacity(count / 5 * 4);
            for pixel in samples.bytes.chunks_exact(5 * step) {
                let sample = |i: usize| -> u8 { pixel[i * step] };
                let (c, m, y, k, a) = (sample(0), sample(1), sample(2), sample(3), sample(4));
                let convert = |channel: u8| -> u8 {
                    (u16::from(255 - channel) * u16::from(255 - k) / 255) as u8
                };
                out.extend_from_slice(&[convert(c), convert(m), convert(y), a]);
            }
            (ColorType::Rgba8, out)
        }
    };
    Ok(Pnm {
        width,
        height,
        color_type,
        pixels,
        icc_profile: None,
        loss: report,
    })
}

fn decode_pfm(r: &mut Reader<'_>, gray: bool) -> Result<Pnm, Error> {
    let (width, height) = (r.uint()?, r.uint()?);
    let scale: f32 = std::str::from_utf8(r.token()?)
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|s: &f32| s.is_finite() && *s != 0.0)
        .ok_or_else(|| err("invalid PFM scale"))?;
    r.single_ws()?;
    crate::validate_dimensions(width, height)?;
    let channels = if gray { 1 } else { 3 };
    let color_type = if gray {
        ColorType::Gray16
    } else {
        ColorType::Rgb16
    };
    let count = sample_count(width, height, channels)?;
    let byte_len = count
        .checked_mul(4)
        .ok_or_else(|| Error::LimitsExceeded("PFM raster size overflows".to_string()))?;
    let data = r.rest();
    if data.len() < byte_len {
        return Err(err("truncated raster"));
    }
    let little_endian = scale < 0.0;
    let mut out = Vec::new();
    out.try_reserve_exact(count * 2)
        .map_err(|_| Error::LimitsExceeded("cannot allocate PFM raster".to_string()))?;
    let mut report = LossReport::new();
    report.push(format!(
        "{}: PFM float samples were reduced to 16-bit integers",
        loss::PRECISION_REDUCED
    ));
    let row_bytes = width as usize * channels * 4;
    let mut range_clamped = false;
    let mut non_finite = false;
    // PFM rows are stored bottom-to-top: the first stored row is the bottom
    // row of the image, so read them in reverse for the top-first surface.
    for y in (0..height as usize).rev() {
        let start = y * row_bytes;
        let row = &data[start..start + row_bytes];
        for chunk in row.chunks_exact(4) {
            let value = if little_endian {
                f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]])
            } else {
                f32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]])
            };
            let normalized: u16 = if !value.is_finite() {
                non_finite = true;
                0
            } else if !(0.0..=1.0).contains(&value) {
                range_clamped = true;
                (f64::from(value.clamp(0.0, 1.0)) * 65535.0).round() as u16
            } else {
                (f64::from(value) * 65535.0).round() as u16
            };
            out.extend_from_slice(&normalized.to_be_bytes());
        }
    }
    if non_finite {
        report.push(format!(
            "{}: non-finite PFM samples were written as 0",
            loss::NON_FINITE_VALUES
        ));
    }
    if range_clamped {
        report.push(format!(
            "{}: PFM samples outside 0..=1 were clamped",
            loss::RANGE_CLAMPED
        ));
    }
    Ok(Pnm {
        width,
        height,
        color_type,
        pixels: out,
        icc_profile: None,
        loss: report,
    })
}
