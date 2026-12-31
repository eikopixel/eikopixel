//! Codec tests for the GIF crate over real encoded bytes and generated
//! surfaces.

use eikopixel::{ColorType, FromSurface, IccProfile, Surface, ToSurface};
use eikopixel_gif::loss::{
    has_loss, ALPHA_BINARIZED, ANIMATION_FIRST_FRAME_ONLY, BIT_DEPTH_REDUCED, METADATA_DROPPED,
    PALETTE_QUANTISATION,
};
use eikopixel_gif::{decode, encode, EncodeOptions, Gif};

fn solid_rgba8(width: u32, height: u32, color: [u8; 4]) -> Surface {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..width * height {
        pixels.extend_from_slice(&color);
    }
    Surface::from_rgba8(width, height, pixels).expect("rgba8")
}

fn quadrants_rgba8() -> Surface {
    let colors = [
        [255u8, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [255, 255, 255, 255],
    ];
    let (width, height) = (8u32, 8u32);
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let color = colors[((y >= height / 2) as usize) * 2 + (x >= width / 2) as usize];
            pixels.extend_from_slice(&color);
        }
    }
    Surface::from_rgba8(width, height, pixels).expect("rgba8")
}

fn gradient_rgb8(width: u32, height: u32) -> Surface {
    let mut pixels = Vec::with_capacity((width * height * 3) as usize);
    for y in 0..height {
        for x in 0..width {
            let r = (x * 255 / (width - 1).max(1)) as u8;
            let g = (y * 255 / (height - 1).max(1)) as u8;
            let b = 255u8.saturating_sub(r / 2 + g / 3);
            pixels.extend_from_slice(&[r, g, b]);
        }
    }
    Surface::from_rgb8(width, height, pixels).expect("rgb8")
}

fn animated_gif(width: u16, height: u16) -> Vec<u8> {
    let palette = [255u8, 0, 0, 0, 255, 0];
    let count = usize::from(width) * usize::from(height);
    let mut out = Vec::new();
    let mut encoder = gif::Encoder::new(&mut out, width, height, &palette).expect("encoder");
    let first = gif::Frame::from_indexed_pixels(width, height, vec![0u8; count], None);
    let second = gif::Frame::from_indexed_pixels(width, height, vec![1u8; count], None);
    encoder.write_frame(&first).expect("first frame");
    encoder.write_frame(&second).expect("second frame");
    encoder.into_inner().expect("trailer");
    out
}

#[test]
fn exact_palette_round_trip_for_rgba8_surfaces() {
    for surface in [solid_rgba8(4, 4, [9, 8, 7, 255]), quadrants_rgba8()] {
        let (bytes, encode_loss) = encode(&surface, &EncodeOptions::default()).expect("encode");
        assert!(encode_loss.is_faithful(), "encode reported {encode_loss}");
        let (decoded, decode_loss) = decode(&bytes).expect("decode");
        assert!(decode_loss.is_faithful(), "decode reported {decode_loss}");
        assert_eq!(decoded.color_type, ColorType::Rgba8);
        assert_eq!(decoded.width, surface.width);
        assert_eq!(decoded.height, surface.height);
        assert_eq!(
            decoded.rgba8_pixels().unwrap(),
            surface.rgba8_pixels().unwrap()
        );
    }
}

#[test]
fn rgb8_surface_round_trips_to_opaque_rgba8() {
    let mut pixels = Vec::new();
    for y in 0..4u8 {
        for x in 0..4u8 {
            pixels.extend_from_slice(&[x * 60, y * 60, 100]);
        }
    }
    let surface = Surface::from_rgb8(4, 4, pixels).expect("rgb8");
    let (bytes, encode_loss) = encode(&surface, &EncodeOptions::default()).expect("encode");
    assert!(encode_loss.is_faithful());
    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert!(decode_loss.is_faithful());
    assert_eq!(decoded.color_type, ColorType::Rgba8);
    let expected: Vec<u8> = surface
        .rgb8_pixels()
        .unwrap()
        .chunks_exact(3)
        .flat_map(|pixel| [pixel[0], pixel[1], pixel[2], 255])
        .collect();
    assert_eq!(decoded.rgba8_pixels().unwrap(), expected);
}

#[test]
fn palette_quantisation_is_reported_for_more_than_256_colours() {
    let surface = gradient_rgb8(32, 16);
    let (bytes, encode_loss) = encode(&surface, &EncodeOptions::default()).expect("encode");
    assert!(
        has_loss(&encode_loss, PALETTE_QUANTISATION),
        "expected palette quantisation loss, got {encode_loss}"
    );
    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert!(decode_loss.is_faithful());
    assert_eq!(decoded.color_type, ColorType::Rgba8);
    let source = surface.rgb8_pixels().unwrap();
    let target = decoded.rgba8_pixels().unwrap();
    let mut total = 0u64;
    let mut max = 0u8;
    let mut samples = 0u64;
    for (s, t) in source.chunks_exact(3).zip(target.chunks_exact(4)) {
        for channel in 0..3 {
            let diff = s[channel].abs_diff(t[channel]);
            total += u64::from(diff);
            max = max.max(diff);
            samples += 1;
        }
    }
    let mean = total as f64 / samples as f64;
    assert!(mean < 24.0, "quantised mean channel error was {mean}");
    assert!(max <= 96, "quantised max channel error was {max}");
    assert!(target.chunks_exact(4).all(|pixel| pixel[3] == 255));
}

