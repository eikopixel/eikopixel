//! Codec tests for the QOI crate over real encoded bytes and generated
//! surfaces.

use eikopixel::{ColorSpace, ColorType, FromSurface, IccProfile, PaletteEntry, Surface, ToSurface};
use eikopixel_qoi::loss::{has_loss, BIT_DEPTH_REDUCED, COLORSPACE_CONVERTED, METADATA_DROPPED};
use eikopixel_qoi::{decode, encode, EncodeOptions, Error, Qoi};

fn qoi_header(width: u32, height: u32, channels: u8, colorspace: u8) -> Vec<u8> {
    let mut b = b"qoif".to_vec();
    b.extend_from_slice(&width.to_be_bytes());
    b.extend_from_slice(&height.to_be_bytes());
    b.push(channels);
    b.push(colorspace);
    b
}

fn end_marker() -> [u8; 8] {
    [0, 0, 0, 0, 0, 0, 0, 1]
}

#[test]
fn decode_known_chunk_streams() {
    // 1x1 RGB: QOI_OP_RGB red.
    let mut bytes = qoi_header(1, 1, 3, 0);
    bytes.extend_from_slice(&[0xfe, 255, 0, 0]);
    bytes.extend_from_slice(&end_marker());
    let (surface, loss) = decode(&bytes).expect("RGB chunk");
    assert!(loss.is_faithful());
    assert_eq!(surface.color_type, ColorType::Rgb8);
    assert_eq!(surface.rgb8_pixels().unwrap(), &[255, 0, 0]);

    // 1x1 RGBA: QOI_OP_RGBA.
    let mut bytes = qoi_header(1, 1, 4, 0);
    bytes.extend_from_slice(&[0xff, 10, 20, 30, 40]);
    bytes.extend_from_slice(&end_marker());
    let (surface, _) = decode(&bytes).expect("RGBA chunk");
    assert_eq!(surface.color_type, ColorType::Rgba8);
    assert_eq!(surface.rgba8_pixels().unwrap(), &[10, 20, 30, 40]);

    // Initial index entry 0 is transparent black.
    let mut bytes = qoi_header(1, 1, 4, 0);
    bytes.push(0x00);
    bytes.extend_from_slice(&end_marker());
    let (surface, _) = decode(&bytes).expect("index chunk");
    assert_eq!(surface.rgba8_pixels().unwrap(), &[0, 0, 0, 0]);

    // QOI_OP_DIFF relative to initial [0, 0, 0, 255]: add 1 to each channel.
    let mut bytes = qoi_header(1, 1, 3, 0);
    bytes.push(0x40 | (3 << 4) | (3 << 2) | 3);
    bytes.extend_from_slice(&end_marker());
    let (surface, _) = decode(&bytes).expect("diff chunk");
    assert_eq!(surface.rgb8_pixels().unwrap(), &[1, 1, 1]);

    // QOI_OP_LUMA: green +5, red +3, blue -2.
    let mut bytes = qoi_header(2, 1, 3, 0);
    // First pixel [50, 50, 50] via RGB chunk.
    bytes.extend_from_slice(&[0xfe, 50, 50, 50]);
    // vg = 5 -> 0x80 | (5 + 32) = 0xa5; dr_dg = -2 -> nibble 6; db_dg = -7 -> nibble 1.
    bytes.push(0x80 | (5 + 32));
    bytes.push((6 << 4) | 1);
    bytes.extend_from_slice(&end_marker());
    let (surface, _) = decode(&bytes).expect("luma chunk");
    assert_eq!(surface.rgb8_pixels().unwrap(), &[50, 50, 50, 53, 55, 48]);

    // QOI_OP_RUN of three extra pixels after an RGB chunk (four in total).
    let mut bytes = qoi_header(4, 1, 3, 0);
    bytes.extend_from_slice(&[0xfe, 5, 5, 5]);
    bytes.push(0xc0 | (3 - 1));
    bytes.extend_from_slice(&end_marker());
    let (surface, _) = decode(&bytes).expect("run chunk");
    assert_eq!(surface.rgb8_pixels().unwrap(), &[5, 5, 5].repeat(4));

    // Linear colour space flag maps to ColorSpace::Unspecified.
    let mut bytes = qoi_header(1, 1, 3, 1);
    bytes.extend_from_slice(&[0xfe, 1, 2, 3]);
    bytes.extend_from_slice(&end_marker());
    let (surface, _) = decode(&bytes).expect("linear QOI");
    assert_eq!(surface.color_space, ColorSpace::Unspecified);
}

