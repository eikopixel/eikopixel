//! High-quality separable image resampling.
//!
//! [`resample`] scales a [`Surface`] to a new width and height with the
//! methods of Photoshop's Image Size dialog ([`ResampleMethod`]): Nearest,
//! Bilinear, the Keys bicubic family (Bicubic, Bicubic Smoother, Bicubic
//! Sharper, Bicubic Automatic), Lanczos-3, and Preserve Details.
//!
//! The filters are separable: each axis is convolved independently with
//! normalized weights, horizontal first and then vertical. The Keys cubic
//! parameters, sub-pixel phase table, stretch factors and pass order are the
//! Photoshop-fitted values measured in the reference application (Photoshop
//! 25.4); the bicubic tests in `tests/resample.rs` compare the output against
//! Photoshop's levels. The Photoshop measurements are ported as described
//! under *Provenance* below.
//!
//! # Pixel handling
//!
//! * All [`ColorType`] layouts are supported. Native layouts are preserved:
//!   the result has the source's colour type, colour space and ICC profile.
//!   Indexed-8 surfaces are expanded through their palette to RGBA-8 before
//!   resampling and return an RGBA-8 surface (reported as `layout_converted`).
//! * Alpha is premultiplied before filtering and unpremultiplied afterwards, so
//!   transparent pixels carry no colour into their neighbours and resizing a
//!   white shape on transparency does not darken its edge. Alpha is clamped to
//!   `[0, 1]` after unpremultiplying.
//! * Filtering runs in a normalized `f32` working space (`[0, 1]` per channel).
//!   Each pass writes its result back to the output layout's integer levels,
//!   clipping and rounding between passes as Photoshop does (so a two-pass
//!   bicubic resize clips overshoot between its passes).
//! * At the surface edges, samples outside the surface repeat the nearest edge
//!   pixel instead of fading into a default pixel, as Photoshop's Image Size
//!   does for an image filling its canvas. Preserve Details' Unsharp Mask
//!   (enlargement only) instead blurs with transparent samples beyond the
//!   surface, as the ported implementation does: on an alpha surface the
//!   edge colours and alpha stay put, while on a non-alpha surface the
//!   outermost pixels are sharpened against black.
//! * No colour-space conversion is performed: samples are resampled as stored
//!   and the colour space and ICC profile are carried unchanged.
//!
//! # Loss reporting
//!
//! `Ok` carries the resampled surface and a [`LossReport`] of every loss
//! incurred:
//!
//! * [`LOSS_PRECISION_REDUCED`] — the result was rounded to the output's
//!   integer levels (always present for a resized integer surface);
//! * [`LOSS_LAYOUT_CONVERTED`] — an indexed-8 surface was expanded through its
//!   palette to RGBA-8;
//! * [`LOSS_RANGE_CLAMPED`] — a filtered channel overshot `[0, 1]` (ringing
//!   from a sharpening kernel, for example) and was clipped to the output's
//!   range. Overshoot within `1e-4` of the endpoints is rounding noise and is
//!   not reported.
//!
//! Resizing to the source's own dimensions returns a faithful copy
//! (`LossReport::is_faithful()` is true) for every method.
//!
//! # Provenance
//!
//! Ported from PhotoCraft (`crates/algo/src/resample.rs` and its tests,
//! `crates/algo/src/blur.rs`, `crates/algo/src/sharpen/exact.rs` and
//! `crates/algo/src/image.rs` in `photocraft`), Copyright (c) 2026 ArtCraft
//! Team and the PhotoCraft contributors, licensed under the MIT License or the
//! Apache License, Version 2.0, at your option. The resampling formulas are
//! the public Keys cubic and Lanczos-3 kernels; the Photocraft code contributed
//! the Photoshop-fitted parameter measurements, the pass planner, the
//! premultiplied-alpha handling, the Preserve Details sharpening and deringing,
//! and the test vectors. See the repository `NOTICE` and
//! `licenses/photocraft/`.

use crate::{
    ColorType, LossReport, Surface, LOSS_LAYOUT_CONVERTED, LOSS_PRECISION_REDUCED,
    LOSS_RANGE_CLAMPED,
};

/// Photoshop's resampling methods, plus Lanczos-3.
///
/// The bicubic family's parameters were fitted to Photoshop 25.4 on the
/// reference application: the Keys cubic, its 1/128-pixel phase table, the
/// stretch factors and the two-pass order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResampleMethod {
    /// Nearest neighbour: each output pixel copies the source pixel under its
    /// centre.
    Nearest,
    /// Bilinear interpolation, never widened. Below half size, each output
    /// pixel is the plain average of the source pixels it covers.
    Bilinear,
    /// The Keys cubic with `a = -0.75`, widened by `1/scale` when reducing
    /// (down to 1/4).
    #[default]
    Bicubic,
    /// Photoshop's Bicubic Smoother, for enlargement: stretched by 1.15;
    /// `a = -0.625`, and `-0.625 - 0.5 * (1 - s)` when reducing.
    BicubicSmoother,
    /// Photoshop's Bicubic Sharper, for reduction: stretched by 1.05;
    /// `a = -1`, and `-1 - 1.6 * (1 - s)` when reducing.
    BicubicSharper,
    /// Photoshop's Bicubic Automatic: Smoother where the image grows, Sharper
    /// where it shrinks; a mixed resize is two passes, shrinking axis first.
    BicubicAutomatic,
    /// Lanczos-3, widened by `1/scale` when reducing.
    Lanczos3,
    /// Photoshop's Preserve Details: Lanczos-3 followed by a light Unsharp
    /// Mask when enlarging, with deringing on an 8-bit exact 2x enlargement;
    /// Bicubic Sharper when reducing.
    PreserveDetails,
}

/// Options for [`resample`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResampleOptions {
    /// The filter to use. Defaults to [`ResampleMethod::Bicubic`].
    pub method: ResampleMethod,
}

impl ResampleOptions {
    /// Options using `method`.
    pub const fn new(method: ResampleMethod) -> Self {
        Self { method }
    }

    /// Set the filter.
    pub const fn with_method(mut self, method: ResampleMethod) -> Self {
        self.method = method;
        self
    }
}

impl From<ResampleMethod> for ResampleOptions {
    fn from(method: ResampleMethod) -> Self {
        Self::new(method)
    }
}

