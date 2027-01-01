//! Straight-alpha blend modes, source-over compositing, and partial-Fill
//! transfers.
//!
//! [`BlendMode`] carries the sixteen blend modes of ISO 32000-2 (PDF 2.0) and
//! W3C Compositing and Blending Level 1: twelve separable modes whose
//! per-channel function `B(Cb, Cs)` is applied to red, green and blue
//! ([`blend_channel`], [`blend_rgb`]), and four non-separable modes (Hue,
//! Saturation, Color, Luminosity) that operate on the RGB triple through the
//! specification's `Lum`, `SetLum`, `SetSat` and `ClipColor` helpers.
//!
//! [`composite`] applies the W3C/PDF source-over compositing formula with
//! blend mode, source alpha and opacity to straight-alpha RGBA pixels.
//! [`composite_surface`] and [`composite_f32_pixels`] lift it to `Surface`
//! buffers (8- and 16-bit RGBA) and float RGBA pixel slices.
//!
//! [`FillMode`], [`FillOptions`] and [`partial_pixel`] implement partial Fill
//! transfers on premultiplied pixels for the eight blend families whose
//! transfer changes below full Fill.
//!
//! # Photoshop variants
//!
//! Photoshop adds modes outside the ISO/W3C sixteen-mode vocabulary (Dissolve,
//! Linear Burn, Linear Dodge, Darker Color, Lighter Color, Vivid Light, Linear
//! Light, Pin Light, Hard Mix, Subtract, Divide) and measures a few of the
//! shared modes differently (Vivid Light source extremes, Hard Mix's threshold,
//! whole-level 8-bit Darker/Lighter Color). Those variants are not part of
//! [`BlendMode`]; the eight Fill-sensitive families are covered by
//! [`FillMode`] and [`partial_pixel`].
//!
//! # Provenance
//!
//! [`FillMode`], [`FillOptions`] and [`partial_pixel`], and the partial-Fill
//! tests in `tests/blend.rs`, are ported from `craft-fill-blend`
//! (`crates/fill-blend/src/lib.rs` and `tests/it/main.rs` in craft-libs),
//! Copyright (c) 2026 ArtCraft Team and the craft-libs contributors, licensed
//! under the MIT License or the Apache License, Version 2.0, at your option;
//! craft-fill-blend is based on Storytold EffectCraft's reviewed Fill transfer,
//! Copyright (c) 2026 ArtCraft Team and the EffectCraft contributors, licensed
//! under MIT OR Apache-2.0. See the repository `NOTICE` and
//! `licenses/craft-fill-blend/`.
//!
//! The blend-mode and compositing functions ([`BlendMode`], [`blend_rgb`],
//! [`blend_channel`], [`lum`], [`composite`], [`composite_surface`],
//! [`composite_f32_pixels`]) are a clean-room implementation of the public
//! formulas in ISO 32000-2 and W3C Compositing and Blending Level 1 and carry
//! no third-party code.

use crate::{ColorSpace, ColorType, LossReport, Surface};

/// Stable loss code: blended channels were rounded to integer levels (8- or
/// 16-bit) by [`composite_surface`].
pub const LOSS_PRECISION_REDUCED: &str = "precision_reduced";

/// Stable loss code: the source surface used a different RGBA layout (8- vs
/// 16-bit) than the backdrop and was converted to the backdrop's layout.
pub const LOSS_LAYOUT_CONVERTED: &str = "layout_converted";

/// Stable loss code: ICC colour management was not applied, or an ICC
/// profile could not be carried to the composited surface.
pub const LOSS_COLORSPACE_UNMANAGED: &str = "colorspace_unmanaged";

/// Stable loss code: channels outside `0..=1` were clamped inside the blend
/// function.
pub const LOSS_RANGE_CLAMPED: &str = "range_clamped";

/// Stable loss code: non-finite channel or opacity values were present.
pub const LOSS_NON_FINITE_VALUES: &str = "non_finite_values";

// ---------------------------------------------------------------------------
// Partial Fill transfer
//
// Ported from craft-fill-blend (craft-libs/crates/fill-blend/src/lib.rs),
// Copyright (c) 2026 ArtCraft Team and the craft-libs contributors,
// MIT OR Apache-2.0. See NOTICE and licenses/craft-fill-blend/.
// ---------------------------------------------------------------------------

