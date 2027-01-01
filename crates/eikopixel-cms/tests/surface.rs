//! Surface colour conversion tests: embedded and built-in profiles,
//! colour-space and bit-depth conversions, loss reporting, and agreement with
//! the direct [`Transform`] API.

use eikopixel::{ColorSpace as SurfaceColorSpace, ColorType, IccProfile, PaletteEntry, Surface};
use eikopixel_cms::loss::{
    has_loss, ALPHA_DROPPED, BIT_DEPTH_REDUCED, COLORSPACE_CONVERTED, PALETTE_EXPANDED,
    PROFILE_INVALID, PROFILE_MISSING, PROFILE_UNSUPPORTED,
};
use eikopixel_cms::{
    BlackPointCompensation, Builtin, ColorSpace, Intent, Profile, SurfaceCmsExt, Transform,
    TransformOptions,
};

const RELATIVE: Intent = Intent::RelativeColorimetric;
const BPC: BlackPointCompensation = BlackPointCompensation::On;

fn srgb() -> &'static Profile {
    Builtin::Srgb.profile()
}

fn p3() -> &'static Profile {
    Builtin::DisplayP3.profile()
}

fn cmyk() -> &'static Profile {
    Builtin::CoatedCmyk.profile()
}

fn gray22() -> &'static Profile {
    Builtin::GrayGamma22.profile()
}

/// The profile an embedded `IccProfile` yields: a built-in's encoded bytes
/// parsed back (parametric curves and matrices are quantised to s16.16 by
/// the ICC encoding, so the parsed profile can differ slightly from the
/// in-memory built-in).
fn parsed(profile: &Profile) -> Profile {
    Profile::parse(&profile.to_bytes()).expect("encoded profile parses")
}

#[test]
fn with_profile_attaches_icc_bytes_and_colour_space() {
    let cmyk_surface = Surface::from_cmyk8(1, 1, vec![0, 0, 0, 0])
        .expect("surface")
        .with_builtin(Builtin::CoatedCmyk);
    assert_eq!(cmyk_surface.color_space, SurfaceColorSpace::Cmyk);
    let icc = cmyk_surface.icc_profile.as_ref().expect("profile attached");
    assert_eq!(icc.name.as_deref(), Some(Builtin::CoatedCmyk.description()));
    let parsed = Profile::parse(&icc.data).expect("attached bytes parse");
    assert_eq!(parsed.description, cmyk().description);
    assert_eq!(&**parsed.to_bytes(), &**cmyk().to_bytes());

    let rgb_surface = Surface::from_rgb8(1, 1, vec![0, 0, 0])
        .expect("surface")
        .with_profile(p3());
    assert_eq!(rgb_surface.color_space, SurfaceColorSpace::Srgb);
    let parsed =
        Profile::parse(&rgb_surface.icc_profile.as_ref().expect("profile").data).expect("parse");
    assert_eq!(parsed.description, p3().description);

    let lab_surface = Surface::from_rgb8(1, 1, vec![0, 0, 0])
        .expect("surface")
        .with_profile(Builtin::LabD50.profile());
    assert_eq!(lab_surface.color_space, SurfaceColorSpace::Unspecified);
}