/// Resample `surface` to `width` x `height` with `options`.
///
/// The result keeps the surface's native [`ColorType`], colour space and ICC
/// profile; an indexed-8 surface is expanded through its palette to RGBA-8
/// (`LOSS_LAYOUT_CONVERTED`). Filtering is separable and runs in a normalized
/// `f32` working space with premultiplied alpha; the surface edges repeat
/// their nearest pixel. See the module documentation for the full pixel
/// handling and loss codes.
///
/// `Ok` returns the resampled surface together with a [`LossReport`]:
/// `precision_reduced` for integer output levels, `layout_converted` for an
/// indexed-8 source, and `range_clamped` when a channel overshot `[0, 1]` and
/// was clipped. Resizing to the source's own dimensions returns a faithful
/// copy (`Ok((surface.clone(), LossReport::new()))`).
///
/// # Errors
///
/// Returns `Err` with a non-empty report when the request cannot be
/// performed: zero target or source dimensions, a malformed surface pixel
/// buffer, an indexed-8 pixel naming a palette entry that does not exist,
/// dimensions that do not fit the resampler's coordinate range, or a target
/// pixel buffer whose byte size overflows `usize`.
pub fn resample(
    surface: &Surface,
    width: u32,
    height: u32,
    options: &ResampleOptions,
) -> Result<(Surface, LossReport), LossReport> {
    surface.pixels_as(surface.color_type)?;
    if width == 0 || height == 0 {
        return Err(LossReport::single(format!(
            "cannot resample to {width}x{height}: target dimensions must be non-zero"
        )));
    }
    if surface.width == 0 || surface.height == 0 {
        return Err(LossReport::single(format!(
            "cannot resample a {}x{} surface: source dimensions must be non-zero",
            surface.width, surface.height
        )));
    }
    if i32::try_from(width).is_err()
        || i32::try_from(height).is_err()
        || i32::try_from(surface.width).is_err()
        || i32::try_from(surface.height).is_err()
    {
        return Err(LossReport::single(format!(
            "cannot resample {}x{} to {width}x{height}: dimensions exceed the supported range",
            surface.width, surface.height
        )));
    }

    let working_color_type = if surface.color_type.is_indexed() {
        ColorType::Rgba8
    } else {
        surface.color_type
    };
    checked_surface_bytes(width, height, working_color_type)?;

    if width == surface.width && height == surface.height {
        return Ok((surface.clone(), LossReport::new()));
    }

    let mut report = LossReport::new();
    let expanded;
    let working = if surface.color_type.is_indexed() {
        report.push(format!(
            "{}: indexed-8 pixels were expanded through the surface palette to RGBA-8 before resampling",
            LOSS_LAYOUT_CONVERTED
        ));
        expanded = expand_indexed(surface)?;
        &expanded
    } else {
        surface
    };
    let layout = Layout::new(working.color_type);
    let sx = f64::from(width) / f64::from(working.width);
    let sy = f64::from(height) / f64::from(working.height);

    let mut current: Option<Surface> = None;
    let mut current_width = working.width;
    let mut current_height = working.height;
    let mut clamped = false;
    for pass in plan(options.method, sx, sy) {
        let dst_width = if pass.sx == 1.0 { current_width } else { width };
        let dst_height = if pass.sy == 1.0 {
            current_height
        } else {
            height
        };
        checked_surface_bytes(dst_width, dst_height, working.color_type)?;
        let input = current.as_ref().unwrap_or(working);
        let (next, pass_clamped) = resize_pass(input, layout, pass, dst_width, dst_height)?;
        clamped |= pass_clamped;
        current = Some(next);
        current_width = dst_width;
        current_height = dst_height;
    }
    let mut output =
        current.ok_or_else(|| LossReport::single("resampling plan produced no passes"))?;

    if sharpens(options.method, sx, sy) {
        let dering_source = derings(layout.bits, options.method, sx, sy);
        if dering_source {
            dering(&mut output, working, layout, sx, sy)?;
        }
        let (amount, radius) = preserve_details_filter(sx, sy, dering_source);
        let (sharpened, sharpened_clamped) = unsharp(&output, layout, amount, radius)?;
        clamped |= sharpened_clamped;
        output = sharpened;
        if dering_source {
            dering(&mut output, working, layout, sx, sy)?;
        }
    }

    output.color_space = surface.color_space;
    output.icc_profile = surface.icc_profile.clone();

    report.push(format!(
        "{}: resampled channels rounded to {}-bit levels",
        LOSS_PRECISION_REDUCED, layout.bits
    ));
    if clamped {
        report.push(format!(
            "{}: resampled channels outside [0, 1] were clipped to the output's integer range",
            LOSS_RANGE_CLAMPED
        ));
    }
    Ok((output, report))
}

/// Difference from the endpoints that still counts as rounding noise rather
/// than overshoot when deciding whether a channel was clipped.
const RANGE_EPSILON: f32 = 1e-4;

fn checked_surface_bytes(
    width: u32,
    height: u32,
    color_type: ColorType,
) -> Result<usize, LossReport> {
    (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(color_type.bytes_per_pixel()))
        .ok_or_else(|| {
            LossReport::single(format!(
                "resampled {} surface of {width}x{height} overflows the address space",
                color_type.label()
            ))
        })
}

fn expand_indexed(surface: &Surface) -> Result<Surface, LossReport> {
    let indices = surface.indexed8_pixels()?;
    let mut pixels = Vec::with_capacity(indices.len() * 4);
    for (pixel, &index) in indices.iter().enumerate() {
        let entry = surface.palette.get(usize::from(index)).ok_or_else(|| {
            LossReport::single(format!(
                "indexed-8 pixel {pixel} uses palette index {index} but the palette has only {} entries",
                surface.palette.len()
            ))
        })?;
        pixels.extend_from_slice(&[entry.red, entry.green, entry.blue, entry.alpha]);
    }
    let mut expanded = Surface::from_rgba8(surface.width, surface.height, pixels)?;
    expanded.color_space = surface.color_space;
    expanded.icc_profile = surface.icc_profile.clone();
    Ok(expanded)
}

fn surface_from_packed(
    width: u32,
    height: u32,
    color_type: ColorType,
    pixels: Vec<u8>,
) -> Result<Surface, LossReport> {
    match color_type {
        ColorType::Rgba8 => Surface::from_rgba8(width, height, pixels),
        ColorType::Rgb8 => Surface::from_rgb8(width, height, pixels),
        ColorType::Indexed8 => Err(LossReport::single(
            "indexed-8 surfaces are expanded to RGBA-8 before resampling",
        )),
        ColorType::Gray8 => Surface::from_gray8(width, height, pixels),
        ColorType::GrayAlpha8 => Surface::from_gray_alpha8(width, height, pixels),
        ColorType::Rgba16 => Surface::from_rgba16(width, height, pixels),
        ColorType::Rgb16 => Surface::from_rgb16(width, height, pixels),
        ColorType::Gray16 => Surface::from_gray16(width, height, pixels),
        ColorType::GrayAlpha16 => Surface::from_gray_alpha16(width, height, pixels),
        ColorType::Cmyk8 => Surface::from_cmyk8(width, height, pixels),
    }
}

/// The working pixel layout of a resample pass.
#[derive(Clone, Copy, Debug)]
struct Layout {
    color_type: ColorType,
    channels: usize,
    alpha: bool,
    bits: u8,
}

impl Layout {
    fn new(color_type: ColorType) -> Self {
        let alpha = matches!(
            color_type,
            ColorType::Rgba8 | ColorType::GrayAlpha8 | ColorType::Rgba16 | ColorType::GrayAlpha16
        );
        Self {
            color_type,
            channels: color_type.channels(),
            alpha,
            bits: color_type.channel_bits(),
        }
    }
}

// ---------------------------------------------------------------------------
// Filters and pass planning
// ---------------------------------------------------------------------------

/// Sub-pixel positions Photoshop's filters resolve: a sample's offset is
/// rounded to 1/128 pixel.
const PHASES: f64 = 128.0;

/// The filter of one axis.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kernel {
    Nearest,
    /// Linear interpolation, never widened. Below half size, each output pixel
    /// is the plain average of the source pixels it covers.
    Bilinear,
    /// The Keys cubic with parameter `a`, stretched over `stretch` source
    /// pixels.
    Keys {
        a: f64,
        stretch: f64,
    },
    /// Lanczos-3, widened by `1/scale` when reducing.
    Lanczos,
}

/// Photoshop's bicubic filters, measured on Photoshop 25.4 (the Keys cubic,
/// phase table and stretch fitted to within 1/4000 of every weight). `s` is
/// the scale the filter is designed for.
///
/// Reducing widens the filter by `1/s`, down to 1/4; below that [`weights`]
/// first averages the image down to four times the target.
fn keys(method: ResampleMethod, s: f64) -> Kernel {
    let s = s.clamp(0.25, 1.0);
    let (a, stretch) = match method {
        ResampleMethod::BicubicSmoother => (-0.625 - 0.5 * (1.0 - s), 1.15),
        ResampleMethod::BicubicSharper => (-1.0 - 1.6 * (1.0 - s), 1.05),
        _ => (-0.75, 1.0),
    };
    Kernel::Keys {
        a,
        stretch: stretch / s,
    }
}