/// Blend families whose partial Fill changes the transfer instead of only source opacity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FillMode {
    ColorBurn,
    LinearBurn,
    ColorDodge,
    /// Also called Add. Integer documents clip the transfer before source coverage applies.
    LinearDodge,
    VividLight,
    LinearLight,
    HardMix,
    Difference,
}

/// Arithmetic options for the compositor that owns the pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FillOptions {
    hdr: bool,
    retain_add: bool,
}

impl FillOptions {
    /// Clip the Add transfer before source coverage, as in integer-depth documents.
    pub const INTEGER: Self = Self {
        hdr: false,
        retain_add: false,
    };

    /// Keep integer Add clipping before coverage at full Fill, for example at the last key of an animation.
    /// All other modes still delegate full Fill to the host.
    pub const INTEGER_RETAIN_ADD: Self = Self {
        hdr: false,
        retain_add: true,
    };

    /// Preserve over-range Add values for HDR compositing.
    pub const HDR: Self = Self {
        hdr: true,
        retain_add: false,
    };
}

impl FillMode {
    fn supports_hdr(self) -> bool {
        matches!(
            self,
            Self::ColorBurn | Self::LinearBurn | Self::LinearDodge | Self::Difference
        )
    }
}

fn burn(cb: f32, cs: f32) -> f32 {
    if cb >= 1.0 {
        1.0
    } else if cs <= 0.0 {
        0.0
    } else {
        1.0 - ((1.0 - cb) / cs).min(1.0)
    }
}

fn dodge(cb: f32, cs: f32) -> f32 {
    if cb <= 0.0 {
        0.0
    } else if cs >= 1.0 {
        1.0
    } else {
        (cb / (1.0 - cs)).min(1.0)
    }
}

fn fill_channel(mode: FillMode, cb: f32, cs: f32) -> f32 {
    match mode {
        FillMode::ColorBurn => burn(cb, cs),
        FillMode::LinearBurn => (cb + cs - 1.0).max(0.0),
        FillMode::ColorDodge => dodge(cb, cs),
        FillMode::LinearDodge => cb + cs,
        FillMode::VividLight => {
            if cs <= 0.5 {
                burn(cb, 2.0 * cs)
            } else {
                dodge(cb, 2.0 * (cs - 0.5))
            }
        }
        FillMode::LinearLight => (cb + 2.0 * cs - 1.0).clamp(0.0, 1.0),
        FillMode::Difference => (cb - cs).abs(),
        // Hard Mix's partial transfer is evaluated directly in `partial_pixel`.
        FillMode::HardMix => {
            if cb + cs >= 1.0 {
                1.0
            } else {
                0.0
            }
        }
    }
}