#[test]
fn cms_profile_uses_embedded_bytes_or_builtin_defaults() {
    let embedded = Surface::from_rgb8(1, 1, vec![0, 0, 0])
        .expect("surface")
        .with_builtin(Builtin::DisplayP3);
    let (profile, loss) = embedded.cms_profile().expect("embedded profile resolves");
    assert_eq!(profile.description, p3().description);
    assert!(loss.is_faithful());

    let rgb = Surface::from_rgb8(1, 1, vec![0, 0, 0]).expect("surface");
    let (profile, loss) = rgb.cms_profile().expect("sRGB default");
    assert_eq!(profile.description, srgb().description);
    assert!(has_loss(&loss, PROFILE_MISSING));
    assert!(loss.to_string().contains("sRGB IEC61966-2.1"));

    let gray = Surface::from_gray8(1, 1, vec![0]).expect("surface");
    let (profile, loss) = gray.cms_profile().expect("gray default");
    assert_eq!(profile.description, Builtin::DotGain20Compat.description());
    assert!(has_loss(&loss, PROFILE_MISSING));

    let cmyk_surface = Surface::from_cmyk8(1, 1, vec![0, 0, 0, 0]).expect("surface");
    let (profile, loss) = cmyk_surface.cms_profile().expect("CMYK default");
    assert_eq!(profile.description, cmyk().description);
    assert!(has_loss(&loss, PROFILE_MISSING));

    let unspecified = Surface::from_rgb8(1, 1, vec![0, 0, 0])
        .expect("surface")
        .with_color_space(SurfaceColorSpace::Unspecified);
    let error = unspecified.cms_profile().expect_err("no profile to infer");
    assert!(has_loss(&error, PROFILE_MISSING));
    let error = unspecified
        .convert_to_rgb8(RELATIVE, BPC)
        .expect_err("no profile to convert from");
    assert!(has_loss(&error, PROFILE_MISSING), "{error}");

    // A zero-sized surface converts to an empty surface without panicking.
    let empty = Surface::from_rgb8(0, 0, Vec::new()).expect("empty surface");
    let (empty_rgb, _) = empty
        .convert_to_rgb8(RELATIVE, BPC)
        .expect("empty conversion");
    assert_eq!(
        (empty_rgb.width, empty_rgb.height, empty_rgb.pixels.len()),
        (0, 0, 0)
    );

    let invalid = Surface::from_rgb8(1, 1, vec![0, 0, 0])
        .expect("surface")
        .with_icc_profile(IccProfile::new(vec![0u8; 200]));
    let error = invalid.cms_profile().expect_err("invalid ICC bytes");
    assert!(has_loss(&error, PROFILE_INVALID));
}

#[test]
fn convert_to_rgb8_cmyk_matches_the_transform() {
    let pixels = vec![
        0, 0, 0, 0, // paper white
        0, 0, 0, 255, // black ink
        255, 0, 0, 0, // cyan
        64, 128, 192, 32, // mixed
    ];
    let surface = Surface::from_cmyk8(2, 2, pixels.clone()).expect("surface");
    let (rgb, loss) = surface.convert_to_rgb8(RELATIVE, BPC).expect("conversion");
    assert_eq!(rgb.color_type, ColorType::Rgb8);
    assert_eq!(rgb.color_space, SurfaceColorSpace::Srgb);
    assert_eq!((rgb.width, rgb.height, rgb.stride), (2, 2, 6));
    assert!(
        has_loss(&loss, PROFILE_MISSING),
        "CMYK surface carried no profile"
    );
    assert!(has_loss(&loss, COLORSPACE_CONVERTED));

    let t = Transform::new(cmyk(), srgb(), RELATIVE, true).expect("transform");
    let mut expected = vec![0u8; 2 * 2 * 3];
    t.convert_u8(&pixels, 4, &mut expected, 3, false)
        .expect("direct");
    assert_eq!(rgb.pixels, expected);

    let white = &rgb.pixels[0..3];
    assert!(white.iter().all(|&c| c >= 250), "paper white {white:?}");
    let black = &rgb.pixels[3..6];
    assert!(black.iter().all(|&c| c <= 64), "black ink {black:?}");
    let cyan = &rgb.pixels[6..9];
    assert!(cyan[0] < cyan[1] && cyan[0] < cyan[2], "cyan {cyan:?}");

    let embedded = rgb.icc_profile.as_ref().expect("sRGB profile attached");
    assert_eq!(embedded.name.as_deref(), Some(Builtin::Srgb.description()));
}