#[test]
fn round_trips_gradients_without_loss() {
    let mut rgb = Vec::new();
    let mut rgba = Vec::new();
    for y in 0u32..23 {
        for x in 0u32..19 {
            let r = (x * 11) as u8;
            let g = (y * 9) as u8;
            let b = ((x + y) * 5) as u8;
            let a = (30 + x * 10).min(255) as u8;
            rgb.extend_from_slice(&[r, g, b]);
            rgba.extend_from_slice(&[r, g, b, a]);
        }
    }
    for surface in [
        Surface::from_rgb8(19, 23, rgb).expect("rgb8"),
        Surface::from_rgba8(19, 23, rgba).expect("rgba8"),
    ] {
        let (bytes, loss) = encode(&surface, &EncodeOptions::default()).expect("encode");
        assert!(loss.is_faithful(), "{loss}");
        assert_eq!(&bytes[..4], b"qoif");
        assert_eq!(bytes[12], surface.color_type.channels() as u8);
        let (back, loss) = decode(&bytes).expect("decode");
        assert!(loss.is_faithful(), "{loss}");
        assert_eq!(back.color_type, surface.color_type);
        assert_eq!(
            back.pixels_as(surface.color_type).unwrap(),
            surface.pixels_as(surface.color_type).unwrap()
        );
    }
}

#[test]
fn long_runs_and_near_colours_use_bounded_chunks() {
    // 100 identical pixels: the run must split at 62.
    let solid = Surface::from_rgba8(100, 1, [7, 8, 9, 10].repeat(100)).expect("solid");
    let (bytes, _) = encode(&solid, &EncodeOptions::default()).expect("encode");
    let body = &bytes[14..bytes.len() - 8];
    assert!(
        body.len() <= 1 + 6 + 2,
        "solid run is compact: {}",
        body.len()
    );
    let (back, _) = decode(&bytes).expect("decode");
    assert_eq!(back.rgba8_pixels().unwrap(), solid.rgba8_pixels().unwrap());

    // Alternating near colours exercise diff/luma and index operations.
    let mut pixels = Vec::new();
    for i in 0..128u8 {
        pixels.extend_from_slice(&[i.wrapping_mul(3), i, i.wrapping_add(1), 255]);
    }
    let surface = Surface::from_rgba8(128, 1, pixels).expect("gradient");
    let (bytes, _) = encode(&surface, &EncodeOptions::default()).expect("encode");
    let (back, _) = decode(&bytes).expect("decode");
    assert_eq!(
        back.rgba8_pixels().unwrap(),
        surface.rgba8_pixels().unwrap()
    );

    // Two identical pixels separated by a different one exercise index lookup.
    let surface = Surface::from_rgb8(3, 1, vec![255, 0, 0, 0, 0, 255, 255, 0, 0]).expect("index");
    let (bytes, _) = encode(&surface, &EncodeOptions::default()).expect("encode");
    let (back, _) = decode(&bytes).expect("decode");
    assert_eq!(back.rgb8_pixels().unwrap(), surface.rgb8_pixels().unwrap());
}