/// Composite partial Fill on a premultiplied source and backdrop.
///
/// `src` includes source coverage and layer opacity, but not Fill. `fill` is clamped to
/// `[0, 1]`. NaN acts like zero Fill and leaves the backdrop unchanged. Negative infinity
/// clamps to zero and positive infinity to full Fill. Full Fill normally returns `None` to use the host's blend path,
/// preserving its rounding, legacy modes and endpoint behavior without unpremultiplication.
/// [`FillOptions::INTEGER_RETAIN_ADD`] instead computes the full-Fill result for Linear Dodge only.
/// Other Fill values return the premultiplied result, including zero Fill (`dst`).
///
/// `FillOptions::INTEGER` clips the Linear Dodge/Add transfer to `[0, 1]` *before* source coverage
/// applies. `FillOptions::HDR` preserves its over-range values. This does
/// not change which other families clamp their straight-color inputs or outputs.
/// Inputs follow the host's floating-point pixel conventions; no quantization is performed.
pub fn partial_pixel(
    mode: FillMode,
    dst: [f32; 4],
    src: [f32; 4],
    fill: f32,
    options: FillOptions,
) -> Option<[f32; 4]> {
    let f = if fill.is_nan() {
        0.0
    } else {
        fill.clamp(0.0, 1.0)
    };
    // A retained integer Add transfer must still clip before coverage at the final animation key.
    if f >= 1.0 && !(options.retain_add && mode == FillMode::LinearDodge) {
        return None;
    }
    let (sa, da) = (src[3], dst[3]);
    if f <= 0.0 || sa <= 0.0 {
        return Some(dst);
    }
    if da <= 0.0 {
        return Some(src.map(|v| v * f));
    }
    let blend = if mode == FillMode::HardMix {
        // Near full Fill the small denominator magnifies rounding at the Hard Mix threshold.
        let remaining = 1.0 - f64::from(f);
        std::array::from_fn(|i| {
            let backdrop = (f64::from(dst[i]) / f64::from(da)).clamp(0.0, 1.0);
            let source = (f64::from(src[i]) / f64::from(sa)).clamp(0.0, 1.0);
            let residual = backdrop + source - 1.0;
            (residual / remaining + (1.0 - source)).clamp(0.0, 1.0) as f32
        })
    } else {
        let mut cs = [src[0] / sa, src[1] / sa, src[2] / sa];
        let mut cb = [dst[0] / da, dst[1] / da, dst[2] / da];
        if !mode.supports_hdr() {
            cs = cs.map(|v| v.clamp(0.0, 1.0));
            cb = cb.map(|v| v.clamp(0.0, 1.0));
        }
        let neutral = match mode {
            FillMode::ColorBurn | FillMode::LinearBurn => 1.0,
            FillMode::VividLight | FillMode::LinearLight => 0.5,
            _ => 0.0,
        };
        let top = cs.map(|v| neutral + (v - neutral) * f);
        let b = [
            fill_channel(mode, cb[0], top[0]),
            fill_channel(mode, cb[1], top[1]),
            fill_channel(mode, cb[2], top[2]),
        ];
        if !options.hdr && mode == FillMode::LinearDodge {
            b.map(|v| v.clamp(0.0, 1.0))
        } else {
            b
        }
    };
    let mut out = [0.0; 4];
    for i in 0..3 {
        out[i] = (1.0 - sa) * dst[i] + sa * da * blend[i] + (1.0 - da) * src[i] * f;
    }
    out[3] = da + (1.0 - da) * sa * f;
    Some(out)
}

// ---------------------------------------------------------------------------
// ISO 32000-2 / W3C Compositing and Blending Level 1 blend modes
// ---------------------------------------------------------------------------

/// The sixteen blend modes shared by ISO 32000-2 (PDF 2.0), W3C Compositing
/// and Blending Level 1, SVG, CSS and the Illustrator Transparency panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BlendMode {
    /// `B(Cb, Cs) = Cs`.
    #[default]
    Normal,
    /// `B(Cb, Cs) = Cb * Cs`.
    Multiply,
    /// `B(Cb, Cs) = Cb + Cs - Cb * Cs`.
    Screen,
    /// Hard Light with the layers swapped: multiplies where the backdrop is
    /// dark, screens where it is light.
    Overlay,
    /// Picks the darker channel.
    Darken,
    /// Picks the lighter channel.
    Lighten,
    /// Brightens the backdrop to expose the source.
    ColorDodge,
    /// Darkens the backdrop to expose the source.
    ColorBurn,
    /// Multiplies where the source is dark, screens where it is light.
    HardLight,
    /// A softer version of Hard Light.
    SoftLight,
    /// `B(Cb, Cs) = |Cb - Cs|`.
    Difference,
    /// `B(Cb, Cs) = Cb + Cs - 2 * Cb * Cs`.
    Exclusion,
    /// Non-separable: the source hue with the backdrop's saturation and
    /// luminosity.
    Hue,
    /// Non-separable: the source saturation with the backdrop's hue and
    /// luminosity.
    Saturation,
    /// Non-separable: the source hue and saturation with the backdrop's
    /// luminosity.
    Color,
    /// Non-separable: the backdrop hue and saturation with the source
    /// luminosity.
    Luminosity,
}