#[test]
fn convert_to_rgb8_from_embedded_rgb_profile_is_faithful() {
    let pixels = vec![
        20u8, 60, 200, 255, 0, 0, 0, 255, 0, 128, 255, 255, 80, 80, 80,
    ];
    let surface = Surface::from_rgb8(5, 1, pixels.clone())
        .expect("surface")
        .with_builtin(Builtin::DisplayP3);
    let (rgb, loss) = surface.convert_to_rgb8(RELATIVE, BPC).expect("conversion");
    assert!(loss.is_faithful(), "P3 to sRGB with BPC: {loss}");
    assert_eq!(rgb.color_type, ColorType::Rgb8);
    assert_eq!(rgb.color_space, SurfaceColorSpace::Srgb);

    let t = Transform::new(&parsed(p3()), srgb(), RELATIVE, true).expect("transform");
    let mut expected = vec![0u8; pixels.len()];
    t.convert_u8(&pixels, 3, &mut expected, 3, false)
        .expect("direct");
    assert_eq!(rgb.pixels, expected);

    // No embedded profile: sRGB is assumed and recorded.
    let bare = Surface::from_rgb8(5, 1, pixels.clone()).expect("surface");
    let (out, loss) = bare.convert_to_rgb8(RELATIVE, BPC).expect("conversion");
    assert!(has_loss(&loss, PROFILE_MISSING));
    assert!(!has_loss(&loss, COLORSPACE_CONVERTED));
    let t = Transform::new(srgb(), srgb(), RELATIVE, true).expect("transform");
    let mut expected = vec![0u8; pixels.len()];
    t.convert_u8(&pixels, 3, &mut expected, 3, false)
        .expect("direct");
    assert_eq!(out.pixels, expected);
}

#[test]
fn convert_color_space_to_rgb_gray_and_cmyk() {
    let rgb_pixels = vec![255u8, 0, 0, 0, 255, 0, 0, 0, 255, 200, 100, 50];
    let source = Surface::from_rgb8(2, 2, rgb_pixels.clone())
        .expect("surface")
        .with_builtin(Builtin::Srgb);
    let embedded_srgb = parsed(srgb());

    // sRGB -> Display P3.
    let (p3_surface, loss) = source
        .convert_color_space(p3(), RELATIVE, BPC)
        .expect("P3 conversion");
    assert!(loss.is_faithful(), "{loss}");
    assert_eq!(p3_surface.color_type, ColorType::Rgb8);
    assert_eq!(p3_surface.color_space, SurfaceColorSpace::Srgb);
    let t = Transform::new(&embedded_srgb, p3(), RELATIVE, true).expect("transform");
    let mut expected = vec![0u8; rgb_pixels.len()];
    t.convert_u8(&rgb_pixels, 3, &mut expected, 3, false)
        .expect("direct");
    assert_eq!(p3_surface.pixels, expected);
    let attached = p3_surface.icc_profile.as_ref().expect("target profile");
    assert_eq!(
        &**Profile::parse(&attached.data).expect("parse").to_bytes(),
        &**p3().to_bytes()
    );

    // sRGB -> gray (gamma 2.2).
    let (gray_surface, loss) = source
        .convert_color_space(gray22(), RELATIVE, BPC)
        .expect("gray conversion");
    assert!(has_loss(&loss, COLORSPACE_CONVERTED), "{loss}");
    assert_eq!(gray_surface.color_type, ColorType::Gray8);
    assert_eq!(gray_surface.color_space, SurfaceColorSpace::Gray);
    let t = Transform::new(&embedded_srgb, gray22(), RELATIVE, true).expect("transform");
    let mut expected_gray = vec![0u8; 4];
    t.convert_u8(&rgb_pixels, 3, &mut expected_gray, 1, false)
        .expect("direct");
    assert_eq!(gray_surface.pixels, expected_gray);

    // Gray -> sRGB reports the colour-space conversion and gives neutral RGB.
    let (back, loss) = gray_surface
        .convert_color_space(srgb(), RELATIVE, BPC)
        .expect("gray to sRGB");
    assert!(has_loss(&loss, COLORSPACE_CONVERTED));
    assert_eq!(back.color_type, ColorType::Rgb8);
    assert_eq!(back.color_space, SurfaceColorSpace::Srgb);
    for pixel in back.pixels.chunks_exact(3) {
        assert!(
            pixel[0].abs_diff(pixel[1]) <= 1 && pixel[1].abs_diff(pixel[2]) <= 1,
            "neutral gray {pixel:?}"
        );
    }
    let t = Transform::new(&parsed(gray22()), srgb(), RELATIVE, true).expect("transform");
    let mut expected_rgb = vec![0u8; 12];
    t.convert_u8(&gray_surface.pixels, 1, &mut expected_rgb, 3, false)
        .expect("direct");
    assert_eq!(back.pixels, expected_rgb);

    // sRGB -> coated CMYK.
    let (cmyk_surface, loss) = source
        .convert_color_space(cmyk(), RELATIVE, BPC)
        .expect("CMYK conversion");
    assert!(has_loss(&loss, COLORSPACE_CONVERTED));
    assert_eq!(cmyk_surface.color_type, ColorType::Cmyk8);
    assert_eq!(cmyk_surface.color_space, SurfaceColorSpace::Cmyk);
    let t = Transform::new(&embedded_srgb, cmyk(), RELATIVE, true).expect("transform");
    let mut expected_cmyk = vec![0u8; 16];
    t.convert_u8(&rgb_pixels, 3, &mut expected_cmyk, 4, false)
        .expect("direct");
    assert_eq!(cmyk_surface.pixels, expected_cmyk);

    // sRGB white separates to no ink.
    let white = Surface::from_rgb8(1, 1, vec![255, 255, 255])
        .expect("surface")
        .with_builtin(Builtin::Srgb);
    let (paper, _) = white
        .convert_color_space(cmyk(), RELATIVE, BPC)
        .expect("paper");
    assert_eq!(paper.pixels, [0, 0, 0, 0]);
}

