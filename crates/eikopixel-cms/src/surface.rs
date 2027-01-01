//! Colour conversion over [`eikopixel::Surface`].
//!
//! [`SurfaceCmsExt`] adds ICC colour management to the raster super-model's
//! [`Surface`]: attach a parsed [`Profile`] to a surface, resolve the profile a
//! surface carries (or the built-in assumed when it carries none), convert a
//! surface into another profile's colour space, and convert it to sRGB RGB-8.
//!
//! Conversions preserve pixel geometry and return the converted surface with a
//! [`LossReport`] recording every assumption and loss: a missing or invalid
//! profile, an unsupported profile or colour space, a colour-space conversion,
//! a bit-depth reduction, a dropped alpha channel, or an expanded palette.
//! Failures return a non-empty [`LossReport`] as the error.

use std::sync::Arc;

use eikopixel::{ColorSpace as SurfaceColorSpace, ColorType, IccProfile, LossReport, Surface};

use crate::loss;
use crate::{BlackPointCompensation, Builtin, CmsError, Intent, Profile, Transform};

/// Colour management helpers for [`eikopixel::Surface`].
///
/// `eikopixel` itself stays dependency-free; import this trait to add the
/// helpers to its [`Surface`] type:
///
/// ```
/// use eikopixel::Surface;
/// use eikopixel_cms::{BlackPointCompensation, Intent, SurfaceCmsExt};
///
/// let cmyk = Surface::from_cmyk8(1, 1, vec![0, 0, 0, 0]).unwrap();
/// let (rgb, loss) = cmyk
///     .convert_to_rgb8(Intent::RelativeColorimetric, BlackPointCompensation::On)
///     .unwrap();
/// assert_eq!(rgb.color_type, eikopixel::ColorType::Rgb8);
/// assert!(loss.to_string().contains("profile_missing"));
/// ```
pub trait SurfaceCmsExt {
    /// Attach `profile`'s ICC bytes to this surface and set its colour space
    /// from the profile (RGB → `Srgb`, gray → `Gray`, CMYK → `Cmyk`, any
    /// other space → `Unspecified`).
    fn with_profile(self, profile: &Profile) -> Surface;

    /// Attach a built-in profile and its colour space.
    fn with_builtin(self, builtin: Builtin) -> Surface;

    /// The profile describing this surface's colours.
    ///
    /// An embedded ICC profile is parsed and returned as-is. A surface
    /// without one gets the built-in default for its colour space (sRGB,
    /// Dot Gain 20 %-compatible gray, or Coated CMYK), and the returned
    /// report records a [`loss::PROFILE_MISSING`] entry naming the assumed
    /// profile. An `Unspecified` surface with no profile is refused with a
    /// [`loss::PROFILE_MISSING`] error.
    fn cms_profile(&self) -> Result<(Profile, LossReport), LossReport>;

    /// Convert this surface to `target`'s colour space with `intent` and
    /// black point compensation.
    ///
    /// The output keeps the source bit depth for gray and RGB targets (8-bit
    /// stays 8-bit, 16-bit stays big-endian 16-bit); a CMYK target is always
    /// 8-bit ([`ColorType::Cmyk8`]) and records [`loss::BIT_DEPTH_REDUCED`]
    /// when the source is 16-bit. Alpha channels and indexed palettes are
    /// expanded or dropped and reported ([`loss::ALPHA_DROPPED`],
    /// [`loss::PALETTE_EXPANDED`]). The target profile's ICC bytes are
    /// attached to the result.
    ///
    /// A missing embedded profile falls back to the built-in default for the
    /// surface's colour space and records [`loss::PROFILE_MISSING`]; an
    /// unspecified or invalid profile, a profile whose channel count does not
    /// match the surface layout, or a target the profiles cannot link is an
    /// error carrying a non-empty [`LossReport`].
    fn convert_color_space(
        &self,
        target: &Profile,
        intent: Intent,
        bpc: BlackPointCompensation,
    ) -> Result<(Surface, LossReport), LossReport>;

    /// Convert this surface to sRGB [`ColorType::Rgb8`].
    ///
    /// Equivalent to [`convert_color_space`](Self::convert_color_space) to
    /// the built-in sRGB profile with an RGB-8 output: 16-bit sources record
    /// [`loss::BIT_DEPTH_REDUCED`], alpha channels record
    /// [`loss::ALPHA_DROPPED`], and sources of another colour space record
    /// [`loss::COLORSPACE_CONVERTED`].
    fn convert_to_rgb8(
        &self,
        intent: Intent,
        bpc: BlackPointCompensation,
    ) -> Result<(Surface, LossReport), LossReport>;
}

