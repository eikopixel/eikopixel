//! Codec tests for the HEIC crate over real encoded bytes and generated
//! surfaces.

use eikopixel::{ColorType, FromSurface, PaletteEntry, Surface, ToSurface};
use eikopixel_heic::loss::{
    has_loss, ANIMATION_FIRST_FRAME_ONLY, BIT_DEPTH_REDUCED, CHROMA_SUBSAMPLING,
    COLORSPACE_CONVERTED, LOSSY_COMPRESSION, METADATA_DROPPED,
};
use eikopixel_heic::{decode, encode, ChromaFormat, EncodeOptions, EncodeSpeed, Error, Heic};

fn solid_rgb8(width: u32, height: u32, color: [u8; 3]) -> Surface {
    let mut pixels = Vec::with_capacity((width * height * 3) as usize);
    for _ in 0..width * height {
        pixels.extend_from_slice(&color);
    }
    Surface::from_rgb8(width, height, pixels).expect("valid rgb8 surface")
}

fn quadrants_rgb8() -> Surface {
    let colors = [[255u8, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255]];
    let (width, height) = (16u32, 16u32);
    let mut pixels = Vec::with_capacity((width * height * 3) as usize);
    for y in 0..height {
        for x in 0..width {
            let color = colors[((y >= height / 2) as usize) * 2 + (x >= width / 2) as usize];
            pixels.extend_from_slice(&color);
        }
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
fn round_trip_rgb8_quadrants_is_within_tolerance() {
    let source = quadrants_rgb8();
    let options = EncodeOptions {
        chroma_format: ChromaFormat::Ycbcr444,
        ..EncodeOptions::default()
    };
    let (bytes, encode_loss) = encode(&source, &options).expect("encode");
    assert!(has_loss(&encode_loss, LOSSY_COMPRESSION));
    assert!(!has_loss(&encode_loss, CHROMA_SUBSAMPLING));
    assert!(!has_loss(&encode_loss, BIT_DEPTH_REDUCED));
    assert!(bytes.len() > 20);

    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert_eq!(decoded.width, 16);
    assert_eq!(decoded.height, 16);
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
    assert!(diff <= 64, "quadrants max channel diff was {diff}");
    assert!(mean <= 16.0, "quadrants mean channel error was {mean}");

    let (bytes, encode_loss) = encode(&source, &EncodeOptions::default()).expect("encode");
    assert!(has_loss(&encode_loss, LOSSY_COMPRESSION));
    assert!(has_loss(&encode_loss, CHROMA_SUBSAMPLING));
    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgb8);
    assert!(has_loss(&decode_loss, LOSSY_COMPRESSION));
    let mean = mean_diff(
        source.rgb8_pixels().unwrap(),
        decoded.rgb8_pixels().unwrap(),
    );
    assert!(
        mean <= 32.0,
        "4:2:0 quadrants mean channel error was {mean}"
    );
}

#[test]
fn round_trip_solid_and_gradient() {
    let solid = solid_rgb8(12, 8, [200, 40, 90]);
    let (solid_bytes, _) = encode(&solid, &EncodeOptions::default()).expect("encode");
    let (decoded_solid, _) = decode(&solid_bytes).expect("decode");
    let diff = max_diff(
        solid.rgb8_pixels().unwrap(),
        decoded_solid.rgb8_pixels().unwrap(),
    );
    assert!(diff <= 24, "solid max channel diff was {diff}");

    let gradient = gradient_rgb8(24, 16);
    let (bytes, encode_loss) = encode(&gradient, &EncodeOptions::default()).expect("encode");
    assert!(has_loss(&encode_loss, LOSSY_COMPRESSION));
    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert!(has_loss(&decode_loss, LOSSY_COMPRESSION));
    let diff = max_diff(
        gradient.rgb8_pixels().unwrap(),
        decoded.rgb8_pixels().unwrap(),
    );
    let mean = mean_diff(
        gradient.rgb8_pixels().unwrap(),
        decoded.rgb8_pixels().unwrap(),
    );
    assert!(diff <= 64, "gradient max channel diff was {diff}");
    assert!(mean <= 12.0, "gradient mean channel error was {mean}");
}

#[test]
fn lossless_round_trip_is_exact() {
    let surface = quadrants_rgb8();
    let options = EncodeOptions {
        chroma_format: ChromaFormat::Lossless,
        ..EncodeOptions::default()
    };
    let (bytes, encode_loss) = encode(&surface, &options).expect("encode");
    assert!(!has_loss(&encode_loss, LOSSY_COMPRESSION));
    assert!(!has_loss(&encode_loss, CHROMA_SUBSAMPLING));

    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgb8);
    assert!(!has_loss(&decode_loss, LOSSY_COMPRESSION));
    assert_eq!(
        surface.rgb8_pixels().unwrap(),
        decoded.rgb8_pixels().unwrap()
    );

    let gradient = gradient_rgb8(16, 12);
    let (bytes, _) = encode(&gradient, &options).expect("encode");
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(
        gradient.rgb8_pixels().unwrap(),
        decoded.rgb8_pixels().unwrap()
    );
}