#[test]
fn transparency_round_trips_and_semi_transparency_is_binarised() {
    let mut pixels = Vec::new();
    for y in 0..4u8 {
        for x in 0..4u8 {
            if (x + y) % 2 == 0 {
                pixels.extend_from_slice(&[10, 20, 30, 255]);
            } else {
                pixels.extend_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
    let binary = Surface::from_rgba8(4, 4, pixels).expect("rgba8");
    let (bytes, encode_loss) = encode(&binary, &EncodeOptions::default()).expect("encode");
    assert!(encode_loss.is_faithful(), "encode reported {encode_loss}");
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(
        decoded.rgba8_pixels().unwrap(),
        binary.rgba8_pixels().unwrap()
    );

    let mut semi = Vec::new();
    for _ in 0..16 {
        semi.extend_from_slice(&[40, 50, 60, 128]);
    }
    let semi_surface = Surface::from_rgba8(4, 4, semi).expect("rgba8");
    let (bytes, encode_loss) = encode(&semi_surface, &EncodeOptions::default()).expect("encode");
    assert!(has_loss(&encode_loss, ALPHA_BINARIZED), "{encode_loss}");
    assert!(
        !has_loss(&encode_loss, PALETTE_QUANTISATION),
        "one colour must not be quantised: {encode_loss}"
    );
    let (decoded, _) = decode(&bytes).expect("decode");
    assert!(decoded
        .rgba8_pixels()
        .unwrap()
        .chunks_exact(4)
        .all(|pixel| pixel[3] == 255));
}

#[test]
fn animated_gif_decodes_first_frame_and_reports_loss() {
    let bytes = animated_gif(4, 4);
    let (decoded, loss) = decode(&bytes).expect("decode animated GIF");
    assert!(has_loss(&loss, ANIMATION_FIRST_FRAME_ONLY), "{loss}");
    assert_eq!(decoded.color_type, ColorType::Rgba8);
    assert_eq!((decoded.width, decoded.height), (4, 4));
    for pixel in decoded.rgba8_pixels().unwrap().chunks_exact(4) {
        assert_eq!(pixel, &[255, 0, 0, 255]);
    }
}

#[test]
fn sixteen_bit_and_icc_metadata_losses_are_reported() {
    let gray16 = Surface::from_gray16(2, 1, vec![0x12, 0x34, 0xab, 0xcd]).expect("gray16");
    let (bytes, loss) = encode(&gray16, &EncodeOptions::default()).expect("encode");
    assert!(has_loss(&loss, BIT_DEPTH_REDUCED));
    let (decoded, _) = decode(&bytes).expect("decode");
    for (pixel, value) in decoded
        .rgba8_pixels()
        .unwrap()
        .chunks_exact(4)
        .zip([0x12u8, 0xab])
    {
        assert_eq!(pixel, &[value, value, value, 255]);
    }

    let with_icc =
        solid_rgba8(2, 2, [1, 2, 3, 255]).with_icc_profile(IccProfile::new(vec![1, 2, 3]));
    let (_, loss) = encode(&with_icc, &EncodeOptions::default()).expect("encode");
    assert!(has_loss(&loss, METADATA_DROPPED), "{loss}");
}

#[test]
fn encode_is_deterministic() {
    let exact = quadrants_rgba8();
    let first = encode(&exact, &EncodeOptions::default()).expect("encode");
    let second = encode(&exact, &EncodeOptions::default()).expect("encode");
    assert_eq!(first.0, second.0);

    let quantised = gradient_rgb8(32, 16);
    let first = encode(&quantised, &EncodeOptions::default()).expect("encode");
    let second = encode(&quantised, &EncodeOptions::default()).expect("encode");
    assert_eq!(first.0, second.0);
    assert!(has_loss(&first.1, PALETTE_QUANTISATION));
}

#[test]
fn invalid_input_and_options_are_rejected() {
    assert!(matches!(decode(&[]), Err(eikopixel_gif::Error::Format(_))));
    assert!(matches!(
        decode(b"GIF89a"),
        Err(eikopixel_gif::Error::Format(_))
    ));
    assert!(matches!(
        decode(b"not a gif"),
        Err(eikopixel_gif::Error::Format(_))
    ));
    let surface = quadrants_rgba8();
    let (bytes, _) = encode(&surface, &EncodeOptions::default()).expect("encode");
    assert!(decode(&bytes[..bytes.len() / 2]).is_err());

    assert!(matches!(
        encode(
            &surface,
            &EncodeOptions {
                speed: 0,
                alpha_threshold: 128
            }
        ),
        Err(eikopixel_gif::Error::Encode(_))
    ));
    assert!(matches!(
        encode(
            &surface,
            &EncodeOptions {
                speed: 31,
                alpha_threshold: 128
            }
        ),
        Err(eikopixel_gif::Error::Encode(_))
    ));
    assert!(matches!(
        encode(
            &surface,
            &EncodeOptions {
                speed: 10,
                alpha_threshold: 0
            }
        ),
        Err(eikopixel_gif::Error::Encode(_))
    ));
    let too_wide = Surface::from_rgb8(20_000, 1, vec![0; 60_000]).expect("wide surface");
    assert!(matches!(
        encode(&too_wide, &EncodeOptions::default()),
        Err(eikopixel_gif::Error::LimitsExceeded(_))
    ));
}

#[test]
fn gif_model_projects_to_and_from_a_surface() {
    let surface = quadrants_rgba8();
    let model = Gif::from_surface(&surface).expect("from_surface");
    assert_eq!((model.width, model.height), (8, 8));
    assert!(model.loss.is_faithful());
    let back = model.to_surface().expect("to_surface");
    assert_eq!(back.color_type, ColorType::Rgba8);
    assert_eq!(
        back.rgba8_pixels().unwrap(),
        surface.rgba8_pixels().unwrap()
    );
}