impl SurfaceCmsExt for Surface {
    fn with_profile(mut self, profile: &Profile) -> Surface {
        self.color_space = surface_color_space(profile.color_space);
        self.icc_profile = Some(profile_icc(profile));
        self
    }

    fn with_builtin(self, builtin: Builtin) -> Surface {
        self.with_profile(builtin.profile())
    }

    fn cms_profile(&self) -> Result<(Profile, LossReport), LossReport> {
        let (profile, report) = resolve_profile(self)?;
        Ok(((*profile).clone(), report))
    }

    fn convert_color_space(
        &self,
        target: &Profile,
        intent: Intent,
        bpc: BlackPointCompensation,
    ) -> Result<(Surface, LossReport), LossReport> {
        convert(self, target, intent, bpc, false)
    }

    fn convert_to_rgb8(
        &self,
        intent: Intent,
        bpc: BlackPointCompensation,
    ) -> Result<(Surface, LossReport), LossReport> {
        convert(self, Builtin::Srgb.profile(), intent, bpc, true)
    }
}

fn surface_color_space(space: crate::ColorSpace) -> SurfaceColorSpace {
    match space {
        crate::ColorSpace::Rgb => SurfaceColorSpace::Srgb,
        crate::ColorSpace::Gray => SurfaceColorSpace::Gray,
        crate::ColorSpace::Cmyk => SurfaceColorSpace::Cmyk,
        _ => SurfaceColorSpace::Unspecified,
    }
}

fn profile_icc(profile: &Profile) -> IccProfile {
    IccProfile::named(profile.description.clone(), profile.to_bytes().to_vec())
}

fn profile_error(error: CmsError) -> LossReport {
    let code = match error {
        CmsError::Truncated | CmsError::BadSignature | CmsError::Invalid(_) => {
            loss::PROFILE_INVALID
        }
        _ => loss::PROFILE_UNSUPPORTED,
    };
    LossReport::single(format!("{code}: {error}"))
}

fn resolve_profile(surface: &Surface) -> Result<(Arc<Profile>, LossReport), LossReport> {
    let mut report = LossReport::new();
    if let Some(icc) = &surface.icc_profile {
        let profile = Profile::parse(&icc.data).map_err(profile_error)?;
        return Ok((Arc::new(profile), report));
    }
    let space = if surface.color_type == ColorType::Indexed8 {
        SurfaceColorSpace::Srgb
    } else {
        surface.color_space
    };
    let builtin = match space {
        SurfaceColorSpace::Srgb => Some(Builtin::Srgb),
        SurfaceColorSpace::Gray => Some(Builtin::DotGain20Compat),
        SurfaceColorSpace::Cmyk => Some(Builtin::CoatedCmyk),
        SurfaceColorSpace::Unspecified => None,
    };
    match builtin {
        Some(builtin) => {
            report.push(format!(
                "{}: no embedded ICC profile; assumed {}",
                loss::PROFILE_MISSING,
                builtin.description()
            ));
            Ok((Arc::new(builtin.profile().clone()), report))
        }
        None => Err(LossReport::single(format!(
            "{}: surface colour space is unspecified and it carries no ICC profile",
            loss::PROFILE_MISSING
        ))),
    }
}

/// Channel layout of a surface's pixel buffer.
struct SourceLayout {
    /// Colour channels (alpha excluded; indexed pixels expand to RGB).
    channels: usize,
    alpha: bool,
    depth: u8,
    indexed: bool,
}

fn source_layout(color_type: ColorType) -> SourceLayout {
    match color_type {
        ColorType::Rgba8 => SourceLayout {
            channels: 3,
            alpha: true,
            depth: 8,
            indexed: false,
        },
        ColorType::Rgb8 => SourceLayout {
            channels: 3,
            alpha: false,
            depth: 8,
            indexed: false,
        },
        ColorType::Indexed8 => SourceLayout {
            channels: 3,
            alpha: false,
            depth: 8,
            indexed: true,
        },
        ColorType::Gray8 => SourceLayout {
            channels: 1,
            alpha: false,
            depth: 8,
            indexed: false,
        },
        ColorType::GrayAlpha8 => SourceLayout {
            channels: 1,
            alpha: true,
            depth: 8,
            indexed: false,
        },
        ColorType::Rgba16 => SourceLayout {
            channels: 3,
            alpha: true,
            depth: 16,
            indexed: false,
        },
        ColorType::Rgb16 => SourceLayout {
            channels: 3,
            alpha: false,
            depth: 16,
            indexed: false,
        },
        ColorType::Gray16 => SourceLayout {
            channels: 1,
            alpha: false,
            depth: 16,
            indexed: false,
        },
        ColorType::GrayAlpha16 => SourceLayout {
            channels: 1,
            alpha: true,
            depth: 16,
            indexed: false,
        },
        ColorType::Cmyk8 => SourceLayout {
            channels: 4,
            alpha: false,
            depth: 8,
            indexed: false,
        },
    }
}