#[test]
fn rgba_alpha_round_trips_lossy_and_lossless() {
    let mut rgba = Vec::new();
    for y in 0..8u8 {
        for x in 0..8u8 {
            rgba.extend_from_slice(&[x * 30, y * 30, 120, x * 32]);
        }
    }
    let source = Surface::from_rgba8(8, 8, rgba).expect("rgba8");

    let (bytes, encode_loss) = encode(&source, &EncodeOptions::default()).expect("encode");
    assert!(has_loss(&encode_loss, LOSSY_COMPRESSION));
    assert!(!has_loss(&encode_loss, eikopixel_heic::loss::ALPHA_DROPPED));
    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgba8);
    assert!(has_loss(&decode_loss, LOSSY_COMPRESSION));
    let source_pixels = source.rgba8_pixels().unwrap();
    let decoded_pixels = decoded.rgba8_pixels().unwrap();
    let alpha_diff = max_diff(
        &source_pixels
            .chunks_exact(4)
            .map(|pixel| pixel[3])
            .collect::<Vec<_>>(),
        &decoded_pixels
            .chunks_exact(4)
            .map(|pixel| pixel[3])
            .collect::<Vec<_>>(),
    );
    assert!(alpha_diff <= 64, "alpha max diff was {alpha_diff}");

    let options = EncodeOptions {
        chroma_format: ChromaFormat::Lossless,
        ..EncodeOptions::default()
    };
    let (bytes, encode_loss) = encode(&source, &options).expect("encode");
    assert!(!has_loss(&encode_loss, LOSSY_COMPRESSION));
    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgba8);
    assert!(!has_loss(&decode_loss, LOSSY_COMPRESSION));
    assert_eq!(source_pixels, decoded.rgba8_pixels().unwrap());
}

#[test]
fn grayscale_and_gray_alpha_round_trip() {
    let mut gray = Vec::new();
    for y in 0..8u32 {
        for x in 0..8u32 {
            gray.push(((x * 7 + y * 11) % 256) as u8);
        }
    }
    let source = Surface::from_gray8(8, 8, gray).expect("gray8");
    let (bytes, _) = encode(&source, &EncodeOptions::default()).expect("encode");
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgb8);
    let source_rgb: Vec<u8> = source
        .gray8_pixels()
        .unwrap()
        .iter()
        .flat_map(|&value| [value, value, value])
        .collect();
    let diff = max_diff(&source_rgb, decoded.rgb8_pixels().unwrap());
    assert!(diff <= 48, "grayscale max channel diff was {diff}");

    let mut gray_alpha = Vec::new();
    for y in 0..8u8 {
        for x in 0..8u8 {
            gray_alpha.extend_from_slice(&[x * 32, if y == 0 { 0 } else { 255 }]);
        }
    }
    let source = Surface::from_gray_alpha8(8, 8, gray_alpha).expect("gray+alpha");
    let (bytes, _) = encode(&source, &EncodeOptions::default()).expect("encode");
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgba8);
}

#[test]
fn chroma_format_is_reflected_in_reports() {
    let source = quadrants_rgb8();
    for (format, subsampled, lossy) in [
        (ChromaFormat::Ycbcr420, true, true),
        (ChromaFormat::Ycbcr422, true, true),
        (ChromaFormat::Ycbcr444, false, true),
        (ChromaFormat::Lossless, false, false),
    ] {
        let options = EncodeOptions {
            chroma_format: format,
            speed: EncodeSpeed::Fast,
            ..EncodeOptions::default()
        };
        let (bytes, encode_loss) = encode(&source, &options).expect("encode");
        assert_eq!(
            has_loss(&encode_loss, CHROMA_SUBSAMPLING),
            subsampled,
            "encode chroma loss for {format:?}"
        );
        assert_eq!(
            has_loss(&encode_loss, LOSSY_COMPRESSION),
            lossy,
            "encode lossy loss for {format:?}"
        );
        let (decoded, decode_loss) = decode(&bytes).expect("decode");
        assert_eq!((decoded.width, decoded.height), (16, 16));
        assert_eq!(
            has_loss(&decode_loss, LOSSY_COMPRESSION),
            lossy,
            "decode lossy loss for {format:?}"
        );
    }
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
    assert!(!has_loss(&loss, eikopixel_heic::loss::ALPHA_DROPPED));
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgba8);

    let cmyk = Surface::from_cmyk8(2, 1, vec![0, 255, 255, 0, 255, 0, 255, 0]).expect("cmyk8");
    let (bytes, loss) = encode(&cmyk, &EncodeOptions::default()).expect("encode");
    assert!(has_loss(&loss, COLORSPACE_CONVERTED));
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgb8);

    let mut rgb16_pixels = Vec::new();
    for _ in 0..64 {
        rgb16_pixels.extend_from_slice(&[0xff, 0x00, 0x80, 0x00, 0x11, 0x22]);
    }
    let rgb16 = Surface::from_rgb16(8, 8, rgb16_pixels).expect("rgb16");
    let (bytes, loss) = encode(&rgb16, &EncodeOptions::default()).expect("encode");
    assert!(has_loss(&loss, BIT_DEPTH_REDUCED));
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgb8);
    let diff = max_diff(
        &[0xff, 0x80, 0x11].repeat(64),
        decoded.rgb8_pixels().unwrap(),
    );
    assert!(diff <= 24, "16-bit reduced max channel diff was {diff}");
}

