//! Codec tests for the WebP crate over real encoded bytes and generated
//! surfaces.

use eikopixel::{ColorType, FromSurface, IccProfile, Surface, ToSurface};
use eikopixel_webp::loss::{
    has_loss, ANIMATION_FIRST_FRAME_ONLY, BIT_DEPTH_REDUCED, LOSSY_COMPRESSION,
};
use eikopixel_webp::{decode, encode, EncodeOptions, Webp};

fn solid_rgb8(width: u32, height: u32, color: [u8; 3]) -> Surface {
    let mut pixels = Vec::with_capacity((width * height * 3) as usize);
    for _ in 0..width * height {
        pixels.extend_from_slice(&color);
    }
    Surface::from_rgb8(width, height, pixels).expect("rgb8")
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
    Surface::from_rgb8(width, height, pixels).expect("rgb8")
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
    Surface::from_rgb8(width, height, pixels).expect("rgb8")
}

fn gradient_rgba8(width: u32, height: u32) -> Surface {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let r = (x * 255 / (width - 1).max(1)) as u8;
            let g = (y * 255 / (height - 1).max(1)) as u8;
            let b = ((x + y) * 255 / (width + height - 2).max(1)) as u8;
            let a = ((x * 255 / (width - 1).max(1)) + 64).min(255) as u8;
            pixels.extend_from_slice(&[r, g, b, a]);
        }
    }
    Surface::from_rgba8(width, height, pixels).expect("rgba8")
}

fn max_diff(a: &[u8], b: &[u8]) -> u8 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(left, right)| left.abs_diff(*right))
        .max()
        .unwrap_or(0)
}

fn chunk(fourcc: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + data.len() + (data.len() & 1));
    out.extend_from_slice(fourcc);
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    if data.len() % 2 == 1 {
        out.push(0);
    }
    out
}