#[test]
fn sixteen_bit_conversions_preserve_depth_or_report_reduction() {
    let samples: [u16; 4 * 3] = [
        0, 0, 0, 65535, 65535, 65535, 0x1234, 0x5678, 0x9abc, 10000, 20000, 30000,
    ];
    let mut bytes = Vec::with_capacity(samples.len() * 2);
    for sample in samples {
        bytes.extend_from_slice(&sample.to_be_bytes());
    }
    let surface = Surface::from_rgb16(2, 2, bytes)
        .expect("surface")
        .with_builtin(Builtin::DisplayP3);

    // RGB-16 in, RGB-16 out: depth preserved and no loss recorded.
    let (out16, loss) = surface
        .convert_color_space(srgb(), RELATIVE, BPC)
        .expect("P3 16-bit to sRGB");
    assert!(loss.is_faithful(), "{loss}");
    assert_eq!(out16.color_type, ColorType::Rgb16);
    assert_eq!(out16.color_space, SurfaceColorSpace::Srgb);
    assert_eq!(out16.stride, 12);
    let embedded_p3 = parsed(p3());
    let t = Transform::new(&embedded_p3, srgb(), RELATIVE, true).expect("transform");
    let mut expected16 = vec![0u16; samples.len()];
    t.convert_u16(&samples, 3, &mut expected16, 3, false)
        .expect("direct");
    let mut expected_bytes = Vec::with_capacity(samples.len() * 2);
    for sample in &expected16 {
        expected_bytes.extend_from_slice(&sample.to_be_bytes());
    }
    assert_eq!(out16.pixels, expected_bytes);

    // convert_to_rgb8 always yields RGB-8 and reports the bit-depth reduction.
    let (out8, loss) = surface.convert_to_rgb8(RELATIVE, BPC).expect("REDUCED");
    assert!(has_loss(&loss, BIT_DEPTH_REDUCED));
    assert_eq!(out8.color_type, ColorType::Rgb8);
    let expected8: Vec<u8> = expected16
        .iter()
        .map(|&sample| ((u32::from(sample) * 255 + 32_767) / 65_535) as u8)
        .collect();
    assert_eq!(out8.pixels, expected8);

    // CMYK has no 16-bit layout: a 16-bit source is reduced and reported.
    let (out_cmyk, loss) = surface
        .convert_color_space(cmyk(), RELATIVE, BPC)
        .expect("CMYK conversion");
    assert!(has_loss(&loss, BIT_DEPTH_REDUCED));
    assert!(has_loss(&loss, COLORSPACE_CONVERTED));
    assert_eq!(out_cmyk.color_type, ColorType::Cmyk8);
    let t = Transform::new(&embedded_p3, cmyk(), RELATIVE, true).expect("transform");
    let mut expected_cmyk16 = vec![0u16; 4 * 4];
    t.convert_u16(&samples, 3, &mut expected_cmyk16, 4, false)
        .expect("direct");
    let expected_cmyk8: Vec<u8> = expected_cmyk16
        .iter()
        .map(|&sample| ((u32::from(sample) * 255 + 32_767) / 65_535) as u8)
        .collect();
    assert_eq!(out_cmyk.pixels, expected_cmyk8);

    // Gray-16 -> sRGB stays 16-bit.
    let gray = Surface::from_gray16(4, 1, vec![0, 0, 0x80, 0x00, 0xff, 0xff, 0x34, 0x12])
        .expect("surface")
        .with_builtin(Builtin::GrayGamma22);
    let (gray_rgb, loss) = gray
        .convert_color_space(srgb(), RELATIVE, BPC)
        .expect("gray to sRGB");
    assert!(has_loss(&loss, COLORSPACE_CONVERTED));
    assert!(!has_loss(&loss, BIT_DEPTH_REDUCED));
    assert_eq!(gray_rgb.color_type, ColorType::Rgb16);
    assert_eq!(gray_rgb.stride, 24);
    let first = [
        u16::from_be_bytes([gray_rgb.pixels[0], gray_rgb.pixels[1]]),
        u16::from_be_bytes([gray_rgb.pixels[2], gray_rgb.pixels[3]]),
        u16::from_be_bytes([gray_rgb.pixels[4], gray_rgb.pixels[5]]),
    ];
    assert!(
        first.iter().all(|&v| v == first[0]),
        "neutral gray {first:?}"
    );
}