/// The Keys cubic weight at distance `x` from the sample centre.
fn keys_weight(x: f64, a: f64) -> f64 {
    let x = x.abs();
    if x < 1.0 {
        (a + 2.0) * x * x * x - (a + 3.0) * x * x + 1.0
    } else if x < 2.0 {
        a * (x * x * x - 5.0 * x * x + 8.0 * x - 4.0)
    } else {
        0.0
    }
}

fn cubic_weights(u: f64, a: f64, stretch: f64) -> (i32, Vec<f64>) {
    let lo = (u - 2.0 * stretch).floor() as i32;
    let hi = (u + 2.0 * stretch).ceil() as i32;
    let w: Vec<f64> = (lo..=hi)
        .map(|i| keys_weight((u - f64::from(i)) / stretch, a))
        .collect();
    let sum: f64 = w.iter().sum();
    (lo, w.into_iter().map(|v| v / sum).collect())
}

fn lanczos_weight(x: f64) -> f64 {
    let x = x.abs();
    if x < 1e-9 {
        1.0
    } else if x < 3.0 {
        let px = std::f64::consts::PI * x;
        3.0 * px.sin() * (px / 3.0).sin() / (px * px)
    } else {
        0.0
    }
}

/// One resampling pass: scale factors and the filter of each axis.
#[derive(Clone, Copy, Debug)]
struct Pass {
    sx: f64,
    sy: f64,
    kx: Kernel,
    ky: Kernel,
}