#[test]
fn encode_reports_layout_and_metadata_losses() {
    let gray = Surface::from_gray8(2, 1, vec![4, 8]).expect("gray8");
    let (bytes, loss) = encode(&gray, &EncodeOptions::default()).expect("encode gray");
    assert!(loss.is_faithful(), "{loss}");
    let (back, _) = decode(&bytes).expect("decode gray");
    assert_eq!(back.color_type, ColorType::Rgb8);
    assert_eq!(back.rgb8_pixels().unwrap(), &[4, 4, 4, 8, 8, 8]);

    let gray_alpha = Surface::from_gray_alpha8(2, 1, vec![5, 200, 6, 100]).expect("gray alpha");
    let (bytes, loss) = encode(&gray_alpha, &EncodeOptions::default()).expect("encode gray alpha");
    assert!(loss.is_faithful(), "{loss}");
    let (back, _) = decode(&bytes).expect("decode gray alpha");
    assert_eq!(back.color_type, ColorType::Rgba8);
    assert_eq!(back.rgba8_pixels().unwrap(), &[5, 5, 5, 200, 6, 6, 6, 100]);

    let rgb16 = Surface::from_rgb16(
        2,
        1,
        vec![
            0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xff, 0x00, 0x80, 0x00, 0x11, 0x22,
        ],
    )
    .expect("rgb16");
    let (bytes, loss) = encode(&rgb16, &EncodeOptions::default()).expect("encode rgb16");
    assert!(has_loss(&loss, BIT_DEPTH_REDUCED), "{loss}");
    let (back, _) = decode(&bytes).expect("decode rgb16");
    assert_eq!(
        back.rgb8_pixels().unwrap(),
        &[0x12, 0x56, 0x9a, 0xff, 0x80, 0x11]
    );

    let cmyk = Surface::from_cmyk8(2, 1, vec![0, 0, 0, 0, 255, 0, 0, 0]).expect("cmyk");
    let (bytes, loss) = encode(&cmyk, &EncodeOptions::default()).expect("encode cmyk");
    assert!(has_loss(&loss, COLORSPACE_CONVERTED), "{loss}");
    let (back, _) = decode(&bytes).expect("decode cmyk");
    assert_eq!(back.rgb8_pixels().unwrap(), &[255, 255, 255, 0, 255, 255]);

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
            alpha: 0,
        },
    ];
    let indexed = Surface::from_indexed8(2, 1, vec![0, 1], palette).expect("indexed");
    let (bytes, loss) = encode(&indexed, &EncodeOptions::default()).expect("encode indexed");
    assert!(loss.is_faithful(), "{loss}");
    let (back, _) = decode(&bytes).expect("decode indexed");
    assert_eq!(back.color_type, ColorType::Rgba8);
    assert_eq!(
        back.rgba8_pixels().unwrap(),
        &[255, 0, 0, 255, 0, 255, 0, 0]
    );

    let with_icc = Surface::from_rgb8(2, 2, vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12])
        .expect("rgb")
        .with_icc_profile(IccProfile::new(vec![1, 2, 3]));
    let (_, loss) = encode(&with_icc, &EncodeOptions::default()).expect("encode icc");
    assert!(has_loss(&loss, METADATA_DROPPED), "{loss}");
}

#[test]
fn encode_is_deterministic() {
    let surface = Surface::from_rgba8(
        7,
        5,
        (0..35)
            .flat_map(|i| [i as u8, (i * 3) as u8, (i * 7) as u8, 255])
            .collect(),
    )
    .expect("rgba8");
    let first = encode(&surface, &EncodeOptions::default()).expect("encode");
    let second = encode(&surface, &EncodeOptions::default()).expect("encode");
    assert_eq!(first.0, second.0);
}