#[test]
fn alpha_and_palette_channels_are_reported() {
    // RGBA-8 with an embedded sRGB profile: alpha dropped, colour converted.
    let rgba = Surface::from_rgba8(2, 1, vec![10, 20, 30, 128, 200, 100, 50, 255])
        .expect("surface")
        .with_builtin(Builtin::Srgb);
    let (rgb, loss) = rgba.convert_to_rgb8(RELATIVE, BPC).expect("conversion");
    assert!(has_loss(&loss, ALPHA_DROPPED));
    assert!(!has_loss(&loss, COLORSPACE_CONVERTED));
    assert_eq!(rgb.color_type, ColorType::Rgb8);
    assert_eq!(rgb.pixels.len(), 6);
    let t = Transform::new(&parsed(srgb()), srgb(), RELATIVE, true).expect("transform");
    let mut expected = vec![0u8; 6];
    t.convert_u8(&[10, 20, 30, 200, 100, 50], 3, &mut expected, 3, false)
        .expect("direct");
    assert_eq!(rgb.pixels, expected);

    // Gray+alpha-8 with a gray profile: alpha dropped, gray -> sRGB reported.
    let gray_alpha = Surface::from_gray_alpha8(2, 1, vec![40, 255, 200, 64])
        .expect("surface")
        .with_builtin(Builtin::GrayGamma22);
    let (gray_rgb, loss) = gray_alpha
        .convert_to_rgb8(RELATIVE, BPC)
        .expect("conversion");
    assert!(has_loss(&loss, ALPHA_DROPPED));
    assert!(has_loss(&loss, COLORSPACE_CONVERTED));
    assert_eq!(gray_rgb.color_type, ColorType::Rgb8);

    // Indexed pixels expand through the palette; an opaque palette drops no alpha.
    let palette = vec![
        PaletteEntry {
            red: 255,
            green: 0,
            blue: 0,
            alpha: 255,
        },
        PaletteEntry {
            red: 0,
            green: 255,
            blue: 0,
            alpha: 255,
        },
        PaletteEntry {
            red: 0,
            green: 0,
            blue: 255,
            alpha: 255,
        },
    ];
    let indexed = Surface::from_indexed8(3, 1, vec![0, 1, 2], palette.clone())
        .expect("surface")
        .with_builtin(Builtin::Srgb);
    let (expanded, loss) = indexed.convert_to_rgb8(RELATIVE, BPC).expect("conversion");
    assert!(has_loss(&loss, PALETTE_EXPANDED));
    assert!(!has_loss(&loss, ALPHA_DROPPED));
    assert!(!has_loss(&loss, COLORSPACE_CONVERTED));
    assert_eq!(expanded.color_type, ColorType::Rgb8);
    let t = Transform::new(&parsed(srgb()), srgb(), RELATIVE, true).expect("transform");
    let mut expected = vec![0u8; 9];
    t.convert_u8(
        &[255, 0, 0, 0, 255, 0, 0, 0, 255],
        3,
        &mut expected,
        3,
        false,
    )
    .expect("direct");
    assert_eq!(expanded.pixels, expected);

    // A translucent palette entry is reported as dropped alpha too.
    let mut translucent_palette = palette.clone();
    translucent_palette[1].alpha = 128;
    let indexed = Surface::from_indexed8(3, 1, vec![0, 1, 2], translucent_palette)
        .expect("surface")
        .with_builtin(Builtin::Srgb);
    let (_, loss) = indexed.convert_to_rgb8(RELATIVE, BPC).expect("conversion");
    assert!(has_loss(&loss, PALETTE_EXPANDED));
    assert!(has_loss(&loss, ALPHA_DROPPED));

    // An index past the palette is refused.
    let broken = Surface::from_indexed8(1, 1, vec![5], palette).expect("surface");
    let error = broken
        .convert_to_rgb8(RELATIVE, BPC)
        .expect_err("bad palette index");
    assert!(error.to_string().contains("palette index 5"), "{error}");
}