/// Wrap a static lossless VP8L stream into a one-frame animated WebP
/// container so the animated-decode path can be exercised.
fn animated_webp_wrapping(static_webp: &[u8], width: u32, height: u32) -> Vec<u8> {
    assert_eq!(&static_webp[12..16], b"VP8L");
    let chunk_size = u32::from_le_bytes([
        static_webp[16],
        static_webp[17],
        static_webp[18],
        static_webp[19],
    ]) as usize;
    let vp8l_payload = &static_webp[20..20 + chunk_size];
    let vp8l_chunk = chunk(b"VP8L", vp8l_payload);

    let mut vp8x = vec![0x02u8]; // animation flag
    vp8x.extend_from_slice(&[0, 0, 0]);
    vp8x.extend_from_slice(&(width - 1).to_le_bytes()[..3]);
    vp8x.extend_from_slice(&(height - 1).to_le_bytes()[..3]);

    let mut anim = vec![0u8; 4]; // background colour
    anim.extend_from_slice(&0u16.to_le_bytes()); // loop forever

    let mut anmf = Vec::new();
    anmf.extend_from_slice(&[0, 0, 0]); // frame x / 2
    anmf.extend_from_slice(&[0, 0, 0]); // frame y / 2
    anmf.extend_from_slice(&(width - 1).to_le_bytes()[..3]);
    anmf.extend_from_slice(&(height - 1).to_le_bytes()[..3]);
    anmf.extend_from_slice(&[10, 0, 0]); // duration
    anmf.push(0); // flags
    anmf.extend_from_slice(&vp8l_chunk);

    let mut body = Vec::new();
    body.extend_from_slice(b"WEBP");
    body.extend_from_slice(&chunk(b"VP8X", &vp8x));
    body.extend_from_slice(&chunk(b"ANIM", &anim));
    body.extend_from_slice(&chunk(b"ANMF", &anmf));

    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

#[test]
fn lossless_round_trip_is_exact_for_rgb_and_rgba() {
    let lossless = EncodeOptions::default();
    assert!(!lossless.lossy);

    for surface in [
        solid_rgb8(8, 8, [12, 34, 56]),
        quadrants_rgb8(),
        gradient_rgb8(32, 16),
    ] {
        let (bytes, encode_loss) = encode(&surface, &lossless).expect("encode");
        assert!(
            encode_loss.is_faithful(),
            "lossless encode reported {encode_loss}"
        );
        let (decoded, decode_loss) = decode(&bytes).expect("decode");
        assert!(
            decode_loss.is_faithful(),
            "lossless decode reported {decode_loss}"
        );
        assert_eq!(decoded.color_type, ColorType::Rgb8);
        assert_eq!(decoded.width, surface.width);
        assert_eq!(decoded.height, surface.height);
        assert_eq!(
            decoded.rgb8_pixels().unwrap(),
            surface.rgb8_pixels().unwrap()
        );
    }

    let rgba = gradient_rgba8(24, 16);
    let (bytes, encode_loss) = encode(&rgba, &lossless).expect("encode");
    assert!(
        encode_loss.is_faithful(),
        "lossless encode reported {encode_loss}"
    );
    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert!(decode_loss.is_faithful());
    assert_eq!(decoded.color_type, ColorType::Rgba8);
    assert_eq!(
        decoded.rgba8_pixels().unwrap(),
        rgba.rgba8_pixels().unwrap()
    );
}

#[test]
fn lossy_round_trip_is_within_tolerance_and_reports_loss() {
    let surface = gradient_rgb8(32, 24);
    let options = EncodeOptions {
        lossy: true,
        quality: 90,
        ..EncodeOptions::default()
    };
    let (bytes, encode_loss) = encode(&surface, &options).expect("encode");
    assert!(has_loss(&encode_loss, LOSSY_COMPRESSION));
    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert!(has_loss(&decode_loss, LOSSY_COMPRESSION));
    assert_eq!(decoded.color_type, ColorType::Rgb8);
    let diff = max_diff(
        surface.rgb8_pixels().unwrap(),
        decoded.rgb8_pixels().unwrap(),
    );
    assert!(diff <= 40, "lossy quality 90 max channel diff was {diff}");
}

#[test]
fn lossy_with_alpha_preserves_alpha_channel() {
    let surface = gradient_rgba8(24, 16);
    let options = EncodeOptions {
        lossy: true,
        quality: 85,
        ..EncodeOptions::default()
    };
    let (bytes, encode_loss) = encode(&surface, &options).expect("encode");
    assert!(has_loss(&encode_loss, LOSSY_COMPRESSION));
    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert!(has_loss(&decode_loss, LOSSY_COMPRESSION));
    assert_eq!(decoded.color_type, ColorType::Rgba8);
    let source = surface.rgba8_pixels().unwrap();
    let target = decoded.rgba8_pixels().unwrap();
    for (s, t) in source.chunks_exact(4).zip(target.chunks_exact(4)) {
        assert_eq!(s[3], t[3], "alpha channel must survive lossy WebP");
    }
    let rgb_diff = max_diff(
        &source
            .chunks_exact(4)
            .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
            .collect::<Vec<_>>(),
        &target
            .chunks_exact(4)
            .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
            .collect::<Vec<_>>(),
    );
    assert!(rgb_diff <= 40, "lossy RGBA max channel diff was {rgb_diff}");
}

#[test]
fn gray_and_gray_alpha_lossless_round_trip() {
    let gray = Surface::from_gray8(8, 8, (0..64u8).collect()).expect("gray8");
    let (bytes, loss) = encode(&gray, &EncodeOptions::default()).expect("encode");
    assert!(loss.is_faithful());
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgb8);
    for (pixel, value) in decoded.rgb8_pixels().unwrap().chunks_exact(3).zip(0..64u8) {
        assert_eq!(pixel, &[value, value, value]);
    }

    let pixels: Vec<u8> = (0..64u8).flat_map(|value| [value, 255 - value]).collect();
    let gray_alpha = Surface::from_gray_alpha8(8, 8, pixels).expect("gray alpha");
    let (bytes, loss) = encode(&gray_alpha, &EncodeOptions::default()).expect("encode");
    assert!(loss.is_faithful());
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgba8);
    for (pixel, (value, alpha)) in decoded
        .rgba8_pixels()
        .unwrap()
        .chunks_exact(4)
        .zip((0..64u8).map(|value| (value, 255 - value)))
    {
        assert_eq!(pixel, &[value, value, value, alpha]);
    }
}