impl BlendMode {
    /// Every blend mode of the ISO 32000-2 / W3C vocabulary, in the
    /// specification's listing order (separable modes first).
    pub const ALL: [BlendMode; 16] = [
        BlendMode::Normal,
        BlendMode::Multiply,
        BlendMode::Screen,
        BlendMode::Overlay,
        BlendMode::Darken,
        BlendMode::Lighten,
        BlendMode::ColorDodge,
        BlendMode::ColorBurn,
        BlendMode::HardLight,
        BlendMode::SoftLight,
        BlendMode::Difference,
        BlendMode::Exclusion,
        BlendMode::Hue,
        BlendMode::Saturation,
        BlendMode::Color,
        BlendMode::Luminosity,
    ];

    /// The mode's human-readable label, e.g. `"Color Dodge"`.
    pub fn label(self) -> &'static str {
        match self {
            BlendMode::Normal => "Normal",
            BlendMode::Multiply => "Multiply",
            BlendMode::Screen => "Screen",
            BlendMode::Overlay => "Overlay",
            BlendMode::Darken => "Darken",
            BlendMode::Lighten => "Lighten",
            BlendMode::ColorDodge => "Color Dodge",
            BlendMode::ColorBurn => "Color Burn",
            BlendMode::HardLight => "Hard Light",
            BlendMode::SoftLight => "Soft Light",
            BlendMode::Difference => "Difference",
            BlendMode::Exclusion => "Exclusion",
            BlendMode::Hue => "Hue",
            BlendMode::Saturation => "Saturation",
            BlendMode::Color => "Color",
            BlendMode::Luminosity => "Luminosity",
        }
    }

    /// Parse a label or identifier, case/space/underscore/hyphen-insensitively.
    ///
    /// Both the human label (`"Color Dodge"`) and the Rust variant name
    /// (`"ColorDodge"`, `"color_dodge"`) parse to the same mode.
    pub fn parse(name: &str) -> Option<Self> {
        let want = normalize_blend_name(name);
        Self::ALL
            .into_iter()
            .find(|mode| normalize_blend_name(mode.label()) == want)
    }

    /// Whether the mode applies a per-channel function `B(Cb, Cs)` (all
    /// modes except Hue, Saturation, Color and Luminosity).
    pub fn is_separable(self) -> bool {
        !matches!(
            self,
            BlendMode::Hue | BlendMode::Saturation | BlendMode::Color | BlendMode::Luminosity
        )
    }

    /// The mode a spot ink blends with where art uses this mode: the mode
    /// itself when it is separable and leaves white over white white, else
    /// `Normal` (ISO 32000-1, 11.7.4.2).
    ///
    /// Difference and Exclusion are separable but turn white over white into
    /// solid ink, so they fall back to `Normal`.
    pub fn on_spot_ink(self) -> Self {
        if self.is_separable() && !matches!(self, BlendMode::Difference | BlendMode::Exclusion) {
            self
        } else {
            BlendMode::Normal
        }
    }
}

fn normalize_blend_name(name: &str) -> String {
    name.to_ascii_lowercase().replace([' ', '_', '-'], "")
}

/// The W3C/ISO luminosity `Lum(C) = 0.3 * R + 0.59 * G + 0.11 * B` used by the
/// non-separable blend modes.
#[inline]
pub fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

/// W3C/ISO ClipColor: moves `c` towards its grey (`lum(c)`) until every
/// channel lies in `0..=1`, keeping its luminosity.
fn clip_color(c: [f32; 3]) -> [f32; 3] {
    let l = lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    let mut out = c;
    if n < 0.0 {
        let d = l - n;
        for v in &mut out {
            *v = if l > 0.0 && d > 0.0 {
                l + (*v - l) * l / d
            } else {
                l
            };
        }
    }
    if x > 1.0 {
        let d = x - l;
        for v in &mut out {
            *v = if l < 1.0 && d > 0.0 {
                l + (*v - l) * (1.0 - l) / d
            } else {
                l
            };
        }
    }
    out
}

/// W3C/ISO SetLum: `c` with its luminosity moved to `l`, clipped back into
/// gamut towards grey.
fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    clip_color([c[0] + d, c[1] + d, c[2] + d])
}