#[test]
fn icc_profile_round_trips() {
    let profile: Vec<u8> = (0..=200u8).collect();
    let surface = solid_rgb8(8, 8, [10, 20, 30])
        .with_icc_profile(eikopixel::IccProfile::new(profile.clone()));
    let (bytes, loss) = encode(&surface, &EncodeOptions::default()).expect("encode");
    assert!(!has_loss(&loss, METADATA_DROPPED));
    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert_eq!(
        decoded
            .icc_profile
            .as_ref()
            .map(|profile| profile.data.clone()),
        Some(profile)
    );
    assert!(!has_loss(&decode_loss, METADATA_DROPPED));
}

#[test]
fn encode_is_deterministic() {
    let surface = gradient_rgb8(16, 12);
    let first = encode(&surface, &EncodeOptions::default()).expect("encode");
    let second = encode(&surface, &EncodeOptions::default()).expect("encode");
    assert_eq!(first.0, second.0);
}

#[test]
fn invalid_input_and_options_are_rejected() {
    assert!(matches!(decode(&[]), Err(Error::Format(_))));
    assert!(matches!(decode(b"not a heic"), Err(Error::Format(_))));
    let surface = solid_rgb8(8, 8, [1, 2, 3]);
    let (bytes, _) = encode(&surface, &EncodeOptions::default()).expect("encode");
    assert!(decode(&bytes[..bytes.len() / 2]).is_err());

    let bad_quality = EncodeOptions {
        quality: 101,
        ..EncodeOptions::default()
    };
    assert!(matches!(
        encode(&surface, &bad_quality),
        Err(Error::Encode(_))
    ));

    let too_wide = Surface::from_rgb8(20_000, 1, vec![0; 60_000]).expect("wide surface");
    assert!(matches!(
        encode(&too_wide, &EncodeOptions::default()),
        Err(Error::LimitsExceeded(_))
    ));
}

#[test]
fn heic_model_projects_to_and_from_a_surface() {
    let surface = gradient_rgb8(16, 16);
    let model = Heic::from_surface(&surface).expect("from_surface");
    assert_eq!((model.width, model.height), (16, 16));
    assert_eq!(model.color_type, ColorType::Rgb8);
    assert!(has_loss(&model.loss, LOSSY_COMPRESSION));

    let back = model.to_surface().expect("to_surface");
    assert_eq!(back.color_type, ColorType::Rgb8);
    let diff = max_diff(surface.rgb8_pixels().unwrap(), back.rgb8_pixels().unwrap());
    assert!(diff <= 64, "from_surface max channel diff was {diff}");
}

#[test]
fn animated_sequence_decodes_first_frame_only() {
    let first = heifer::Image::filled(8, 6, 8, [255, 0, 0, 255]);
    let second = heifer::Image::filled(8, 6, 8, [0, 0, 255, 255]);
    let bytes = heifer::encode_sequence(
        &[first, second],
        &[0.5, 0.5],
        &heifer::EncodeOptions::new().with_speed(heifer::EncodeSpeed::Fast),
    )
    .expect("encode sequence");

    let (decoded, loss) = decode(&bytes).expect("decode sequence");
    assert_eq!((decoded.width, decoded.height), (8, 6));
    assert!(has_loss(&loss, ANIMATION_FIRST_FRAME_ONLY));
    let rgb = decoded.rgb8_pixels().unwrap();
    assert!(
        rgb[0] > 200 && rgb[1] < 60 && rgb[2] < 60,
        "first frame was not red: {:?}",
        &rgb[..3]
    );
}
