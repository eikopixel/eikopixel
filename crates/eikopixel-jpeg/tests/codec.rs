//! Codec tests for the JPEG crate over real encoded bytes and generated
//! surfaces.

use eikopixel::{ColorType, FromSurface, PaletteEntry, Surface, ToSurface};
use eikopixel_jpeg::loss::{
    has_loss, ALPHA_DROPPED, BIT_DEPTH_REDUCED, CHROMA_SUBSAMPLING, LOSSY_COMPRESSION,
};
use eikopixel_jpeg::{decode, encode, ChromaSubsampling, EncodeOptions, Jpeg};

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

fn options(quality: u8, chroma_subsampling: ChromaSubsampling) -> EncodeOptions {
    EncodeOptions {
        quality,
        chroma_subsampling,
        ..EncodeOptions::default()
    }
}

#[test]
fn round_trip_rgb8_quadrants_is_within_tolerance() {
    let source = quadrants_rgb8();
    let (bytes, encode_loss) =
        encode(&source, &options(100, ChromaSubsampling::R444)).expect("encode");
    assert!(has_loss(&encode_loss, LOSSY_COMPRESSION));
    assert!(!has_loss(&encode_loss, CHROMA_SUBSAMPLING));

    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert_eq!(decoded.width, 16);
    assert_eq!(decoded.height, 16);
    assert_eq!(decoded.color_type, ColorType::Rgb8);
    assert!(has_loss(&decode_loss, LOSSY_COMPRESSION));
    assert!(!has_loss(&decode_loss, CHROMA_SUBSAMPLING));
    let diff = max_diff(
        source.rgb8_pixels().unwrap(),
        decoded.rgb8_pixels().unwrap(),
    );
    assert!(diff <= 16, "4:4:4 quality 100 max channel diff was {diff}");
}

#[test]
fn round_trip_solid_and_gradient() {
    let solid = solid_rgb8(12, 8, [200, 40, 90]);
    let (solid_bytes, _) = encode(&solid, &options(90, ChromaSubsampling::R444)).expect("encode");
    let (decoded_solid, _) = decode(&solid_bytes).expect("decode");
    let diff = max_diff(
        solid.rgb8_pixels().unwrap(),
        decoded_solid.rgb8_pixels().unwrap(),
    );
    assert!(diff <= 8, "solid max channel diff was {diff}");

    let gradient = gradient_rgb8(24, 16);
    let (bytes, encode_loss) =
        encode(&gradient, &options(90, ChromaSubsampling::R444)).expect("encode");
    assert!(!has_loss(&encode_loss, CHROMA_SUBSAMPLING));
    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert!(has_loss(&decode_loss, LOSSY_COMPRESSION));
    let diff = max_diff(
        gradient.rgb8_pixels().unwrap(),
        decoded.rgb8_pixels().unwrap(),
    );
    assert!(
        diff <= 24,
        "gradient quality 90 4:4:4 max channel diff was {diff}"
    );
}

#[test]
fn grayscale_round_trip_decodes_to_gray8() {
    let (width, height) = (16u32, 16u32);
    let mut pixels = Vec::new();
    for y in 0..height {
        for x in 0..width {
            pixels.push(((x * 7 + y * 11) % 256) as u8);
        }
    }
    let source = Surface::from_gray8(width, height, pixels).expect("gray8");
    let (bytes, encode_loss) =
        encode(&source, &options(90, ChromaSubsampling::R420)).expect("encode");
    // Grayscale JPEGs have no chroma channels to subsample.
    assert!(!has_loss(&encode_loss, CHROMA_SUBSAMPLING));
    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Gray8);
    assert!(has_loss(&decode_loss, LOSSY_COMPRESSION));
    let diff = max_diff(
        source.gray8_pixels().unwrap(),
        decoded.gray8_pixels().unwrap(),
    );
    assert!(diff <= 20, "grayscale max channel diff was {diff}");
}

#[test]
fn rgba_alpha_loss_is_reported_and_subsampling_default_applies() {
    let mut rgba = Vec::new();
    for y in 0..8u8 {
        for x in 0..8u8 {
            rgba.extend_from_slice(&[x * 30, y * 30, 120, if x == 0 { 0 } else { 255 }]);
        }
    }
    let source = Surface::from_rgba8(8, 8, rgba).expect("rgba8");
    let (bytes, encode_loss) = encode(&source, &EncodeOptions::default()).expect("encode");
    assert!(has_loss(&encode_loss, LOSSY_COMPRESSION));
    assert!(has_loss(&encode_loss, ALPHA_DROPPED));
    assert!(has_loss(&encode_loss, CHROMA_SUBSAMPLING));

    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgb8);
    assert!(has_loss(&decode_loss, LOSSY_COMPRESSION));
    assert!(has_loss(&decode_loss, CHROMA_SUBSAMPLING));
    // RGB channels survive (approximately); the alpha channel does not.
    let source_rgb: Vec<u8> = source
        .rgba8_pixels()
        .unwrap()
        .chunks_exact(4)
        .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
        .collect();
    let diff = max_diff(&source_rgb, decoded.rgb8_pixels().unwrap());
    assert!(diff <= 40, "rgba->rgb max channel diff was {diff}");
}