/// W3C/ISO SetSat: `c` with saturation `s` — its largest component becomes
/// `s`, its smallest 0, the middle one keeps its proportion.
fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let mut idx = [0usize, 1, 2];
    idx.sort_by(|&a, &b| c[a].total_cmp(&c[b]));
    let (imin, imid, imax) = (idx[0], idx[1], idx[2]);
    let mut out = [0.0f32; 3];
    if c[imax] > c[imin] {
        out[imid] = (c[imid] - c[imin]) * s / (c[imax] - c[imin]);
        out[imax] = s;
    }
    out[imin] = 0.0;
    out
}

/// Separable per-channel blend function `B(cb, cs)`.
///
/// Both channels are clamped to `0..=1` first, so +/- infinity clamp to the
/// nearest endpoint and NaN propagates. The four non-separable modes have no
/// per-channel formula; for them this returns the clamped source channel `cs`
/// unchanged. Use [`blend_rgb`] for those modes.
#[inline]
pub fn blend_channel(mode: BlendMode, cb: f32, cs: f32) -> f32 {
    channel(mode, cb.clamp(0.0, 1.0), cs.clamp(0.0, 1.0))
}

/// `B(cb, cs)` for inputs already clamped to `0..=1`.
#[inline]
fn channel(mode: BlendMode, cb: f32, cs: f32) -> f32 {
    match mode {
        BlendMode::Normal
        | BlendMode::Hue
        | BlendMode::Saturation
        | BlendMode::Color
        | BlendMode::Luminosity => cs,
        BlendMode::Multiply => cb * cs,
        BlendMode::Screen => screen(cb, cs),
        BlendMode::Overlay => hard_light(cs, cb),
        BlendMode::Darken => cb.min(cs),
        BlendMode::Lighten => cb.max(cs),
        BlendMode::ColorDodge => color_dodge(cb, cs),
        BlendMode::ColorBurn => color_burn(cb, cs),
        BlendMode::HardLight => hard_light(cb, cs),
        BlendMode::SoftLight => soft_light(cb, cs),
        BlendMode::Difference => (cb - cs).abs(),
        BlendMode::Exclusion => cb + cs - 2.0 * cb * cs,
    }
}

fn screen(cb: f32, cs: f32) -> f32 {
    cb + cs - cb * cs
}

fn hard_light(cb: f32, cs: f32) -> f32 {
    if cs <= 0.5 {
        cb * 2.0 * cs
    } else {
        screen(cb, 2.0 * cs - 1.0)
    }
}

fn color_dodge(cb: f32, cs: f32) -> f32 {
    if cb <= 0.0 {
        0.0
    } else if cs >= 1.0 {
        1.0
    } else {
        (cb / (1.0 - cs)).min(1.0)
    }
}

fn color_burn(cb: f32, cs: f32) -> f32 {
    if cb >= 1.0 {
        1.0
    } else if cs <= 0.0 {
        0.0
    } else {
        1.0 - ((1.0 - cb) / cs).min(1.0)
    }
}

fn soft_light(cb: f32, cs: f32) -> f32 {
    if cs <= 0.5 {
        cb - (1.0 - 2.0 * cs) * cb * (1.0 - cb)
    } else {
        let d = if cb <= 0.25 {
            ((16.0 * cb - 12.0) * cb + 4.0) * cb
        } else {
            cb.sqrt()
        };
        cb + (2.0 * cs - 1.0) * (d - cb)
    }
}