#[test]
fn invalid_unsupported_and_mismatched_profiles_are_refused() {
    // Invalid ICC bytes.
    let invalid = Surface::from_rgb8(1, 1, vec![0, 0, 0])
        .expect("surface")
        .with_icc_profile(IccProfile::new(vec![0u8; 200]));
    let error = invalid
        .convert_to_rgb8(RELATIVE, BPC)
        .expect_err("invalid profile");
    assert!(has_loss(&error, PROFILE_INVALID), "{error}");

    // A CMYK profile on an RGB layout: channel mismatch.
    let mismatch = Surface::from_rgb8(1, 1, vec![0, 0, 0])
        .expect("surface")
        .with_builtin(Builtin::CoatedCmyk);
    let error = mismatch
        .convert_to_rgb8(RELATIVE, BPC)
        .expect_err("mismatch");
    assert!(has_loss(&error, PROFILE_UNSUPPORTED), "{error}");
    assert!(error.to_string().contains("4 channels"), "{error}");

    // A valid profile whose colour space has no conversion path: an RGB
    // profile whose header declares HSV has no matrix/TRC model for that space.
    let mut hsv_bytes = srgb().to_bytes().to_vec();
    hsv_bytes[16..20].copy_from_slice(b"HSV ");
    let unsupported = Surface::from_rgb8(1, 1, vec![0, 0, 0])
        .expect("surface")
        .with_icc_profile(IccProfile::new(hsv_bytes));
    let error = unsupported
        .convert_to_rgb8(RELATIVE, BPC)
        .expect_err("unsupported source");
    assert!(has_loss(&error, PROFILE_UNSUPPORTED), "{error}");

    // A destination that holds two channels cannot be a Surface.
    let mut two_channel = srgb().clone();
    two_channel.color_space = ColorSpace::Color(2);
    let source = Surface::from_rgb8(1, 1, vec![0, 0, 0])
        .expect("surface")
        .with_builtin(Builtin::Srgb);
    let error = source
        .convert_color_space(&two_channel, RELATIVE, BPC)
        .expect_err("two-channel target");
    assert!(has_loss(&error, PROFILE_UNSUPPORTED), "{error}");
    assert!(error.to_string().contains("2 channels"), "{error}");

    // An RGB target with neither matrix/TRC nor BToA tables has no
    // PCS-to-device path.
    let mut no_path = srgb().clone();
    no_path.class = eikopixel_cms::ProfileClass::NamedColor;
    no_path.matrix = None;
    no_path.trc = None;
    let no_path_target = no_path.with_encoded_bytes();
    let error = source
        .convert_color_space(&no_path_target, RELATIVE, BPC)
        .expect_err("target has no PCS-to-device path");
    assert!(has_loss(&error, PROFILE_UNSUPPORTED), "{error}");
}