#[test]
fn truncation_and_hostile_inputs_are_rejected() {
    assert!(matches!(decode(&[]), Err(Error::Format(_))));
    assert!(matches!(decode(b"qoif"), Err(Error::Format(_))));
    assert!(matches!(
        decode(b"not a qoi file at all"),
        Err(Error::Format(_))
    ));

    // Bad channel count and colour space flag.
    let mut bad_channels = qoi_header(1, 1, 2, 0);
    bad_channels.extend_from_slice(&end_marker());
    assert!(matches!(decode(&bad_channels), Err(Error::Format(_))));
    let mut bad_space = qoi_header(1, 1, 3, 2);
    bad_space.extend_from_slice(&end_marker());
    assert!(matches!(decode(&bad_space), Err(Error::Format(_))));

    // Zero or oversized dimensions are refused before allocating.
    let zero = qoi_header(0, 1, 3, 0);
    assert!(matches!(decode(&zero), Err(Error::Format(_))));
    let huge = qoi_header(20_000, 20_000, 3, 0);
    assert!(matches!(decode(&huge), Err(Error::LimitsExceeded(_))));

    // A run overruns the declared image.
    let mut overrun = qoi_header(2, 1, 3, 0);
    overrun.extend_from_slice(&[0xfe, 5, 5, 5]);
    overrun.push(0xc0 | (2 - 1));
    overrun.push(0xc0);
    overrun.extend_from_slice(&end_marker());
    assert!(matches!(decode(&overrun), Err(Error::Format(_))));

    // Truncated stream before all pixels are produced.
    let surface = Surface::from_rgba8(
        8,
        4,
        (0..32)
            .flat_map(|i| [i as u8, i as u8, i as u8, 255])
            .collect(),
    )
    .expect("rgba8");
    let (bytes, _) = encode(&surface, &EncodeOptions::default()).expect("encode");
    for cut in 0..bytes.len() - 8 {
        // The 14-byte header and full chunk stream are required; the end
        // marker alone may be cut because decoders need not require it, so
        // test every cut before the last 8 bytes.
        assert!(decode(&bytes[..cut]).is_err(), "truncated at {cut}");
    }

    let wide = Surface::from_rgba8(20_000, 1, vec![0; 80_000]).expect("wide surface");
    assert!(matches!(
        encode(&wide, &EncodeOptions::default()),
        Err(Error::LimitsExceeded(_))
    ));
}

#[test]
fn qoi_model_projects_to_and_from_a_surface() {
    let surface = Surface::from_rgb8(4, 3, (0..36).map(|i| i as u8).collect()).expect("rgb8");
    let model = Qoi::from_surface(&surface).expect("from_surface");
    assert_eq!((model.width, model.height), (4, 3));
    assert_eq!(model.color_type, ColorType::Rgb8);
    let back = model.to_surface().expect("to_surface");
    assert_eq!(back.rgb8_pixels().unwrap(), surface.rgb8_pixels().unwrap());

    let rgba = Surface::from_rgba8(3, 2, (0..24).map(|i| i as u8).collect()).expect("rgba8");
    let model = Qoi::from_surface(&rgba).expect("from_surface rgba");
    assert_eq!(model.color_type, ColorType::Rgba8);
    assert_eq!(
        model.to_surface().expect("surface").rgba8_pixels().unwrap(),
        rgba.rgba8_pixels().unwrap()
    );
}

#[test]
fn format_constants_and_caps_are_exposed() {
    assert_eq!(eikopixel_qoi::FORMAT_NAME, "QOI");
    assert_eq!(eikopixel_qoi::FORMAT_MIME_TYPE, "image/qoi");
    assert_eq!(eikopixel_qoi::FORMAT_EXTENSIONS, &["qoi"]);
    let caps = eikopixel_qoi::caps();
    assert!(caps.read && caps.write);
    assert!(caps.alpha);
    assert!(!caps.lossy);
    assert_eq!(caps.color_types, &[ColorType::Rgb8, ColorType::Rgba8]);
    let rgb16 = Surface::from_rgb16(1, 1, vec![0, 1, 2, 3, 4, 5]).expect("rgb16");
    let report = eikopixel_qoi::fidelity_warnings(&rgb16);
    assert!(has_loss(&report, BIT_DEPTH_REDUCED), "{report}");
}