/// Blend a whole RGB triple: `B(Cb, Cs)` including the four non-separable
/// modes (Hue, Saturation, Color, Luminosity).
///
/// Inputs are straight (not premultiplied) colour channels clamped to `0..=1`;
/// the result is in `0..=1`. Infinity clamps to the nearest endpoint; NaN
/// propagates through the separable formulas.
///
/// ```
/// use eikopixel::{blend_rgb, BlendMode};
/// let out = blend_rgb(BlendMode::Multiply, [0.5, 0.5, 0.5], [0.5, 0.5, 0.5]);
/// assert!((out[0] - 0.25).abs() < 1e-6);
/// ```
pub fn blend_rgb(mode: BlendMode, backdrop: [f32; 3], source: [f32; 3]) -> [f32; 3] {
    let cb = [
        backdrop[0].clamp(0.0, 1.0),
        backdrop[1].clamp(0.0, 1.0),
        backdrop[2].clamp(0.0, 1.0),
    ];
    let cs = [
        source[0].clamp(0.0, 1.0),
        source[1].clamp(0.0, 1.0),
        source[2].clamp(0.0, 1.0),
    ];
    match mode {
        BlendMode::Hue => set_lum(set_sat(cs, sat(cb)), lum(cb)),
        BlendMode::Saturation => set_lum(set_sat(cb, sat(cs)), lum(cb)),
        BlendMode::Color => set_lum(cs, lum(cb)),
        BlendMode::Luminosity => set_lum(cb, lum(cs)),
        _ => [
            channel(mode, cb[0], cs[0]),
            channel(mode, cb[1], cs[1]),
            channel(mode, cb[2], cs[2]),
        ],
    }
}

/// Composite a straight-alpha source over a straight-alpha backdrop with a
/// blend mode and opacity (W3C Compositing and Blending Level 1 / ISO 32000-2).
///
/// Both pixels are `[r, g, b, a]` with straight (unassociated) colour channels
/// and alpha; the result is straight as well. With `as = source[3] * opacity`
/// and `ab = backdrop[3]`:
///
/// ```text
/// ao = as + ab * (1 - as)
/// ao * Co = (1 - as) * ab * Cb
///         + (1 - ab) * as * Cs
///         + as * ab * B(Cb, Cs)
/// ```
///
/// Alpha and opacity are clamped to `0..=1`; a transparent source
/// (`as <= 0`) returns the backdrop unchanged, and a fully transparent result
/// is `[0, 0, 0, 0]`. Blend inputs are clamped to `0..=1` by [`blend_rgb`].
/// NaN propagates through the arithmetic rather than being treated as zero.
///
/// ```
/// use eikopixel::{composite, BlendMode};
/// let out = composite(BlendMode::Normal, [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0, 0.5], 1.0);
/// assert!((out[0] - 0.5).abs() < 1e-6);
/// assert!((out[3] - 1.0).abs() < 1e-6);
/// ```
pub fn composite(mode: BlendMode, backdrop: [f32; 4], source: [f32; 4], opacity: f32) -> [f32; 4] {
    let ab = backdrop[3].clamp(0.0, 1.0);
    let as_ = source[3].clamp(0.0, 1.0) * opacity.clamp(0.0, 1.0);
    if as_ <= 0.0 {
        return backdrop;
    }
    let ao = as_ + ab * (1.0 - as_);
    if ao <= 0.0 {
        return [0.0; 4];
    }
    let cb = [backdrop[0], backdrop[1], backdrop[2]];
    let cs = [source[0], source[1], source[2]];
    let b = blend_rgb(mode, cb, cs);
    let mut out = [0.0f32; 4];
    for i in 0..3 {
        out[i] = ((1.0 - as_) * ab * cb[i] + (1.0 - ab) * as_ * cs[i] + as_ * ab * b[i]) / ao;
    }
    out[3] = ao;
    out
}

enum RgbaPixels<'a> {
    Rgba8(&'a [u8]),
    Rgba16(&'a [u8]),
}

impl<'a> RgbaPixels<'a> {
    fn pixel(&self, index: usize) -> [f32; 4] {
        match self {
            Self::Rgba8(bytes) => {
                let at = index * 4;
                [
                    f32::from(bytes[at]) / 255.0,
                    f32::from(bytes[at + 1]) / 255.0,
                    f32::from(bytes[at + 2]) / 255.0,
                    f32::from(bytes[at + 3]) / 255.0,
                ]
            }
            Self::Rgba16(bytes) => {
                let at = index * 8;
                let mut out = [0.0f32; 4];
                for (channel, slot) in out.iter_mut().enumerate() {
                    let start = at + channel * 2;
                    *slot =
                        f32::from(u16::from_be_bytes([bytes[start], bytes[start + 1]])) / 65535.0;
                }
                out
            }
        }
    }

    fn pixel_count(&self) -> usize {
        match self {
            Self::Rgba8(bytes) => bytes.len() / 4,
            Self::Rgba16(bytes) => bytes.len() / 8,
        }
    }
}

fn rgba_pixels<'a>(surface: &'a Surface, role: &str) -> Result<RgbaPixels<'a>, LossReport> {
    if surface.color_space != ColorSpace::Srgb {
        return Err(LossReport::single(format!(
            "{role} surface colour space {:?} is not supported: blend modes are defined on sRGB-encoded RGB; convert the surface to sRGB first",
            surface.color_space
        )));
    }
    match surface.color_type {
        ColorType::Rgba8 => Ok(RgbaPixels::Rgba8(surface.rgba8_pixels()?)),
        ColorType::Rgba16 => Ok(RgbaPixels::Rgba16(surface.rgba16_pixels()?)),
        other => Err(LossReport::single(format!(
            "{role} surface colour type {} is not supported for compositing: blend modes require straight RGBA pixels (RGBA-8 or RGBA-16)",
            other.label()
        ))),
    }
}