#[test]
fn padded_stride_surfaces_convert() {
    // stride 8 for 2 RGB-8 pixels per row (3 bytes of pixels + 1 padding byte).
    let pixels = vec![
        255, 0, 0, 0, 255, 0, 0xEE, 0xEE, // row 0: red, green, two padding bytes
        0, 0, 255, 255, 255, 255, 0xEE, 0xEE, // row 1: blue, white
    ];
    let surface = Surface {
        width: 2,
        height: 2,
        stride: 8,
        pixels,
        palette: Vec::new(),
        color_type: ColorType::Rgb8,
        color_space: SurfaceColorSpace::Srgb,
        icc_profile: None,
    }
    .with_builtin(Builtin::Srgb);
    let (rgb, loss) = surface.convert_to_rgb8(RELATIVE, BPC).expect("conversion");
    assert!(loss.is_faithful(), "{loss}");
    assert_eq!(rgb.stride, 6);
    let source = [255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255];
    let t = Transform::new(&parsed(srgb()), srgb(), RELATIVE, true).expect("transform");
    let mut expected = vec![0u8; 12];
    t.convert_u8(&source, 3, &mut expected, 3, false)
        .expect("direct");
    assert_eq!(rgb.pixels, expected);

    // A short buffer or a stride below the row width is refused.
    let short = Surface {
        width: 2,
        height: 2,
        stride: 8,
        pixels: vec![0u8; 12],
        palette: Vec::new(),
        color_type: ColorType::Rgb8,
        color_space: SurfaceColorSpace::Srgb,
        icc_profile: None,
    };
    assert!(short
        .convert_to_rgb8(RELATIVE, BPC)
        .expect_err("short buffer")
        .to_string()
        .contains("shorter"));
    let narrow = Surface {
        width: 2,
        height: 1,
        stride: 4,
        pixels: vec![0u8; 4],
        palette: Vec::new(),
        color_type: ColorType::Rgb8,
        color_space: SurfaceColorSpace::Srgb,
        icc_profile: None,
    };
    assert!(narrow
        .convert_to_rgb8(RELATIVE, BPC)
        .expect_err("narrow stride")
        .to_string()
        .contains("stride"));
}

#[test]
fn black_point_compensation_options_reach_the_transform() {
    assert_eq!(
        BlackPointCompensation::default(),
        BlackPointCompensation::On
    );
    assert!(BlackPointCompensation::On.enabled());
    assert!(!BlackPointCompensation::Off.enabled());
    assert_eq!(
        BlackPointCompensation::from(true),
        BlackPointCompensation::On
    );
    assert_eq!(
        BlackPointCompensation::from(false),
        BlackPointCompensation::Off
    );
    assert!(bool::from(BlackPointCompensation::On));
    assert!(!bool::from(BlackPointCompensation::Off));
    let options = TransformOptions::new(Intent::Perceptual, BlackPointCompensation::Off);
    assert_eq!(options.intent, Intent::Perceptual);
    assert!(!options.bpc);
    assert!(options.precise_float);

    // The Surface helper passes BPC through: results match Transform::new with
    // the same boolean for both settings.
    let pixels = vec![0, 0, 0, 255, 100, 80, 40, 20, 0, 0, 0, 0];
    let surface = Surface::from_cmyk8(3, 1, pixels.clone()).expect("surface");
    for bpc in [BlackPointCompensation::On, BlackPointCompensation::Off] {
        let (rgb, _) = surface.convert_to_rgb8(RELATIVE, bpc).expect("conversion");
        let t = Transform::new(cmyk(), srgb(), RELATIVE, bpc.enabled()).expect("transform");
        let mut expected = vec![0u8; 9];
        t.convert_u8(&pixels, 4, &mut expected, 3, false)
            .expect("direct");
        assert_eq!(rgb.pixels, expected, "{bpc:?}");
    }
}