fn pixel_count(surface: &Surface) -> Result<usize, LossReport> {
    let width = usize::try_from(surface.width)
        .map_err(|_| LossReport::single("surface width does not fit usize"))?;
    let height = usize::try_from(surface.height)
        .map_err(|_| LossReport::single("surface height does not fit usize"))?;
    width
        .checked_mul(height)
        .ok_or_else(|| LossReport::single("surface pixel count overflows"))
}

fn check_pixels(surface: &Surface) -> Result<(), LossReport> {
    let width = usize::try_from(surface.width)
        .map_err(|_| LossReport::single("surface width does not fit usize"))?;
    let height = usize::try_from(surface.height)
        .map_err(|_| LossReport::single("surface height does not fit usize"))?;
    let bpp = surface.color_type.bytes_per_pixel();
    let row = width
        .checked_mul(bpp)
        .ok_or_else(|| LossReport::single("surface row width overflows"))?;
    if surface.stride < row {
        return Err(LossReport::single(format!(
            "surface stride {} is shorter than a row of {row} bytes",
            surface.stride
        )));
    }
    let needed = surface
        .stride
        .checked_mul(height)
        .ok_or_else(|| LossReport::single("surface pixel buffer size overflows"))?;
    if surface.pixels.len() < needed {
        return Err(LossReport::single(format!(
            "surface pixel buffer of {} bytes is shorter than stride × height = {needed}",
            surface.pixels.len()
        )));
    }
    Ok(())
}

fn expand_indexed(surface: &Surface) -> Result<(Vec<u8>, bool), LossReport> {
    let width = surface.width as usize;
    let height = surface.height as usize;
    let palette = &surface.palette;
    let mut out = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        let start = y * surface.stride;
        let row = &surface.pixels[start..start + width];
        for &index in row {
            let entry = palette.get(index as usize).ok_or_else(|| {
                LossReport::single(format!(
                    "indexed surface uses palette index {index}, but the palette has {} entries",
                    palette.len()
                ))
            })?;
            out.extend_from_slice(&[entry.red, entry.green, entry.blue]);
        }
    }
    let translucent = palette.iter().any(|entry| entry.alpha != 255);
    Ok((out, translucent))
}

fn read_u8(surface: &Surface, channels: usize) -> Vec<u8> {
    let bpp = surface.color_type.bytes_per_pixel();
    let width = surface.width as usize;
    let height = surface.height as usize;
    let mut out = Vec::with_capacity(width * height * channels);
    for y in 0..height {
        let start = y * surface.stride;
        let row = &surface.pixels[start..start + width * bpp];
        for pixel in row.chunks_exact(bpp) {
            out.extend_from_slice(&pixel[..channels]);
        }
    }
    out
}

fn read_u16(surface: &Surface, channels: usize) -> Vec<u16> {
    let bpp = surface.color_type.bytes_per_pixel();
    let width = surface.width as usize;
    let height = surface.height as usize;
    let mut out = Vec::with_capacity(width * height * channels);
    for y in 0..height {
        let start = y * surface.stride;
        let row = &surface.pixels[start..start + width * bpp];
        for pixel in row.chunks_exact(bpp) {
            for channel in 0..channels {
                let at = channel * 2;
                out.push(u16::from_be_bytes([pixel[at], pixel[at + 1]]));
            }
        }
    }
    out
}

fn transform_error(error: CmsError) -> LossReport {
    LossReport::single(format!("{}: {error}", loss::PROFILE_UNSUPPORTED))
}