fn quantize_u8(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn quantize_u16(value: f32) -> u16 {
    (value.clamp(0.0, 1.0) * 65535.0).round() as u16
}

/// Composite `source` over `backdrop` and return the blended surface together
/// with a [`LossReport`] of every precision and colour-space loss incurred.
///
/// Supported surfaces carry straight RGBA pixels — `ColorType::Rgba8` (8-bit)
/// or `ColorType::Rgba16` (16-bit big-endian), with either layout allowed on
/// each side; the result takes `backdrop`'s layout. Both surfaces must use
/// `ColorSpace::Srgb` and have the same width and height. The pixels are
/// blended in `f32` with [`composite`] and rounded to `backdrop`'s integer
/// levels.
///
/// `Ok` always carries a non-empty report for integer surfaces because the
/// result is quantized to `backdrop`'s bit depth (`precision_reduced`); it
/// also records `layout_converted` when the source uses the other RGBA
/// layout, and `colorspace_unmanaged` when ICC profiles differ or cannot be
/// carried. The result keeps `backdrop`'s ICC profile when it has one.
///
/// # Errors
///
/// Returns `Err` with a non-empty report when the surfaces cannot be blended
/// without a colour conversion: a non-sRGB colour space (`Gray`, `Cmyk`,
/// `Unspecified`), a colour type without straight RGBA channels (`Rgb8`,
/// `Rgb16`, `Gray8`, `GrayAlpha8`, `Gray16`, `GrayAlpha16`, `Indexed8`,
/// `Cmyk8`), mismatched dimensions, a malformed pixel buffer, or a non-finite
/// opacity.
pub fn composite_surface(
    backdrop: &Surface,
    source: &Surface,
    mode: BlendMode,
    opacity: f32,
) -> Result<(Surface, LossReport), LossReport> {
    let backdrop_pixels = rgba_pixels(backdrop, "backdrop")?;
    let source_pixels = rgba_pixels(source, "source")?;
    if backdrop.width != source.width || backdrop.height != source.height {
        return Err(LossReport::single(format!(
            "cannot composite surfaces of different dimensions: backdrop is {}x{}, source is {}x{}",
            backdrop.width, backdrop.height, source.width, source.height
        )));
    }
    if !opacity.is_finite() {
        return Err(LossReport::single(format!(
            "cannot composite a surface with non-finite opacity {opacity}"
        )));
    }
    let mut report = LossReport::new();
    let count = backdrop_pixels.pixel_count();
    let mut out_bytes = Vec::with_capacity(match backdrop_pixels {
        RgbaPixels::Rgba8(_) => count * 4,
        RgbaPixels::Rgba16(_) => count * 8,
    });
    for index in 0..count {
        let backdrop_pixel = backdrop_pixels.pixel(index);
        let source_pixel = source_pixels.pixel(index);
        let blended = composite(mode, backdrop_pixel, source_pixel, opacity);
        match backdrop_pixels {
            RgbaPixels::Rgba8(_) => {
                for value in blended {
                    out_bytes.push(quantize_u8(value));
                }
            }
            RgbaPixels::Rgba16(_) => {
                for value in blended {
                    out_bytes.extend_from_slice(&quantize_u16(value).to_be_bytes());
                }
            }
        }
    }
    let mut out = match backdrop_pixels {
        RgbaPixels::Rgba8(_) => Surface::from_rgba8(backdrop.width, backdrop.height, out_bytes)?,
        RgbaPixels::Rgba16(_) => Surface::from_rgba16(backdrop.width, backdrop.height, out_bytes)?,
    };
    match (&backdrop.icc_profile, &source.icc_profile) {
        (Some(backdrop_profile), Some(source_profile)) if backdrop_profile == source_profile => {
            out.icc_profile = Some(backdrop_profile.clone());
        }
        (Some(backdrop_profile), Some(_)) => {
            out.icc_profile = Some(backdrop_profile.clone());
            report.push(format!(
                "{}: backdrop and source carry different ICC profiles; blending used the stored RGB values without colour management and kept the backdrop profile",
                LOSS_COLORSPACE_UNMANAGED
            ));
        }
        (Some(backdrop_profile), None) => {
            out.icc_profile = Some(backdrop_profile.clone());
            report.push(format!(
                "{}: source carries no ICC profile while the backdrop does; blending used the stored RGB values without colour management and kept the backdrop profile",
                LOSS_COLORSPACE_UNMANAGED
            ));
        }
        (None, Some(_)) => {
            report.push(format!(
                "{}: source ICC profile was dropped because the backdrop carries none; blending used the stored RGB values without colour management",
                LOSS_COLORSPACE_UNMANAGED
            ));
        }
        (None, None) => {}
    }
    if source.color_type != backdrop.color_type {
        report.push(format!(
            "{}: source {} pixels were converted to the backdrop's {} layout",
            LOSS_LAYOUT_CONVERTED,
            source.color_type.label(),
            backdrop.color_type.label()
        ));
    }
    report.push(format!(
        "{}: blended channels rounded to {}-bit levels",
        LOSS_PRECISION_REDUCED,
        backdrop.color_type.channel_bits()
    ));
    Ok((out, report))
}

/// Composite straight-alpha float RGBA pixels element-wise: `source[i]` over
/// `backdrop[i]` with `mode` and `opacity`, using [`composite`].
///
/// Float output keeps full `f32` precision, so in-range inputs produce an
/// empty (faithful) report. The report records `range_clamped` when any
/// channel lies outside `0..=1` (the blend formulas are defined on the unit
/// interval; channels are clamped inside the blend function) and
/// `non_finite_values` when non-finite channels or opacity are present.
///
/// # Errors
///
/// Returns `Err` when the slices have different lengths.
pub fn composite_f32_pixels(
    backdrop: &[[f32; 4]],
    source: &[[f32; 4]],
    mode: BlendMode,
    opacity: f32,
) -> Result<(Vec<[f32; 4]>, LossReport), LossReport> {
    if backdrop.len() != source.len() {
        return Err(LossReport::single(format!(
            "cannot composite pixel slices of different lengths: backdrop has {}, source has {}",
            backdrop.len(),
            source.len()
        )));
    }
    let mut out = Vec::with_capacity(backdrop.len());
    let mut range_clamped = false;
    let mut non_finite = !opacity.is_finite();
    for (backdrop_pixel, source_pixel) in backdrop.iter().zip(source) {
        for value in backdrop_pixel.iter().chain(source_pixel.iter()) {
            if !value.is_finite() {
                non_finite = true;
            } else if !(0.0..=1.0).contains(value) {
                range_clamped = true;
            }
        }
        let blended = composite(mode, *backdrop_pixel, *source_pixel, opacity);
        if blended.iter().any(|value| !value.is_finite()) {
            non_finite = true;
        }
        out.push(blended);
    }
    let mut report = LossReport::new();
    if range_clamped {
        report.push(format!(
            "{}: channels outside [0, 1] were clamped inside the blend function; the ISO 32000-2 / W3C formulas are defined on 0..=1 only",
            LOSS_RANGE_CLAMPED
        ));
    }
    if non_finite {
        report.push(format!(
            "{}: non-finite channel or opacity values were present; the result contains or was derived from non-finite values",
            LOSS_NON_FINITE_VALUES
        ));
    }
    Ok((out, report))
}