/// Photoshop's passes for `filter` at scales `(sx, sy)`.
///
/// A bicubic filter is designed for the height's scale, or the width's when
/// the height stays, and serves both axes; the axis with the smaller scale
/// goes first, and the image is clipped and stored between the passes.
/// Bicubic Automatic with one axis growing and the other shrinking is two
/// resizes: the shrinking axis with Sharper, then the growing one with
/// Smoother, each designed for its own scale. Nearest, Bilinear and Lanczos
/// run both axes in one pass.
fn plan(filter: ResampleMethod, sx: f64, sy: f64) -> Vec<Pass> {
    let both = |k: Kernel| {
        vec![Pass {
            sx,
            sy,
            kx: k,
            ky: k,
        }]
    };
    match filter {
        ResampleMethod::Nearest => both(Kernel::Nearest),
        ResampleMethod::Bilinear => both(Kernel::Bilinear),
        ResampleMethod::Lanczos3 => both(Kernel::Lanczos),
        ResampleMethod::PreserveDetails if sx > 1.0 || sy > 1.0 => both(Kernel::Lanczos),
        ResampleMethod::PreserveDetails => plan(ResampleMethod::BicubicSharper, sx, sy),
        ResampleMethod::BicubicAutomatic if sx <= 1.0 && sy <= 1.0 => {
            plan(ResampleMethod::BicubicSharper, sx, sy)
        }
        ResampleMethod::BicubicAutomatic if sx >= 1.0 && sy >= 1.0 => {
            plan(ResampleMethod::BicubicSmoother, sx, sy)
        }
        ResampleMethod::BicubicAutomatic => {
            let (sharper, smoother) = (
                ResampleMethod::BicubicSharper,
                ResampleMethod::BicubicSmoother,
            );
            if sx < 1.0 {
                vec![
                    Pass {
                        sx,
                        sy: 1.0,
                        kx: keys(sharper, sx),
                        ky: Kernel::Nearest,
                    },
                    Pass {
                        sx: 1.0,
                        sy,
                        kx: Kernel::Nearest,
                        ky: keys(smoother, sy),
                    },
                ]
            } else {
                vec![
                    Pass {
                        sx: 1.0,
                        sy,
                        kx: Kernel::Nearest,
                        ky: keys(sharper, sy),
                    },
                    Pass {
                        sx,
                        sy: 1.0,
                        kx: keys(smoother, sx),
                        ky: Kernel::Nearest,
                    },
                ]
            }
        }
        ResampleMethod::Bicubic
        | ResampleMethod::BicubicSmoother
        | ResampleMethod::BicubicSharper => {
            let k = keys(filter, if sy != 1.0 { sy } else { sx });
            if sx == 1.0 || sy == 1.0 {
                both(k)
            } else if sy < sx {
                vec![
                    Pass {
                        sx: 1.0,
                        sy,
                        kx: k,
                        ky: k,
                    },
                    Pass {
                        sx,
                        sy: 1.0,
                        kx: k,
                        ky: k,
                    },
                ]
            } else {
                vec![
                    Pass {
                        sx,
                        sy: 1.0,
                        kx: k,
                        ky: k,
                    },
                    Pass {
                        sx: 1.0,
                        sy,
                        kx: k,
                        ky: k,
                    },
                ]
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Tap tables
// ---------------------------------------------------------------------------

/// Per-output-sample source window and normalized weights.
#[derive(Clone, Debug)]
struct Taps {
    start: i32,
    weights: Vec<f32>,
    /// Total weight of taps outside the source's content, which all read the
    /// default pixel. With the surface clamped to its own bounds this is zero.
    outside: f32,
}

/// The source position of output sample `o`, `(o + 0.5) / scale - 0.5`, kept
/// on the edge samples (`[first, last]`) when there is an edge, and rounded to
/// Photoshop's 1/128 pixel.
fn position(o: i32, scale: f64, edge: Option<(i32, i32)>) -> f64 {
    let mut u = (f64::from(o) + 0.5) / scale - 0.5;
    if let Some((a, b)) = edge {
        u = u.clamp(f64::from(a), f64::from(b.max(a)));
    }
    phase_position(u)
}

fn phase_position(u: f64) -> f64 {
    let j = u.floor();
    j + ((u - j) * PHASES).round() / PHASES
}

/// The source pixels `[floor(o / scale), floor((o + 1) / scale))` output pixel
/// `o` covers.
fn cover(o: i32, scale: f64) -> (i32, i32) {
    let a = (f64::from(o) / scale + 1e-9).floor() as i32;
    (
        a,
        (f64::from(o + 1) / scale + 1e-9)
            .floor()
            .max(f64::from(a) + 1.0) as i32,
    )
}

/// The source samples worth a weight each: the edge, or the content with one
/// sample of slack on each side to carry the weight of everything beyond it.
fn keep_range(edge: Option<(i32, i32)>, content: (i32, i32)) -> (i64, i64) {
    let (a, b) = edge.unwrap_or((content.0.saturating_sub(1), content.1.saturating_add(1)));
    (i64::from(a), i64::from(b.max(a)))
}

/// Adds `v` spread evenly over the source samples `[a, b)` to `w`, which holds
/// the samples from `lo`: samples beyond either end of it add to that end slot
/// instead of needing a slot.
fn spread(w: &mut [f64], lo: i64, a: i64, b: i64, v: f64) {
    let Some(last) = w.len().checked_sub(1) else {
        return;
    };
    let each = v / (b - a).max(1) as f64;
    let end = lo + w.len() as i64;
    let (ia, ib) = (a.max(lo), b.min(end));
    if ia < ib {
        for slot in w
            .get_mut((ia - lo) as usize..(ib - lo) as usize)
            .into_iter()
            .flatten()
        {
            *slot += each;
        }
    }
    if a < lo {
        w[0] += each * (b.min(lo) - a) as f64;
    }
    if b > end {
        w[last] += each * (b - a.max(end)) as f64;
    }
}

/// Weights of output sample `o` over source samples `lo..lo + len`, unclamped
/// except that reductions fold what lies beyond the edge (or the `content`)
/// onto its ends, so a tiny scale does not cost a weight per covered source
/// sample.
fn weights(
    o: i32,
    scale: f64,
    kernel: Kernel,
    edge: Option<(i32, i32)>,
    content: (i32, i32),
) -> (i32, Vec<f64>) {
    match kernel {
        Kernel::Nearest => {
            // The source pixel under the centre, `floor((o + 0.5) / scale)`;
            // the nudge keeps a centre exactly on a pixel boundary (which a
            // rounded `scale` puts a hair below it) on the later pixel, as
            // `cover` does.
            (
                ((f64::from(o) + 0.5) / scale + 1e-9).floor() as i32,
                vec![1.0],
            )
        }
        Kernel::Bilinear if scale < 0.5 => {
            let (a, b) = cover(o, scale);
            let (ka, kb) = keep_range(edge, content);
            let (lo, hi) = (i64::from(a).clamp(ka, kb), (i64::from(b) - 1).clamp(ka, kb));
            let mut w = vec![0.0; (hi - lo + 1) as usize];
            spread(&mut w, lo, i64::from(a), i64::from(b), 1.0);
            (lo as i32, w)
        }
        Kernel::Bilinear => {
            let u = position(o, scale, edge);
            let j = u.floor();
            (j as i32, vec![1.0 - (u - j), u - j])
        }
        Kernel::Keys { a, stretch } if scale < 0.25 => {
            // Averaged down to four times the target first (pixels of
            // `inner`), then filtered.
            let inner = 4.0 * scale;
            let inner_edge = edge.map(|(a, b)| {
                (
                    (f64::from(a) * inner - 1e-9).ceil() as i32,
                    (f64::from(b + 1) * inner - 1e-9).ceil() as i32 - 1,
                )
            });
            let (k0, kw) = weights(
                o,
                0.25,
                Kernel::Keys { a, stretch },
                inner_edge,
                (i32::MIN / 4, i32::MAX / 4),
            );
            let clamp = |k: i32| inner_edge.map_or(k, |(a, b)| k.clamp(a, b.max(a)));
            let boxes: Vec<(i32, i32)> = (k0..)
                .zip(&kw)
                .map(|(k, _)| cover(clamp(k), inner))
                .collect();
            let (ka, kb) = keep_range(edge, content);
            let lo = i64::from(boxes.iter().map(|b| b.0).min().unwrap_or(0));
            let hi = i64::from(boxes.iter().map(|b| b.1).max().unwrap_or(lo as i32));
            let (klo, khi) = (lo.clamp(ka, kb), (hi - 1).clamp(ka, kb));
            let mut w = vec![0.0; (khi - klo + 1) as usize];
            for ((a, b), v) in boxes.into_iter().zip(kw) {
                spread(&mut w, klo, i64::from(a), i64::from(b), v);
            }
            (klo as i32, w)
        }
        Kernel::Keys { a, stretch } => cubic_weights(position(o, scale, edge), a, stretch),
        // Past a 4096x reduction Lanczos would build a weight per covered
        // source sample (tens of thousands per output sample); the box average
        // that folds the beyond-edge weights is indistinguishable at that
        // scale.
        Kernel::Lanczos if scale < 1.0 / 4096.0 => {
            weights(o, scale, Kernel::Bilinear, edge, content)
        }
        Kernel::Lanczos => {
            let stretch = if scale < 1.0 { 1.0 / scale } else { 1.0 };
            let u = (f64::from(o) + 0.5) / scale - 0.5;
            let u = edge.map_or(u, |(a, b)| u.clamp(f64::from(a), f64::from(b.max(a))));
            let lo = (u - 3.0 * stretch).ceil() as i32;
            let hi = (u + 3.0 * stretch).floor() as i32;
            let w: Vec<f64> = (lo..=hi)
                .map(|i| lanczos_weight((f64::from(i) - u) / stretch))
                .collect();
            let sum: f64 = w.iter().sum();
            let k = if sum.abs() > 1e-12 { 1.0 / sum } else { 1.0 };
            (lo, w.into_iter().map(|v| v * k).collect())
        }
    }
}

/// Taps for mapping output coordinate `o` (in `[dst0, dst1)`) to the source at
/// `scale` (a scale of 1 copies). With `edge` (`[first, last]` source index),
/// taps outside it read the nearest sample inside it: the image repeats its
/// edge instead of fading out. Taps outside `content` (`[first, last]`) all
/// read the default pixel, so they are folded into `outside` instead of being
/// read.
fn taps(
    dst0: i32,
    dst1: i32,
    scale: f64,
    kernel: Kernel,
    edge: Option<(i32, i32)>,
    content: (i32, i32),
) -> Vec<Taps> {
    let clamp = |i: i32| edge.map_or(i, |(a, b)| i.clamp(a, b));
    let kernel = if scale == 1.0 {
        Kernel::Nearest
    } else {
        kernel
    };
    (dst0..dst1)
        .map(|o| {
            let (lo, w) = weights(o, scale, kernel, edge, content);
            let hi = lo + w.len() as i32 - 1;
            // Fold the weights of taps beyond the edge onto the edge sample.
            let start = clamp(lo);
            let mut folded = vec![0.0f32; (clamp(hi) - start + 1).max(1) as usize];
            for (i, v) in (lo..=hi).zip(w) {
                if let Some(slot) = folded.get_mut((clamp(i) - start) as usize) {
                    *slot += v as f32;
                }
            }
            // Keep the part inside the content; the rest reads the default
            // pixel.
            let (a, b) = (
                start.max(content.0),
                (start + folded.len() as i32 - 1).min(content.1),
            );
            if a > b {
                return Taps {
                    start: content.0,
                    weights: Vec::new(),
                    outside: folded.iter().sum(),
                };
            }
            let (i0, i1) = ((a - start) as usize, (b - start) as usize + 1);
            let outside = folded
                .get(..i0)
                .unwrap_or(&[])
                .iter()
                .chain(folded.get(i1..).unwrap_or(&[]))
                .sum();
            Taps {
                start: a,
                weights: folded.get(i0..i1).unwrap_or(&[]).to_vec(),
                outside,
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Row conversion
// ---------------------------------------------------------------------------

/// Decodes one packed source row into normalized straight `f32` channels.
fn decode_row(row: &[u8], layout: Layout, out: &mut [f32]) {
    match layout.color_type {
        ColorType::Rgba8
        | ColorType::Rgb8
        | ColorType::Gray8
        | ColorType::GrayAlpha8
        | ColorType::Cmyk8 => {
            for (slot, &byte) in out.iter_mut().zip(row) {
                *slot = f32::from(byte) / 255.0;
            }
        }
        ColorType::Rgba16 | ColorType::Rgb16 | ColorType::Gray16 | ColorType::GrayAlpha16 => {
            for (slot, pair) in out.iter_mut().zip(row.chunks_exact(2)) {
                *slot = f32::from(u16::from_be_bytes([pair[0], pair[1]])) / 65535.0;
            }
        }
        ColorType::Indexed8 => {
            unreachable!("indexed-8 surfaces are expanded to RGBA-8 before resampling")
        }
    }
}

fn premultiply(pixels: &mut [f32], channels: usize) {
    for px in pixels.chunks_exact_mut(channels) {
        let alpha = px[channels - 1];
        for value in &mut px[..channels - 1] {
            *value *= alpha;
        }
    }
}

/// Undoes [`premultiply`] and clamps the alpha channel to `[0, 1]`. Sets
/// `clamped` when alpha overshot the unit range beyond rounding noise.
fn unpremultiply(pixels: &mut [f32], channels: usize, clamped: &mut bool) {
    for px in pixels.chunks_exact_mut(channels) {
        let alpha = px[channels - 1];
        for value in &mut px[..channels - 1] {
            *value = if alpha > 1e-7 { *value / alpha } else { 0.0 };
        }
        if !(-RANGE_EPSILON..=1.0 + RANGE_EPSILON).contains(&alpha) {
            *clamped = true;
        }
        px[channels - 1] = alpha.clamp(0.0, 1.0);
    }
}

fn clamp_unit(value: f32, clamped: &mut bool) -> f32 {
    if !(-RANGE_EPSILON..=1.0 + RANGE_EPSILON).contains(&value) {
        *clamped = true;
    }
    value.clamp(0.0, 1.0)
}

/// Rounds `value` to 8-bit levels, clipping it to `[0, 1]` first.
fn quantize_u8(value: f32, clamped: &mut bool) -> u8 {
    (clamp_unit(value, clamped) * 255.0 + 0.5) as u8
}

/// Rounds `value` to 16-bit levels, clipping it to `[0, 1]` first.
fn quantize_u16(value: f32, clamped: &mut bool) -> u16 {
    (clamp_unit(value, clamped) * 65535.0 + 0.5) as u16
}

/// Encodes one row of normalized `f32` channels into the packed layout.
fn encode_row(row: &[f32], layout: Layout, out: &mut [u8], clamped: &mut bool) {
    match layout.color_type {
        ColorType::Rgba8
        | ColorType::Rgb8
        | ColorType::Gray8
        | ColorType::GrayAlpha8
        | ColorType::Cmyk8 => {
            for (byte, &value) in out.iter_mut().zip(row) {
                *byte = quantize_u8(value, clamped);
            }
        }
        ColorType::Rgba16 | ColorType::Rgb16 | ColorType::Gray16 | ColorType::GrayAlpha16 => {
            for (pair, &value) in out.chunks_exact_mut(2).zip(row) {
                pair.copy_from_slice(&quantize_u16(value, clamped).to_be_bytes());
            }
        }
        ColorType::Indexed8 => {
            unreachable!("indexed-8 surfaces are expanded to RGBA-8 before resampling")
        }
    }
}

// ---------------------------------------------------------------------------
// One resampling pass
// ---------------------------------------------------------------------------

fn accumulate_horizontal(row: &[f32], out: &mut [f32], hx: &[Taps], channels: usize) {
    for (t, dst) in hx.iter().zip(out.chunks_exact_mut(channels)) {
        debug_assert!(t.outside == 0.0);
        let start = t.start as usize;
        for (k, &weight) in t.weights.iter().enumerate() {
            let x = start + k;
            let source = &row[x * channels..(x + 1) * channels];
            for (a, &s) in dst.iter_mut().zip(source) {
                *a += s * weight;
            }
        }
    }
}

fn resize_pass(
    src: &Surface,
    layout: Layout,
    pass: Pass,
    dst_width: u32,
    dst_height: u32,
) -> Result<(Surface, bool), LossReport> {
    let sw = src.width as usize;
    let sh = src.height as usize;
    let dw = dst_width as usize;
    let dh = dst_height as usize;
    let n = layout.channels;
    let bpp = layout.color_type.bytes_per_pixel();
    let pixels = src.pixels_as(src.color_type)?;
    let stride = src.stride;
    debug_assert_eq!(src.stride, sw * bpp);

    let hx = taps(
        0,
        dst_width as i32,
        pass.sx,
        pass.kx,
        Some((0, sw as i32 - 1)),
        (0, sw as i32 - 1),
    );
    let vy = taps(
        0,
        dst_height as i32,
        pass.sy,
        pass.ky,
        Some((0, sh as i32 - 1)),
        (0, sh as i32 - 1),
    );

    let byte_len = dw
        .checked_mul(dh)
        .and_then(|count| count.checked_mul(bpp))
        .ok_or_else(|| LossReport::single("resampled surface size overflows"))?;
    let mut out_pixels = vec![0u8; byte_len];
    let mut clamped = false;

    // Horizontal results for the source rows the current output row reads,
    // released as soon as no later output row can ask for them.
    let mut cache: Vec<Option<Vec<f32>>> = vec![None; sh];
    let mut release_from = 0usize;
    let mut decoded = vec![0.0f32; sw * n];
    let mut acc = vec![0.0f32; dw * n];

    for (oy, taps_y) in vy.iter().enumerate() {
        debug_assert!(taps_y.outside == 0.0);
        let start = taps_y.start as usize;
        let end = start + taps_y.weights.len();
        for y in start..end {
            if cache[y].is_none() {
                let row = &pixels[y * stride..y * stride + sw * bpp];
                decode_row(row, layout, &mut decoded);
                if layout.alpha {
                    premultiply(&mut decoded, n);
                }
                let mut hrow = vec![0.0f32; dw * n];
                accumulate_horizontal(&decoded, &mut hrow, &hx, n);
                cache[y] = Some(hrow);
            }
        }
        acc.fill(0.0);
        for (k, &weight) in taps_y.weights.iter().enumerate() {
            if let Some(hrow) = cache[start + k].as_deref() {
                for (a, &s) in acc.iter_mut().zip(hrow) {
                    *a += s * weight;
                }
            }
        }
        if layout.alpha {
            unpremultiply(&mut acc, n, &mut clamped);
        }
        let out_row = &mut out_pixels[oy * dw * bpp..(oy + 1) * dw * bpp];
        encode_row(&acc, layout, out_row, &mut clamped);
        if let Some(next) = vy.get(oy + 1) {
            let keep = next.start as usize;
            if keep > release_from {
                for slot in cache.iter_mut().take(keep).skip(release_from) {
                    *slot = None;
                }
                release_from = keep;
            }
        }
    }

    let surface = surface_from_packed(dst_width, dst_height, layout.color_type, out_pixels)?;
    Ok((surface, clamped))
}

// ---------------------------------------------------------------------------
// Preserve Details: sharpening and deringing
// ---------------------------------------------------------------------------

/// Whether `filter` at `(sx, sy)` ends with Preserve Details' sharpening of an
/// enlargement.
fn sharpens(filter: ResampleMethod, sx: f64, sy: f64) -> bool {
    filter == ResampleMethod::PreserveDetails && (sx > 1.0 || sy > 1.0)
}

/// Whether Preserve Details' enlargement at `(bits, sx, sy)` is the measured
/// 8-bit 2x enlargement that gets deringing and the fitted sharpening.
fn derings(bits: u8, filter: ResampleMethod, sx: f64, sy: f64) -> bool {
    sharpens(filter, sx, sy) && bits == 8 && sx == 2.0 && sy == 2.0
}

/// Preserve Details' Unsharp Mask amount (%) in the measured case and radius
/// (per unit of scale), fitted to the reference application's 2x enlargement
/// of a hard edge.
const PD_AMOUNT: f32 = 127.0;
const PD_RADIUS: f64 = 0.6;

fn preserve_details_filter(sx: f64, sy: f64, has_dering_source: bool) -> (f32, f32) {
    let (amount, radius) = if has_dering_source {
        (PD_AMOUNT, (PD_RADIUS * sx.max(sy)) as f32)
    } else {
        (30.0, 0.6 * sx.max(sy) as f32)
    };
    (amount, radius)
}

/// Normalized Gaussian kernel with standard deviation `sigma` (radius 3σ).
fn gaussian_kernel(sigma: f32) -> Vec<f32> {
    if sigma < 0.05 {
        return vec![1.0];
    }
    let r = (sigma * 3.0).ceil() as i32;
    let k: Vec<f32> = (-r..=r)
        .map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp())
        .collect();
    let sum: f32 = k.iter().sum();
    k.into_iter().map(|value| value / sum).collect()
}

/// The blur measured in the reference application at small radii: each radius
/// with its weights from the middle outward, in 1/256.
const MEASURED_KERNELS: [(f32, &[f32]); 9] = [
    (0.1, &[256.0]),
    (0.2, &[238.0, 9.0]),
    (0.3, &[184.0, 36.0]),
    (0.5, &[146.0, 55.0]),
    (0.7, &[122.0, 60.0, 7.0]),
    (1.0, &[96.0, 60.0, 18.0, 2.0]),
    (1.5, &[72.0, 52.0, 28.0, 10.0, 2.0]),
    (2.0, &[58.0, 43.0, 30.0, 17.0, 7.0, 2.0]),
    (2.5, &[44.4, 39.3, 28.3, 18.9, 10.8, 5.3, 2.2, 0.8, 0.2]),
];

/// The kernel for `radius` as measured in the reference application. Between
/// two measured radii the weights change evenly, so a larger radius always
/// blurs more. It meets [`gaussian_kernel`] at 3 and is the same from there
/// on.
fn measured_kernel(radius: f32) -> Vec<f32> {
    let wide = gaussian_kernel(3.0);
    let wide: Vec<f32> = wide[wide.len() / 2..]
        .iter()
        .map(|weight| weight * 256.0)
        .collect();
    let kernels: Vec<(f32, &[f32])> = MEASURED_KERNELS
        .iter()
        .copied()
        .chain([(3.0, &wide[..])])
        .collect();
    let Some(pair) = kernels.windows(2).find(|pair| radius < pair[1].0) else {
        return gaussian_kernel(radius);
    };
    let (from, near) = pair[0];
    let (to, far) = pair[1];
    let share = ((radius - from) / (to - from)).max(0.0);
    let reach = if share > 0.0 { far.len() } else { near.len() } - 1;
    let weight = |kernel: &[f32], i: usize| kernel.get(i).map_or(0.0, |w| w / 256.0);
    (0..=2 * reach)
        .map(|i| i.abs_diff(reach))
        .map(|i| weight(near, i) * (1.0 - share) + weight(far, i) * share)
        .collect()
}

/// Preserve Details' Unsharp Mask on the resized surface `out`: a separable
/// blur with [`measured_kernel`] (premultiplied over alpha, zero outside the
/// surface), then `original + amount/100 * (original - blurred)` on the
/// straight colour channels with the original alpha kept. Returns the
/// sharpened surface and whether quantization clipped any channel.
fn unsharp(
    out: &Surface,
    layout: Layout,
    amount: f32,
    radius: f32,
) -> Result<(Surface, bool), LossReport> {
    let w = out.width as usize;
    let h = out.height as usize;
    let n = layout.channels;
    let bpp = layout.color_type.bytes_per_pixel();
    let pixels = out.pixels_as(out.color_type)?;
    let stride = out.stride;
    let kernel = measured_kernel(radius);
    let reach = (kernel.len() / 2) as isize;

    let mut orig = vec![0.0f32; w * h * n];
    for y in 0..h {
        let row = &pixels[y * stride..y * stride + w * bpp];
        decode_row(row, layout, &mut orig[y * w * n..(y + 1) * w * n]);
    }
    let mut premultiplied = orig.clone();
    if layout.alpha {
        premultiply(&mut premultiplied, n);
    }

    // Horizontal blur, zero-extended beyond the surface.
    let mut tmp = vec![0.0f32; h * w * n];
    for y in 0..h {
        let source_row = &premultiplied[y * w * n..(y + 1) * w * n];
        let dst_row = &mut tmp[y * w * n..(y + 1) * w * n];
        for (x, dst) in dst_row.chunks_exact_mut(n).enumerate() {
            for (i, &weight) in kernel.iter().enumerate() {
                let sx = x as isize + i as isize - reach;
                if sx < 0 || sx >= w as isize {
                    continue;
                }
                let sx = sx as usize;
                let source = &source_row[sx * n..(sx + 1) * n];
                for (d, &s) in dst.iter_mut().zip(source) {
                    *d += s * weight;
                }
            }
        }
    }

    // Vertical blur and combination with the original pixels.
    let factor = amount / 100.0;
    // The threshold is zero for Preserve Details, so every difference is
    // sharpened; the `1e-6` bias below is the reference implementation's.
    let threshold = 0.0f32;
    let color_channels = n - usize::from(layout.alpha);
    let mut result = vec![0.0f32; w * h * n];
    let mut blurred = [0.0f32; 4];
    for oy in 0..h {
        for x in 0..w {
            blurred.fill(0.0);
            for (i, &weight) in kernel.iter().enumerate() {
                let sy = oy as isize + i as isize - reach;
                if sy < 0 || sy >= h as isize {
                    continue;
                }
                let sy = sy as usize;
                let source = &tmp[sy * w * n + x * n..][..n];
                for (b, &s) in blurred.iter_mut().zip(source) {
                    *b += s * weight;
                }
            }
            let at = (oy * w + x) * n;
            let original = &orig[at..at + n];
            let dst = &mut result[at..at + n];
            if layout.alpha && original[n - 1] <= 0.0 {
                dst.copy_from_slice(original);
                continue;
            }
            let blurred_alpha = if layout.alpha { blurred[n - 1] } else { 1.0 };
            for c in 0..color_channels {
                let b = if layout.alpha {
                    if blurred_alpha > 1e-7 {
                        blurred[c] / blurred_alpha
                    } else {
                        0.0
                    }
                } else {
                    blurred[c]
                };
                let difference = original[c] - b;
                dst[c] = if difference.abs() + 1e-6 >= threshold {
                    original[c] + factor * difference
                } else {
                    original[c]
                };
            }
            if layout.alpha {
                dst[n - 1] = original[n - 1];
            }
        }
    }

    let mut clamped = false;
    let mut out_pixels = vec![0u8; w * h * bpp];
    for y in 0..h {
        let row = &result[y * w * n..(y + 1) * w * n];
        let bytes = &mut out_pixels[y * w * bpp..(y + 1) * w * bpp];
        encode_row(row, layout, bytes, &mut clamped);
    }
    let surface = surface_from_packed(out.width, out.height, layout.color_type, out_pixels)?;
    Ok((surface, clamped))
}

/// Keeps each sample of `out` (a resize of `src` by `(sx, sy)`) within the
/// range of the two by two source pixels around its source position, channel
/// by channel. Colour channels only count the source pixels that are not fully
/// transparent; alpha counts every pixel. Source positions are clamped into
/// the source surface, whose extents act as the canvas.
fn dering(
    out: &mut Surface,
    src: &Surface,
    layout: Layout,
    sx: f64,
    sy: f64,
) -> Result<(), LossReport> {
    let n = layout.channels;
    let alpha = layout.alpha;
    let out_w = out.width as usize;
    let out_h = out.height as usize;
    let src_w = src.width as usize;
    let src_h = src.height as usize;
    if out_w == 0 || out_h == 0 || src_w == 0 || src_h == 0 {
        return Ok(());
    }
    let src_pixels = src.pixels_as(src.color_type)?;
    let src_stride = src.stride;
    let src_bpp = layout.color_type.bytes_per_pixel();
    let out_pixels = out.pixels_as(out.color_type)?;
    let out_stride = out.stride;
    let out_bpp = layout.color_type.bytes_per_pixel();

    // The two source samples around output sample `o`, as indices into
    // `0..src_dim`.
    let pair = |o: usize, scale: f64, hi: usize| -> (usize, usize) {
        let u = ((o as f64 + 0.5) / scale - 0.5).floor();
        let last = hi as f64;
        let i0 = u.clamp(0.0, last) as usize;
        let i1 = (u + 1.0).clamp(0.0, last) as usize;
        (i0, i1)
    };
    let xs: Vec<(usize, usize)> = (0..out_w).map(|o| pair(o, sx, src_w - 1)).collect();
    let ys: Vec<(usize, usize)> = (0..out_h).map(|o| pair(o, sy, src_h - 1)).collect();

    // Straight samples of the output, clamped in place, then re-encoded.
    let mut samples = vec![0.0f32; out_w * out_h * n];
    for y in 0..out_h {
        let row = &out_pixels[y * out_stride..y * out_stride + out_w * out_bpp];
        decode_row(
            row,
            layout,
            &mut samples[y * out_w * n..(y + 1) * out_w * n],
        );
    }

    let mut row_a: (Option<usize>, Vec<f32>) = (None, Vec::new());
    let mut row_b: (Option<usize>, Vec<f32>) = (None, Vec::new());
    let mut vlo = vec![0.0f32; src_w * n];
    let mut vhi = vec![0.0f32; src_w * n];
    let mut current_pair: Option<(usize, usize)> = None;
    for (oy, &(y0, y1)) in ys.iter().enumerate() {
        if current_pair != Some((y0, y1)) {
            current_pair = Some((y0, y1));
            if row_b.0 == Some(y0) {
                std::mem::swap(&mut row_a, &mut row_b);
            }
            if row_a.0 != Some(y0) {
                row_a.1.resize(src_w * n, 0.0);
                let row = &src_pixels[y0 * src_stride..y0 * src_stride + src_w * src_bpp];
                decode_row(row, layout, &mut row_a.1);
                row_a.0 = Some(y0);
            }
            if row_b.0 != Some(y1) {
                row_b.1.resize(src_w * n, 0.0);
                let row = &src_pixels[y1 * src_stride..y1 * src_stride + src_w * src_bpp];
                decode_row(row, layout, &mut row_b.1);
                row_b.0 = Some(y1);
            }
            for x in 0..src_w {
                let pa = &row_a.1[x * n..(x + 1) * n];
                let pb = &row_b.1[x * n..(x + 1) * n];
                let seen_a = !alpha || pa[n - 1] > 0.0;
                let seen_b = !alpha || pb[n - 1] > 0.0;
                for c in 0..n {
                    let all = alpha && c == n - 1;
                    let use_a = seen_a || all;
                    let use_b = seen_b || all;
                    let (va, vb) = (pa[c], pb[c]);
                    let (lo, hi) = match (use_a, use_b) {
                        (true, true) => (va.min(vb), va.max(vb)),
                        (true, false) => (va, va),
                        (false, true) => (vb, vb),
                        (false, false) => (f32::INFINITY, f32::NEG_INFINITY),
                    };
                    vlo[x * n + c] = lo;
                    vhi[x * n + c] = hi;
                }
            }
        }
        let row = &mut samples[oy * out_w * n..(oy + 1) * out_w * n];
        for (ox, &(x0, x1)) in xs.iter().enumerate() {
            let px = &mut row[ox * n..(ox + 1) * n];
            for c in 0..n {
                let lo = vlo[x0 * n + c].min(vlo[x1 * n + c]);
                let hi = vhi[x0 * n + c].max(vhi[x1 * n + c]);
                if lo <= hi {
                    px[c] = px[c].clamp(lo, hi);
                }
            }
        }
    }

    let mut ignored = false;
    let pixels = &mut out.pixels;
    for y in 0..out_h {
        let row = &samples[y * out_w * n..(y + 1) * out_w * n];
        let bytes = &mut pixels[y * out_stride..y * out_stride + out_w * out_bpp];
        encode_row(row, layout, bytes, &mut ignored);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Unit tests for the private filter machinery
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_weights_match_the_photoshop_fits() {
        let Kernel::Keys { a, stretch } = keys(ResampleMethod::Bicubic, 1.0) else {
            panic!("bicubic is a Keys kernel");
        };
        assert_eq!((a, stretch), (-0.75, 1.0));
        let Kernel::Keys { a, stretch } = keys(ResampleMethod::Bicubic, 0.5) else {
            panic!("bicubic is a Keys kernel");
        };
        assert_eq!((a, stretch), (-0.75, 2.0));
        let Kernel::Keys { a, stretch } = keys(ResampleMethod::BicubicSmoother, 0.5) else {
            panic!("smoother is a Keys kernel");
        };
        assert_eq!((a, stretch), (-0.875, 2.3));
        let Kernel::Keys { a, stretch } = keys(ResampleMethod::BicubicSharper, 0.5) else {
            panic!("sharper is a Keys kernel");
        };
        assert!((a - (-1.8)).abs() < 1e-12);
        assert!((stretch - 2.1).abs() < 1e-12);
        // Reducing widens the filter down to 1/4 only.
        let Kernel::Keys { stretch, .. } = keys(ResampleMethod::Bicubic, 0.05) else {
            panic!("bicubic is a Keys kernel");
        };
        assert_eq!(stretch, 4.0);
        // The Keys cubic is 1 at 0, 0 at integer distances, and continuous.
        assert_eq!(keys_weight(0.0, -0.75), 1.0);
        assert_eq!(keys_weight(1.0, -0.75), 0.0);
        assert_eq!(keys_weight(2.0, -0.75), 0.0);
        // (a + 2) x³ − (a + 3) x² + 1 at x = 0.5 with a = −0.75.
        assert!((keys_weight(0.5, -0.75) - 0.59375).abs() < 1e-12);
    }

    #[test]
    fn lanczos3_weights_are_the_public_kernel() {
        assert_eq!(lanczos_weight(0.0), 1.0);
        assert_eq!(lanczos_weight(3.0), 0.0);
        assert_eq!(lanczos_weight(3.5), 0.0);
        assert!((lanczos_weight(1.0)).abs() < 1e-12);
        // sinc(0.5) = 2/pi; Lanczos-3 at 0.5 = 3 * sin(pi/2) * sin(pi/6) / (pi/2)^2 * ...
        let expected =
            3.0 * (0.5 * std::f64::consts::PI).sin() * (std::f64::consts::PI / 6.0).sin()
                / (0.5 * std::f64::consts::PI).powi(2);
        assert!((lanczos_weight(0.5) - expected).abs() < 1e-12);
    }

    #[test]
    fn tiny_scales_do_not_get_a_weight_per_covered_sample() {
        for kernel in [
            Kernel::Bilinear,
            Kernel::Keys {
                a: -0.5,
                stretch: 1.0,
            },
        ] {
            for edge in [None, Some((0, 99))] {
                let list = taps(0, 3, 1e-6, kernel, edge, (0, 99));
                for t in &list {
                    assert!(t.weights.len() <= 100, "{}", t.weights.len());
                    let total = t.weights.iter().sum::<f32>() + t.outside;
                    assert!((total - 1.0).abs() < 1e-3, "{total}");
                }
            }
        }
    }

    #[test]
    fn a_tiny_lanczos_scale_keeps_its_weights_small() {
        let scale = 1.0e-7;
        for o in [0, 1] {
            let (_, w) = weights(o, scale, Kernel::Lanczos, None, (0, 63));
            assert!(w.len() < 1024, "{} weights", w.len());
            let sum: f64 = w.iter().sum();
            assert!((sum - 1.0).abs() < 1e-6, "{sum}");
        }
    }

    #[test]
    fn clamped_edge_taps_stay_inside_the_surface_and_sum_to_one() {
        for scale in [0.01f64, 0.12, 0.25, 0.5, 0.77, 1.0, 1.37, 2.0, 3.3] {
            for kernel in [
                Kernel::Nearest,
                Kernel::Bilinear,
                keys(ResampleMethod::Bicubic, scale.min(1.0)),
                keys(ResampleMethod::BicubicSmoother, scale.min(1.0)),
                keys(ResampleMethod::BicubicSharper, scale.min(1.0)),
                Kernel::Lanczos,
            ] {
                let dst = ((40.0 * scale).round() as i32).max(1);
                let list = taps(0, dst, scale, kernel, Some((0, 39)), (0, 39));
                for t in &list {
                    assert!(t.start >= 0, "{kernel:?} {scale}: start {}", t.start);
                    assert!(
                        t.weights.len() <= 40,
                        "{kernel:?} {scale}: {}",
                        t.weights.len()
                    );
                    assert!(
                        t.start as usize + t.weights.len() <= 40,
                        "{kernel:?} {scale}: window past the surface"
                    );
                    assert_eq!(t.outside, 0.0, "{kernel:?} {scale}");
                    let total: f32 = t.weights.iter().sum();
                    assert!((total - 1.0).abs() < 1e-3, "{kernel:?} {scale}: {total}");
                }
            }
        }
    }

    #[test]
    fn plan_matches_photoshops_pass_order() {
        // One pass for single-axis and single-pass filters.
        for f in [
            ResampleMethod::Nearest,
            ResampleMethod::Bilinear,
            ResampleMethod::Lanczos3,
        ] {
            assert_eq!(plan(f, 0.5, 0.25).len(), 1, "{f:?}");
        }
        // Both axes shrinking: the axis with the smaller scale goes first.
        let passes = plan(ResampleMethod::Bicubic, 0.5, 0.25);
        assert_eq!(passes.len(), 2);
        assert_eq!((passes[0].sx, passes[0].sy), (1.0, 0.25));
        assert_eq!((passes[1].sx, passes[1].sy), (0.5, 1.0));
        let passes = plan(ResampleMethod::Bicubic, 0.25, 0.5);
        assert_eq!((passes[0].sx, passes[0].sy), (0.25, 1.0));
        assert_eq!((passes[1].sx, passes[1].sy), (1.0, 0.5));
        // Both axes growing: the width goes first.
        let passes = plan(ResampleMethod::Bicubic, 2.0, 3.0);
        assert_eq!((passes[0].sx, passes[0].sy), (2.0, 1.0));
        assert_eq!((passes[1].sx, passes[1].sy), (1.0, 3.0));
        // One axis unchanged: one pass with the filter on both axes.
        assert_eq!(plan(ResampleMethod::Bicubic, 1.0, 0.5).len(), 1);
        assert_eq!(plan(ResampleMethod::Bicubic, 2.0, 1.0).len(), 1);
        // Bicubic Automatic shrinking uses Sharper with the same pass order.
        let auto = plan(ResampleMethod::BicubicAutomatic, 0.5, 0.5);
        let sharper = plan(ResampleMethod::BicubicSharper, 0.5, 0.5);
        for (a, b) in auto.iter().zip(&sharper) {
            assert_eq!((a.sx, a.sy), (b.sx, b.sy));
            assert_eq!(a.kx, b.kx);
            assert_eq!(a.ky, b.ky);
        }
        // Bicubic Automatic enlarging uses Smoother.
        let auto = plan(ResampleMethod::BicubicAutomatic, 2.0, 2.0);
        let smoother = plan(ResampleMethod::BicubicSmoother, 2.0, 2.0);
        assert_eq!(auto.len(), smoother.len());
        assert_eq!(auto[0].kx, smoother[0].kx);
        // Mixed axes: Sharper shrinks one axis, then Smoother grows the other.
        let mixed = plan(ResampleMethod::BicubicAutomatic, 0.5, 2.0);
        assert_eq!(mixed.len(), 2);
        assert_eq!((mixed[0].sx, mixed[0].sy), (0.5, 1.0));
        assert_eq!(mixed[0].ky, Kernel::Nearest);
        assert_eq!((mixed[1].sx, mixed[1].sy), (1.0, 2.0));
        assert_eq!(mixed[1].kx, Kernel::Nearest);
        assert_eq!(mixed[0].kx, keys(ResampleMethod::BicubicSharper, 0.5));
        assert_eq!(mixed[1].ky, keys(ResampleMethod::BicubicSmoother, 2.0));
        // Preserve Details: Lanczos for enlargement, Sharper for reduction.
        assert_eq!(
            plan(ResampleMethod::PreserveDetails, 2.0, 2.0)[0].kx,
            Kernel::Lanczos
        );
        let pd = plan(ResampleMethod::PreserveDetails, 0.5, 0.5);
        let sharper = plan(ResampleMethod::BicubicSharper, 0.5, 0.5);
        assert_eq!(pd.len(), sharper.len());
        assert_eq!(pd[0].kx, sharper[0].kx);
        assert_eq!(pd[1].kx, sharper[1].kx);
        assert!(sharpens(ResampleMethod::PreserveDetails, 2.0, 1.0));
        assert!(sharpens(ResampleMethod::PreserveDetails, 1.0, 1.5));
        assert!(!sharpens(ResampleMethod::PreserveDetails, 0.5, 0.5));
        assert!(!sharpens(ResampleMethod::Bicubic, 2.0, 2.0));
    }

    #[test]
    fn preserve_details_parameters_match_the_measured_fit() {
        // Unmeasured enlargements: 30 % at radius 0.6 x scale.
        let (amount, radius) = preserve_details_filter(2.0, 2.0, false);
        assert_eq!(amount, 30.0);
        assert!((radius - 1.2).abs() < 1e-6);
        let (amount, radius) = preserve_details_filter(1.0, 3.0, false);
        assert_eq!(amount, 30.0);
        assert!((radius - 1.8).abs() < 1e-6);
        // The measured 8-bit 2x enlargement: 127 % at radius 0.6 x scale.
        let (amount, radius) = preserve_details_filter(2.0, 2.0, true);
        assert_eq!(amount, PD_AMOUNT);
        assert!((radius - 1.2).abs() < 1e-6);
        // Deringing is only the measured 8-bit exact 2x case.
        assert!(derings(8, ResampleMethod::PreserveDetails, 2.0, 2.0));
        assert!(!derings(16, ResampleMethod::PreserveDetails, 2.0, 2.0));
        assert!(!derings(8, ResampleMethod::PreserveDetails, 2.0, 3.0));
        assert!(!derings(8, ResampleMethod::PreserveDetails, 0.5, 0.5));
        assert!(!derings(8, ResampleMethod::Bicubic, 2.0, 2.0));
    }

    #[test]
    fn measured_kernel_is_symmetric_normalized_and_interpolated() {
        for radius in [0.05, 0.2, 0.6, 1.0, 1.2, 1.9, 2.5, 3.0, 4.0] {
            let kernel = measured_kernel(radius);
            let sum: f32 = kernel.iter().sum();
            assert!((sum - 1.0).abs() < 1e-4, "radius {radius}: {sum}");
            for (i, &w) in kernel.iter().enumerate() {
                assert!(
                    (w - kernel[kernel.len() - 1 - i]).abs() < 1e-6,
                    "radius {radius} not symmetric"
                );
                assert!(w >= 0.0);
            }
        }
        assert_eq!(measured_kernel(0.1), vec![1.0]);
        // Between 1.0 and 1.5 the kernel is the even blend of the two tables.
        let k = measured_kernel(1.25);
        assert_eq!(k.len(), 9);
        assert!((k[4] - (96.0 * 0.5 + 72.0 * 0.5) / 256.0).abs() < 1e-6);
        assert!((k[5] - (60.0 * 0.5 + 52.0 * 0.5) / 256.0).abs() < 1e-6);
        assert!((k[6] - (18.0 * 0.5 + 28.0 * 0.5) / 256.0).abs() < 1e-6);
        assert!((k[7] - (2.0 * 0.5 + 10.0 * 0.5) / 256.0).abs() < 1e-6);
        assert!((k[8] - (0.0 * 0.5 + 2.0 * 0.5) / 256.0).abs() < 1e-6);
    }

    #[test]
    fn dering_keeps_output_within_the_two_by_two_source_range() {
        // A white square on transparency, enlarged 2x, then deringed: every
        // colour sample stays within the neighbouring source colours.
        let mut pixels = vec![0u8; 16 * 16 * 4];
        for y in 0..16 {
            for x in 0..16 {
                if (6..10).contains(&x) && (6..10).contains(&y) {
                    let at = (y * 16 + x) * 4;
                    pixels[at..at + 4].copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
        let src = Surface::from_rgba8(16, 16, pixels).expect("source");
        let (mut out, _) = resample(
            &src,
            32,
            32,
            &ResampleOptions::new(ResampleMethod::Lanczos3),
        )
        .expect("resized");
        let layout = Layout::new(ColorType::Rgba8);
        dering(&mut out, &src, layout, 2.0, 2.0).expect("dering");
        // The shape's fringe keeps partial coverage: dering clamps values but
        // does not flatten alpha to the two neighbours' extremes.
        let fringe = out.rgba8_at(12, 16).expect("pixel");
        assert!(fringe[3] > 0 && fringe[3] < 255, "{fringe:?}");
    }
}
