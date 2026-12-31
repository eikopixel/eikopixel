//! Codec tests for the JPEG XL crate over real encoded bytes and generated
//! surfaces.

use eikopixel::{ColorType, FromSurface, PaletteEntry, Surface, ToSurface};
use eikopixel_jxl::loss::{
    has_loss, BIT_DEPTH_REDUCED, COLORSPACE_CONVERTED, LOSSY_COMPRESSION, METADATA_DROPPED,
};
use eikopixel_jxl::{decode, encode, EncodeOptions, Error, Jxl};

fn solid_rgb8(width: u32, height: u32, color: [u8; 3]) -> Surface {
    let mut pixels = Vec::with_capacity((width * height * 3) as usize);
    for _ in 0..width * height {
        pixels.extend_from_slice(&color);
    }
    Surface::from_rgb8(width, height, pixels).expect("valid rgb8 surface")
}

fn gradient_rgb8(width: u32, height: u32) -> Surface {
    let mut pixels = Vec::with_capacity((width * height * 3) as usize);
    for y in 0..height {
        for x in 0..width {
            let r = (x * 255 / (width - 1).max(1)) as u8;
            let g = (y * 255 / (height - 1).max(1)) as u8;
            let b = ((x + y) * 255 / (width + height - 2).max(1)) as u8;
            pixels.extend_from_slice(&[r, g, b]);
        }
    }
    Surface::from_rgb8(width, height, pixels).expect("valid rgb8 surface")
}

fn red_white_rgb8(width: u32, height: u32) -> Surface {
    let mut pixels = Vec::with_capacity((width * height * 3) as usize);
    for y in 0..height {
        for x in 0..width {
            let color = if x < width / 2 {
                [255u8, 0, 0]
            } else {
                [255u8, 255, 255]
            };
            let _ = y;
            pixels.extend_from_slice(&color);
        }
    }
    Surface::from_rgb8(width, height, pixels).expect("valid rgb8 surface")
}

fn max_diff(a: &[u8], b: &[u8]) -> u8 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(left, right)| left.abs_diff(*right))
        .max()
        .unwrap_or(0)
}

fn mean_diff(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(left, right)| u64::from(left.abs_diff(*right)))
        .sum::<u64>() as f64
        / a.len() as f64
}

#[test]
fn lossless_round_trip_is_exact() {
    let source = red_white_rgb8(8, 6);
    let (bytes, encode_loss) = encode(&source, &EncodeOptions::default()).expect("encode");
    assert!(!has_loss(&encode_loss, LOSSY_COMPRESSION));
    assert!(!has_loss(&encode_loss, BIT_DEPTH_REDUCED));
    assert!(!has_loss(&encode_loss, METADATA_DROPPED));
    assert!(!bytes.is_empty());

    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert_eq!((decoded.width, decoded.height), (8, 6));
    assert_eq!(decoded.color_type, ColorType::Rgb8);
    assert!(!has_loss(&decode_loss, LOSSY_COMPRESSION));
    assert_eq!(
        source.rgb8_pixels().unwrap(),
        decoded.rgb8_pixels().unwrap()
    );

    let gradient = gradient_rgb8(16, 16);
    let (bytes, encode_loss) = encode(&gradient, &EncodeOptions::default()).expect("encode");
    assert!(!has_loss(&encode_loss, LOSSY_COMPRESSION));
    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert!(!has_loss(&decode_loss, LOSSY_COMPRESSION));
    assert_eq!(
        gradient.rgb8_pixels().unwrap(),
        decoded.rgb8_pixels().unwrap()
    );
}