#[test]
fn indexed_and_16_bit_surfaces_are_reported() {
    let palette = vec![
        eikopixel::PaletteEntry {
            red: 255,
            green: 0,
            blue: 0,
            alpha: 255,
        },
        eikopixel::PaletteEntry {
            red: 0,
            green: 255,
            blue: 0,
            alpha: 255,
        },
    ];
    let indexed = Surface::from_indexed8(2, 1, vec![0, 1], palette).expect("indexed");
    let (bytes, loss) = encode(&indexed, &EncodeOptions::default()).expect("encode");
    assert!(loss.is_faithful());
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(decoded.rgb8_pixels().unwrap(), &[255, 0, 0, 0, 255, 0]);

    let gray16 = Surface::from_gray16(2, 1, vec![0x12, 0x34, 0xab, 0xcd]).expect("gray16");
    let (bytes, loss) = encode(&gray16, &EncodeOptions::default()).expect("encode");
    assert!(has_loss(&loss, BIT_DEPTH_REDUCED));
    let (decoded, _) = decode(&bytes).expect("decode");
    for (pixel, value) in decoded
        .rgb8_pixels()
        .unwrap()
        .chunks_exact(3)
        .zip([0x12u8, 0xab])
    {
        assert_eq!(pixel, &[value, value, value]);
    }
}

#[test]
fn icc_profile_round_trips() {
    let profile: Vec<u8> = (0..=127u8).collect();
    let surface = solid_rgb8(8, 8, [4, 5, 6]).with_icc_profile(IccProfile::new(profile.clone()));
    let (bytes, loss) = encode(&surface, &EncodeOptions::default()).expect("encode");
    assert!(loss.is_faithful());
    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert!(decode_loss.is_faithful());
    assert_eq!(
        decoded.icc_profile.map(|profile| profile.data),
        Some(profile)
    );
}

#[test]
fn animated_webp_decodes_first_frame_and_reports_loss() {
    let first = solid_rgb8(8, 8, [200, 100, 50]);
    let (static_bytes, _) = encode(&first, &EncodeOptions::default()).expect("encode");
    let animated = animated_webp_wrapping(&static_bytes, 8, 8);
    let (decoded, loss) = decode(&animated).expect("decode animated WebP");
    assert!(has_loss(&loss, ANIMATION_FIRST_FRAME_ONLY), "{loss}");
    assert_eq!(decoded.color_type, ColorType::Rgb8);
    assert_eq!(decoded.rgb8_pixels().unwrap(), first.rgb8_pixels().unwrap());
}

#[test]
fn encode_is_deterministic() {
    let surface = gradient_rgb8(16, 16);
    let lossless = encode(&surface, &EncodeOptions::default()).expect("encode");
    let lossless_again = encode(&surface, &EncodeOptions::default()).expect("encode");
    assert_eq!(lossless.0, lossless_again.0);

    let lossy_options = EncodeOptions {
        lossy: true,
        quality: 80,
        ..EncodeOptions::default()
    };
    let lossy = encode(&surface, &lossy_options).expect("encode");
    let lossy_again = encode(&surface, &lossy_options).expect("encode");
    assert_eq!(lossy.0, lossy_again.0);
}

#[test]
fn invalid_input_and_options_are_rejected() {
    assert!(matches!(decode(&[]), Err(eikopixel_webp::Error::Format(_))));
    assert!(matches!(
        decode(b"RIFF\0\0\0\0WEBP"),
        Err(eikopixel_webp::Error::Format(_))
    ));
    let surface = solid_rgb8(8, 8, [9, 8, 7]);
    let (bytes, _) = encode(&surface, &EncodeOptions::default()).expect("encode");
    assert!(decode(&bytes[..bytes.len() / 2]).is_err());

    let bad_quality = EncodeOptions {
        lossy: true,
        quality: 101,
        ..EncodeOptions::default()
    };
    assert!(matches!(
        encode(&surface, &bad_quality),
        Err(eikopixel_webp::Error::Encode(_))
    ));
    let too_wide = Surface::from_rgb8(20_000, 1, vec![0; 60_000]).expect("wide surface");
    assert!(matches!(
        encode(&too_wide, &EncodeOptions::default()),
        Err(eikopixel_webp::Error::LimitsExceeded(_))
    ));
}

#[test]
fn webp_model_projects_to_and_from_a_surface() {
    let surface = quadrants_rgb8();
    let model = Webp::from_surface(&surface).expect("from_surface");
    assert_eq!((model.width, model.height), (16, 16));
    assert_eq!(model.color_type, ColorType::Rgb8);
    let back = model.to_surface().expect("to_surface");
    assert_eq!(back.rgb8_pixels().unwrap(), surface.rgb8_pixels().unwrap());
}