#[test]
fn chroma_subsampling_option_is_reflected_in_reports() {
    let source = quadrants_rgb8();
    for (subsampling, expected_loss) in [
        (ChromaSubsampling::R444, false),
        (ChromaSubsampling::R422, true),
        (ChromaSubsampling::R420, true),
    ] {
        let (bytes, encode_loss) = encode(&source, &options(85, subsampling)).expect("encode");
        assert_eq!(
            has_loss(&encode_loss, CHROMA_SUBSAMPLING),
            expected_loss,
            "encode subsampling {subsampling:?}"
        );
        let (_, decode_loss) = decode(&bytes).expect("decode");
        assert_eq!(
            has_loss(&decode_loss, CHROMA_SUBSAMPLING),
            expected_loss,
            "decode subsampling {subsampling:?}"
        );
    }
}

#[test]
fn indexed_and_16_bit_surfaces_are_reported() {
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
            alpha: 0,
        },
    ];
    let indexed = Surface::from_indexed8(2, 2, vec![0, 1, 1, 0], palette).expect("indexed");
    let (bytes, loss) = encode(&indexed, &options(90, ChromaSubsampling::R444)).expect("encode");
    assert!(has_loss(&loss, ALPHA_DROPPED));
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
    let (bytes, loss) = encode(&rgb16, &options(90, ChromaSubsampling::R444)).expect("encode");
    assert!(has_loss(&loss, BIT_DEPTH_REDUCED));
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgb8);
    assert!(
        max_diff(
            &[0x12, 0x56, 0x9a, 0xff, 0x80, 0x11],
            decoded.rgb8_pixels().unwrap()
        ) <= 12
    );
}

#[test]
fn icc_profile_round_trips() {
    let profile: Vec<u8> = (0..=200u8).collect();
    let surface = solid_rgb8(8, 8, [10, 20, 30])
        .with_icc_profile(eikopixel::IccProfile::new(profile.clone()));
    let (bytes, loss) = encode(&surface, &options(90, ChromaSubsampling::R444)).expect("encode");
    assert!(!has_loss(&loss, eikopixel_jpeg::loss::METADATA_DROPPED));
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(
        decoded
            .icc_profile
            .as_ref()
            .map(|profile| profile.data.clone()),
        Some(profile)
    );
}

#[test]
fn encode_is_deterministic() {
    let surface = gradient_rgb8(16, 12);
    let first = encode(&surface, &options(80, ChromaSubsampling::R420)).expect("encode");
    let second = encode(&surface, &options(80, ChromaSubsampling::R420)).expect("encode");
    assert_eq!(first.0, second.0);
}

#[test]
fn progressive_and_restart_options_round_trip() {
    let surface = gradient_rgb8(16, 16);
    let options = EncodeOptions {
        quality: 95,
        chroma_subsampling: ChromaSubsampling::R444,
        progressive: true,
        optimize_huffman_tables: false,
        restart_interval: Some(3),
    };
    let (bytes, _) = encode(&surface, &options).expect("encode");
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!((decoded.width, decoded.height), (16, 16));
    let diff = max_diff(
        surface.rgb8_pixels().unwrap(),
        decoded.rgb8_pixels().unwrap(),
    );
    assert!(diff <= 24, "progressive max channel diff was {diff}");
}

#[test]
fn invalid_input_and_options_are_rejected() {
    assert!(matches!(decode(&[]), Err(eikopixel_jpeg::Error::Format(_))));
    assert!(matches!(
        decode(b"not a jpeg"),
        Err(eikopixel_jpeg::Error::Format(_))
    ));
    let surface = solid_rgb8(8, 8, [1, 2, 3]);
    let (bytes, _) = encode(&surface, &options(90, ChromaSubsampling::R444)).expect("encode");
    assert!(decode(&bytes[..bytes.len() / 2]).is_err());
    assert!(matches!(
        encode(&surface, &options(0, ChromaSubsampling::R444)),
        Err(eikopixel_jpeg::Error::Encode(_))
    ));
    assert!(matches!(
        encode(&surface, &options(101, ChromaSubsampling::R444)),
        Err(eikopixel_jpeg::Error::Encode(_))
    ));
    let too_wide = Surface::from_rgb8(20_000, 1, vec![0; 60_000]).expect("wide surface");
    assert!(matches!(
        encode(&too_wide, &EncodeOptions::default()),
        Err(eikopixel_jpeg::Error::LimitsExceeded(_))
    ));
}

#[test]
fn jpeg_model_projects_to_and_from_a_surface() {
    let surface = gradient_rgb8(16, 16);
    let model = Jpeg::from_surface(&surface).expect("from_surface");
    assert_eq!((model.width, model.height), (16, 16));
    assert_eq!(model.color_type, ColorType::Rgb8);
    assert!(has_loss(&model.loss, LOSSY_COMPRESSION));
    let back = model.to_surface().expect("to_surface");
    assert_eq!(back.color_type, ColorType::Rgb8);
    // The default encode profile is lossy 4:2:0 at quality 85.
    let source_pixels = surface.rgb8_pixels().unwrap();
    let target_pixels = back.rgb8_pixels().unwrap();
    let diff = max_diff(source_pixels, target_pixels);
    let mean = source_pixels
        .iter()
        .zip(target_pixels)
        .map(|(left, right)| u64::from(left.abs_diff(*right)))
        .sum::<u64>() as f64
        / source_pixels.len() as f64;
    assert!(
        diff <= 96,
        "from_surface default max channel diff was {diff}"
    );
    assert!(
        mean <= 20.0,
        "from_surface default mean channel error was {mean}"
    );

    let clamped = Jpeg::decode(
        &encode(&surface, &options(90, ChromaSubsampling::R444))
            .unwrap()
            .0,
    )
    .expect("decode");
    let clamped_surface = clamped.to_surface().expect("surface");
    assert_eq!((clamped_surface.width, clamped_surface.height), (16, 16));
}