#[test]
fn lossy_round_trip_is_within_tolerance() {
    let source = gradient_rgb8(16, 16);
    let options = EncodeOptions {
        distance: 1.0,
        ..EncodeOptions::default()
    };
    let (bytes, encode_loss) = encode(&source, &options).expect("encode");
    assert!(has_loss(&encode_loss, LOSSY_COMPRESSION));

    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert_eq!((decoded.width, decoded.height), (16, 16));
    assert_eq!(decoded.color_type, ColorType::Rgb8);
    assert!(has_loss(&decode_loss, LOSSY_COMPRESSION));
    let diff = max_diff(
        source.rgb8_pixels().unwrap(),
        decoded.rgb8_pixels().unwrap(),
    );
    let mean = mean_diff(
        source.rgb8_pixels().unwrap(),
        decoded.rgb8_pixels().unwrap(),
    );
    assert!(diff <= 64, "lossy max channel diff was {diff}");
    assert!(mean <= 12.0, "lossy mean channel error was {mean}");

    let (coarse_bytes, coarse_loss) = encode(
        &source,
        &EncodeOptions {
            distance: 5.0,
            ..EncodeOptions::default()
        },
    )
    .expect("encode");
    assert!(has_loss(&coarse_loss, LOSSY_COMPRESSION));
    let (coarse, coarse_decode_loss) = decode(&coarse_bytes).expect("decode");
    assert!(has_loss(&coarse_decode_loss, LOSSY_COMPRESSION));
    let coarse_diff = max_diff(source.rgb8_pixels().unwrap(), coarse.rgb8_pixels().unwrap());
    assert!(
        coarse_diff > 0,
        "distance 5 encoded identically to the source"
    );
}

#[test]
fn rgba_round_trips_lossless_and_lossy() {
    let mut rgba = Vec::new();
    for y in 0..8u8 {
        for x in 0..8u8 {
            rgba.extend_from_slice(&[x * 30, y * 30, 120, x * 32]);
        }
    }
    let source = Surface::from_rgba8(8, 8, rgba).expect("rgba8");

    let (bytes, encode_loss) = encode(&source, &EncodeOptions::default()).expect("encode");
    assert!(!has_loss(&encode_loss, LOSSY_COMPRESSION));
    assert!(!has_loss(&encode_loss, eikopixel_jxl::loss::ALPHA_DROPPED));
    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgba8);
    assert!(!has_loss(&decode_loss, LOSSY_COMPRESSION));
    assert_eq!(
        source.rgba8_pixels().unwrap(),
        decoded.rgba8_pixels().unwrap()
    );

    let (bytes, encode_loss) = encode(
        &source,
        &EncodeOptions {
            distance: 1.0,
            ..EncodeOptions::default()
        },
    )
    .expect("encode");
    assert!(has_loss(&encode_loss, LOSSY_COMPRESSION));
    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgba8);
    assert!(has_loss(&decode_loss, LOSSY_COMPRESSION));
    let source_pixels = source.rgba8_pixels().unwrap();
    let decoded_pixels = decoded.rgba8_pixels().unwrap();
    let rgb_diff = max_diff(
        &source_pixels
            .chunks_exact(4)
            .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
            .collect::<Vec<_>>(),
        &decoded_pixels
            .chunks_exact(4)
            .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
            .collect::<Vec<_>>(),
    );
    assert!(rgb_diff <= 64, "RGBA RGB max channel diff was {rgb_diff}");
}

#[test]
fn grayscale_and_gray_alpha_round_trip_exactly() {
    let mut gray = Vec::new();
    for y in 0..8u32 {
        for x in 0..8u32 {
            gray.push(((x * 7 + y * 11) % 256) as u8);
        }
    }
    let source = Surface::from_gray8(8, 8, gray).expect("gray8");
    let (bytes, encode_loss) = encode(&source, &EncodeOptions::default()).expect("encode");
    assert!(!has_loss(&encode_loss, LOSSY_COMPRESSION));
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Gray8);
    assert_eq!(
        source.gray8_pixels().unwrap(),
        decoded.gray8_pixels().unwrap()
    );

    let mut gray_alpha = Vec::new();
    for y in 0..8u8 {
        for x in 0..8u8 {
            gray_alpha.extend_from_slice(&[x * 32, y * 32]);
        }
    }
    let source = Surface::from_gray_alpha8(8, 8, gray_alpha).expect("gray+alpha");
    let (bytes, _) = encode(&source, &EncodeOptions::default()).expect("encode");
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::GrayAlpha8);
    assert_eq!(
        source.gray_alpha8_pixels().unwrap(),
        decoded.gray_alpha8_pixels().unwrap()
    );
}