fn convert(
    surface: &Surface,
    target: &Profile,
    intent: Intent,
    bpc: BlackPointCompensation,
    force_rgb8: bool,
) -> Result<(Surface, LossReport), LossReport> {
    let (source, mut report) = resolve_profile(surface)?;
    let layout = source_layout(surface.color_type);
    check_pixels(surface)?;
    let target_channels = target.channels();
    if !matches!(target_channels, 1 | 3 | 4) {
        return Err(LossReport::single(format!(
            "{}: destination profile colour space {:?} has {target_channels} channels; a Surface holds 1 (gray), 3 (RGB) or 4 (CMYK)",
            loss::PROFILE_UNSUPPORTED,
            target.color_space
        )));
    }
    if source.channels() != layout.channels {
        return Err(LossReport::single(format!(
            "{}: profile colour space {:?} has {} channels but surface layout {} carries {} colour channels",
            loss::PROFILE_UNSUPPORTED,
            source.color_space,
            source.channels(),
            surface.color_type.label(),
            layout.channels
        )));
    }

    let transform =
        Transform::new(&source, target, intent, bpc.enabled()).map_err(transform_error)?;

    if layout.alpha {
        report.push(format!("{}: alpha channel dropped", loss::ALPHA_DROPPED));
    }
    if source.color_space != target.color_space {
        report.push(format!(
            "{}: {:?} -> {:?}",
            loss::COLORSPACE_CONVERTED,
            source.color_space,
            target.color_space
        ));
    }

    let out_channels = if force_rgb8 { 3 } else { target_channels };
    let out_depth = if force_rgb8 || out_channels == 4 {
        8
    } else {
        layout.depth
    };
    let pixels = pixel_count(surface)?;
    let width = surface.width;
    let height = surface.height;

    let output = if layout.depth == 16 && out_depth == 16 {
        let source16 = read_u16(surface, layout.channels);
        let mut out16 = vec![0u16; pixels * out_channels];
        transform
            .convert_u16(&source16, layout.channels, &mut out16, out_channels, false)
            .map_err(transform_error)?;
        let mut bytes = Vec::with_capacity(pixels * out_channels * 2);
        for sample in out16 {
            bytes.extend_from_slice(&sample.to_be_bytes());
        }
        match out_channels {
            1 => Surface::from_gray16(width, height, bytes),
            3 => Surface::from_rgb16(width, height, bytes),
            _ => Err(LossReport::single(format!(
                "{}: a 16-bit Surface holds gray or RGB, not {out_channels} channels",
                loss::PROFILE_UNSUPPORTED
            ))),
        }?
    } else if layout.depth == 16 {
        let source16 = read_u16(surface, layout.channels);
        let mut out16 = vec![0u16; pixels * out_channels];
        transform
            .convert_u16(&source16, layout.channels, &mut out16, out_channels, false)
            .map_err(transform_error)?;
        let bytes: Vec<u8> = out16
            .into_iter()
            .map(|sample| ((u32::from(sample) * 255 + 32_767) / 65_535) as u8)
            .collect();
        report.push(format!(
            "{}: 16-bit channels reduced to 8-bit",
            loss::BIT_DEPTH_REDUCED
        ));
        build_u8(width, height, out_channels, bytes)?
    } else if layout.indexed {
        let (source8, translucent) = expand_indexed(surface)?;
        report.push(format!(
            "{}: indexed pixels expanded to RGB through the palette",
            loss::PALETTE_EXPANDED
        ));
        if translucent {
            report.push(format!(
                "{}: translucent palette entries dropped",
                loss::ALPHA_DROPPED
            ));
        }
        let mut out8 = vec![0u8; pixels * out_channels];
        transform
            .convert_u8(&source8, 3, &mut out8, out_channels, false)
            .map_err(transform_error)?;
        build_u8(width, height, out_channels, out8)?
    } else {
        let source8 = read_u8(surface, layout.channels);
        let mut out8 = vec![0u8; pixels * out_channels];
        transform
            .convert_u8(&source8, layout.channels, &mut out8, out_channels, false)
            .map_err(transform_error)?;
        build_u8(width, height, out_channels, out8)?
    };

    let output = output
        .with_color_space(surface_color_space(target.color_space))
        .with_icc_profile(profile_icc(target));
    Ok((output, report))
}

fn build_u8(
    width: u32,
    height: u32,
    channels: usize,
    bytes: Vec<u8>,
) -> Result<Surface, LossReport> {
    match channels {
        1 => Surface::from_gray8(width, height, bytes),
        3 => Surface::from_rgb8(width, height, bytes),
        4 => Surface::from_cmyk8(width, height, bytes),
        _ => Err(LossReport::single(format!(
            "{}: destination has {channels} channels; a Surface holds 1, 3 or 4",
            loss::PROFILE_UNSUPPORTED
        ))),
    }
}