#[test]
fn indexed_and_cmyk_and_16_bit_surfaces_are_reported() {
    let palette = vec![
        PaletteEntry {
            red: 255,
            green: 0,
            blue: 0,
            alpha: 255,
        },
        PaletteEntry {
            red: 0,
            green: 0,
            blue: 255,
            alpha: 128,
        },
    ];
    let indexed = Surface::from_indexed8(2, 2, vec![0, 1, 1, 0], palette).expect("indexed");
    let (bytes, loss) = encode(&indexed, &EncodeOptions::default()).expect("encode");
    assert!(!has_loss(&loss, LOSSY_COMPRESSION));
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgba8);
    assert_eq!(
        decoded.rgba8_pixels().unwrap(),
        &[255, 0, 0, 255, 0, 0, 255, 128, 0, 0, 255, 128, 255, 0, 0, 255]
    );

    let cmyk = Surface::from_cmyk8(2, 1, vec![0, 255, 255, 0, 255, 0, 255, 0]).expect("cmyk8");
    let (bytes, loss) = encode(&cmyk, &EncodeOptions::default()).expect("encode");
    assert!(has_loss(&loss, COLORSPACE_CONVERTED));
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgb8);

    let rgb16 = Surface::from_rgb16(
        2,
        1,
        vec![
            0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xff, 0x00, 0x80, 0x00, 0x11, 0x22,
        ],
    )
    .expect("rgb16");
    let (bytes, loss) = encode(&rgb16, &EncodeOptions::default()).expect("encode");
    assert!(has_loss(&loss, BIT_DEPTH_REDUCED));
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgb8);
    assert_eq!(
        decoded.rgb8_pixels().unwrap(),
        &[0x12, 0x56, 0x9a, 0xff, 0x80, 0x11]
    );
}

#[test]
fn icc_profile_is_dropped_and_reported() {
    let profile: Vec<u8> = (0..=200u8).collect();
    let surface =
        solid_rgb8(8, 8, [10, 20, 30]).with_icc_profile(eikopixel::IccProfile::new(profile));
    let (bytes, loss) = encode(&surface, &EncodeOptions::default()).expect("encode");
    assert!(has_loss(&loss, METADATA_DROPPED));
    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert!(decoded.icc_profile.is_none());
    assert!(!has_loss(&decode_loss, METADATA_DROPPED));
}

#[test]
fn encode_is_deterministic() {
    let surface = gradient_rgb8(16, 12);
    let first = encode(&surface, &EncodeOptions::default()).expect("encode");
    let second = encode(&surface, &EncodeOptions::default()).expect("encode");
    assert_eq!(first.0, second.0);

    let lossy = EncodeOptions {
        distance: 2.0,
        ..EncodeOptions::default()
    };
    let first = encode(&surface, &lossy).expect("encode");
    let second = encode(&surface, &lossy).expect("encode");
    assert_eq!(first.0, second.0);
}

#[test]
fn invalid_input_and_options_are_rejected() {
    assert!(matches!(decode(&[]), Err(Error::Format(_))));
    assert!(matches!(decode(b"not a jxl"), Err(Error::Format(_))));
    let surface = solid_rgb8(8, 8, [1, 2, 3]);
    let (bytes, _) = encode(&surface, &EncodeOptions::default()).expect("encode");
    assert!(decode(&bytes[..bytes.len() / 2]).is_err());

    for distance in [-1.0, f32::NAN, f32::INFINITY] {
        let options = EncodeOptions {
            distance,
            ..EncodeOptions::default()
        };
        assert!(matches!(encode(&surface, &options), Err(Error::Encode(_))));
    }
    let bad_effort = EncodeOptions {
        effort: eikopixel_jxl::MAX_EFFORT + 1,
        ..EncodeOptions::default()
    };
    assert!(matches!(
        encode(&surface, &bad_effort),
        Err(Error::Encode(_))
    ));

    let too_wide = Surface::from_rgb8(20_000, 1, vec![0; 60_000]).expect("wide surface");
    assert!(matches!(
        encode(&too_wide, &EncodeOptions::default()),
        Err(Error::LimitsExceeded(_))
    ));
}

#[test]
fn jxl_model_projects_to_and_from_a_surface() {
    let surface = gradient_rgb8(16, 16);
    let model = Jxl::from_surface(&surface).expect("from_surface");
    assert_eq!((model.width, model.height), (16, 16));
    assert_eq!(model.color_type, ColorType::Rgb8);
    assert!(!has_loss(&model.loss, LOSSY_COMPRESSION));
    assert!(model.icc_profile.is_none());

    let back = model.to_surface().expect("to_surface");
    assert_eq!(back.color_type, ColorType::Rgb8);
    assert_eq!(surface.rgb8_pixels().unwrap(), back.rgb8_pixels().unwrap());
}
