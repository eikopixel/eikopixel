//! Codec tests for the Netpbm crate over real encoded bytes and generated
//! surfaces.
//!
//! Tests marked "ported" are adapted from `craft-image-codecs`
//! (`crates/image-codecs/tests/it/pnm_headers.rs` in craft-libs),
//! Copyright (c) 2026 ArtCraft Team and the craft-libs contributors,
//! licensed MIT OR Apache-2.0. See the repository `NOTICE`.

use eikopixel::{ColorSpace, ColorType, FromSurface, IccProfile, PaletteEntry, Surface, ToSurface};
use eikopixel_pnm::loss::{
    has_loss, BIT_DEPTH_REDUCED, COLORSPACE_CONVERTED, METADATA_DROPPED, NON_FINITE_VALUES,
    PRECISION_REDUCED, RANGE_CLAMPED,
};
use eikopixel_pnm::{decode, encode, EncodeOptions, Error, Pnm, PnmFlavor};

fn opts(flavor: PnmFlavor) -> EncodeOptions {
    EncodeOptions { flavor }
}

fn gradient_gray8(width: u32, height: u32) -> Surface {
    let pixels: Vec<u8> = (0..width * height).map(|i| (i * 17) as u8).collect();
    Surface::from_gray8(width, height, pixels).expect("gray8")
}

fn gradient_rgb8(width: u32, height: u32) -> Surface {
    let mut pixels = Vec::new();
    for y in 0..height {
        for x in 0..width {
            pixels.extend_from_slice(&[(x * 13) as u8, (y * 29) as u8, ((x + y) * 7) as u8]);
        }
    }
    Surface::from_rgb8(width, height, pixels).expect("rgb8")
}

fn gradient_rgba8(width: u32, height: u32) -> Surface {
    let mut pixels = Vec::new();
    for y in 0..height {
        for x in 0..width {
            pixels.extend_from_slice(&[
                (x * 13) as u8,
                (y * 29) as u8,
                ((x + y) * 7) as u8,
                30u8.wrapping_add((x * 50) as u8),
            ]);
        }
    }
    Surface::from_rgba8(width, height, pixels).expect("rgba8")
}

fn gradient_color16() -> Surface {
    let mut pixels = Vec::new();
    for i in 0u16..3 {
        pixels.extend_from_slice(&(i * 1021).to_be_bytes());
        pixels.extend_from_slice(&(i * 2001 + 7).to_be_bytes());
        pixels.extend_from_slice(&(i * 3001 + 9).to_be_bytes());
    }
    Surface::from_rgb16(3, 1, pixels).expect("rgb16")
}

#[test]
fn decode_all_ascii_and_binary_pnm_subtypes() {
    // P1 ASCII PBM: 1 is black, 0 is white.
    let (surface, loss) = decode(b"P1\n3 1\n1 0 1\n").expect("P1");
    assert!(loss.is_faithful());
    assert_eq!(surface.color_type, ColorType::Gray8);
    assert_eq!(surface.gray8_pixels().unwrap(), &[0, 255, 0]);

    // P2 ASCII PGM.
    let (surface, _) = decode(b"P2\n2 1\n100\n0 50\n").expect("P2");
    assert_eq!(surface.color_type, ColorType::Gray8);
    assert_eq!(surface.gray8_pixels().unwrap(), &[0, 128]);

    // P3 ASCII PPM.
    let (surface, _) = decode(b"P3\n2 1\n255\n255 0 0 0 255 0\n").expect("P3");
    assert_eq!(surface.color_type, ColorType::Rgb8);
    assert_eq!(surface.rgb8_pixels().unwrap(), &[255, 0, 0, 0, 255, 0]);

    // P4 binary PBM: 9 pixels padded to two bytes per row.
    let (surface, _) = decode(b"P4\n9 1\n\x80\x00").expect("P4");
    assert_eq!(surface.color_type, ColorType::Gray8);
    assert_eq!(
        surface.gray8_pixels().unwrap(),
        &[0, 255, 255, 255, 255, 255, 255, 255, 255]
    );

    // P5 binary PGM.
    let (surface, _) = decode(b"P5\n2 1\n255\n\x23\x20").expect("P5");
    assert_eq!(surface.gray8_pixels().unwrap(), &[0x23, 0x20]);

    // P6 binary PPM.
    let (surface, _) = decode(b"P6\n1 1\n255\n\x0a\x23\x0d").expect("P6");
    assert_eq!(surface.rgb8_pixels().unwrap(), &[0x0a, 0x23, 0x0d]);

    // Wide P5 is big-endian 16-bit.
    let (surface, _) = decode(b"P5\n2 1\n65535\n\x23\x0a\x20\x0d").expect("P5 wide");
    assert_eq!(surface.color_type, ColorType::Gray16);
    assert_eq!(surface.gray16_pixels().unwrap(), &[0x23, 0x0a, 0x20, 0x0d]);
}

#[test]
fn decode_pam_tuple_types() {
    let (surface, _) = decode(
        b"P7\nWIDTH 2\nHEIGHT 1\nDEPTH 2\nMAXVAL 255\nTUPLTYPE GRAYSCALE_ALPHA\nENDHDR\n\x05\xc8\x06\x64",
    )
    .expect("pam gray+alpha");
    assert_eq!(surface.color_type, ColorType::GrayAlpha8);
    assert_eq!(surface.gray_alpha8_pixels().unwrap(), &[5, 200, 6, 100]);

    let (surface, _) = decode(
        b"P7\nWIDTH 1\nHEIGHT 1\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n\x01\x02\x03\x04",
    )
    .expect("pam rgba");
    assert_eq!(surface.color_type, ColorType::Rgba8);
    assert_eq!(surface.rgba8_pixels().unwrap(), &[1, 2, 3, 4]);

    // CMYK is kept natively as Cmyk8.
    let (surface, loss) = decode(
        b"P7\nWIDTH 1\nHEIGHT 1\nDEPTH 4\nMAXVAL 255\nTUPLTYPE CMYK\nENDHDR\n\x00\xff\x00\x00",
    )
    .expect("pam cmyk");
    assert!(loss.is_faithful());
    assert_eq!(surface.color_type, ColorType::Cmyk8);
    assert_eq!(surface.color_space, ColorSpace::Cmyk);
    assert_eq!(surface.cmyk8_pixels().unwrap(), &[0, 255, 0, 0]);

    // CMYK_ALPHA converts to RGBA-8 with a reported colour-space loss.
    let (surface, loss) = decode(
        b"P7\nWIDTH 1\nHEIGHT 1\nDEPTH 5\nMAXVAL 255\nTUPLTYPE CMYK_ALPHA\nENDHDR\n\x00\xff\x00\x00\x80",
    )
    .expect("pam cmyk alpha");
    assert!(has_loss(&loss, COLORSPACE_CONVERTED), "{loss}");
    assert_eq!(surface.color_type, ColorType::Rgba8);
    assert_eq!(surface.rgba8_pixels().unwrap(), &[255, 0, 255, 128]);

    // 16-bit CMYK is reduced to 8-bit Cmyk8 with a reported loss.
    let (surface, loss) = decode(
        b"P7\nWIDTH 1\nHEIGHT 1\nDEPTH 4\nMAXVAL 65535\nTUPLTYPE CMYK\nENDHDR\n\x00\x00\xff\xff\x00\x00\x00\x00",
    )
    .expect("pam cmyk 16");
    assert!(has_loss(&loss, BIT_DEPTH_REDUCED), "{loss}");
    assert_eq!(surface.color_type, ColorType::Cmyk8);
    assert_eq!(surface.cmyk8_pixels().unwrap(), &[0, 255, 0, 0]);
}

#[test]
fn decode_pfm_float_gray_and_colour() {
    // Pf little-endian, 2x1: values 0.5 and 1.0.
    let mut bytes = b"Pf\n2 1\n-1.0\n".to_vec();
    for v in [0.5f32, 1.0f32] {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    let (surface, loss) = decode(&bytes).expect("Pf");
    assert!(has_loss(&loss, PRECISION_REDUCED), "{loss}");
    assert_eq!(surface.color_type, ColorType::Gray16);
    assert_eq!(surface.gray16_pixels().unwrap(), &[0x80, 0x00, 0xff, 0xff]);

    // PF big-endian, 1x2: the first stored row is the bottom row.
    let mut bytes = b"PF\n1 2\n1.0\n".to_vec();
    // bottom row: black; top row: red.
    for v in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0] {
        bytes.extend_from_slice(&v.to_be_bytes());
    }
    let (surface, _) = decode(&bytes).expect("PF");
    assert_eq!(surface.color_type, ColorType::Rgb16);
    assert_eq!(
        surface.rgb16_pixels().unwrap(),
        &[0xff, 0xff, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    );

    // Out-of-range and non-finite samples are clamped/zeroed and reported.
    let mut bytes = b"Pf\n2 1\n-1.0\n".to_vec();
    bytes.extend_from_slice(&(-1.0f32).to_le_bytes());
    bytes.extend_from_slice(&f32::NAN.to_le_bytes());
    let (surface, loss) = decode(&bytes).expect("clamped Pf");
    assert!(has_loss(&loss, RANGE_CLAMPED), "{loss}");
    assert!(has_loss(&loss, NON_FINITE_VALUES), "{loss}");
    assert_eq!(surface.gray16_pixels().unwrap(), &[0, 0, 0, 0]);
}

#[test]
fn encode_default_round_trips_all_native_layouts() {
    let rgb16 = gradient_color16();
    let gray16 = Surface::from_gray16(2, 1, vec![0, 1, 0xff, 0xff]).expect("gray16");
    let gray_alpha16 =
        Surface::from_gray_alpha16(2, 1, vec![0, 1, 2, 3, 0xff, 0xfe, 0xfd, 0xfc]).expect("ga16");
    let rgba16 = Surface::from_rgba16(
        1,
        2,
        vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    )
    .expect("rgba16");
    let cmyk = Surface::from_cmyk8(2, 1, vec![1, 2, 3, 4, 200, 100, 50, 0]).expect("cmyk");
    let surfaces = vec![
        gradient_gray8(5, 3),
        Surface::from_gray_alpha8(2, 1, vec![5, 200, 6, 100]).expect("ga8"),
        gradient_rgb8(5, 3),
        gradient_rgba8(5, 3),
        gray16,
        gray_alpha16,
        rgb16,
        rgba16,
        cmyk,
    ];
    for surface in surfaces {
        let (bytes, loss) = encode(&surface, &EncodeOptions::default()).expect("encode");
        assert!(loss.is_faithful(), "encode reported {loss}");
        let (back, loss) = decode(&bytes).expect("decode");
        assert!(loss.is_faithful(), "decode reported {loss}");
        assert_eq!(back.color_type, surface.color_type);
        assert_eq!(
            back.pixels_as(surface.color_type).unwrap(),
            surface.pixels_as(surface.color_type).unwrap()
        );
    }
}

#[test]
fn encode_ascii_and_pfm_flavors() {
    let gray = Surface::from_gray8(2, 1, vec![0, 255]).expect("gray8");
    let (bytes, loss) = encode(&gray, &opts(PnmFlavor::Ascii)).expect("ascii gray");
    assert!(loss.is_faithful());
    assert_eq!(bytes, b"P2\n2 1\n255\n0 255\n");
    let (back, _) = decode(&bytes).expect("decode P2");
    assert_eq!(back.gray8_pixels().unwrap(), &[0, 255]);

    let rgb = Surface::from_rgb8(1, 1, vec![1, 2, 3]).expect("rgb8");
    let (bytes, _) = encode(&rgb, &opts(PnmFlavor::Ascii)).expect("ascii rgb");
    assert_eq!(bytes, b"P3\n1 1\n255\n1 2 3\n");
    let (back, _) = decode(&bytes).expect("decode P3");
    assert_eq!(back.rgb8_pixels().unwrap(), &[1, 2, 3]);

    // PAM has no ASCII form, so alpha layouts stay PAM.
    let rgba = Surface::from_rgba8(1, 1, vec![1, 2, 3, 4]).expect("rgba8");
    let (bytes, _) = encode(&rgba, &opts(PnmFlavor::Ascii)).expect("ascii rgba");
    assert!(bytes.starts_with(b"P7\n"));
    let (back, _) = decode(&bytes).expect("decode PAM");
    assert_eq!(back.rgba8_pixels().unwrap(), &[1, 2, 3, 4]);

    // PFM stores normalized little-endian floats bottom-up.
    let mut pixels = Vec::new();
    for i in 0u16..3 {
        pixels.extend_from_slice(&i.to_be_bytes());
    }
    let pfm_source = Surface::from_gray16(3, 1, pixels).expect("gray16");
    let (bytes, loss) = encode(&pfm_source, &opts(PnmFlavor::Float)).expect("pfm");
    assert!(loss.is_faithful());
    assert!(bytes.starts_with(b"Pf\n3 1\n-1.0\n"));
    let (back, loss) = decode(&bytes).expect("decode Pf");
    assert!(has_loss(&loss, PRECISION_REDUCED), "{loss}");
    assert_eq!(back.color_type, ColorType::Gray16);
    assert_eq!(back.gray16_pixels().unwrap(), &[0, 0, 0, 1, 0, 2]);

    // Alpha surfaces cannot be PFM.
    let error = encode(&rgba, &opts(PnmFlavor::Float)).expect_err("no PFM for RGBA");
    assert!(matches!(error, Error::InvalidSurface(_)));
}

#[test]
fn indexed_and_metadata_losses_are_reported() {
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
            alpha: 255,
        },
    ];
    let indexed = Surface::from_indexed8(2, 1, vec![0, 1], palette).expect("indexed");
    let (bytes, loss) = encode(&indexed, &EncodeOptions::default()).expect("encode indexed");
    assert!(loss.is_faithful(), "{loss}");
    let (back, _) = decode(&bytes).expect("decode indexed");
    assert_eq!(back.color_type, ColorType::Rgb8);
    assert_eq!(back.rgb8_pixels().unwrap(), &[255, 0, 0, 0, 0, 255]);

    let with_icc = gradient_rgb8(2, 2).with_icc_profile(IccProfile::new(vec![1, 2, 3, 4]));
    let (_, loss) = encode(&with_icc, &EncodeOptions::default()).expect("encode icc");
    assert!(has_loss(&loss, METADATA_DROPPED), "{loss}");
}

#[test]
fn truncation_and_hostile_headers_are_rejected() {
    assert!(matches!(decode(&[]), Err(Error::Format(_))));
    assert!(matches!(decode(b"P"), Err(Error::Format(_))));
    assert!(matches!(decode(b"P9\n1 1\n"), Err(Error::Format(_))));
    assert!(matches!(decode(b"P5\n"), Err(Error::Format(_))));
    assert!(matches!(decode(b"P5\n1"), Err(Error::Format(_))));
    assert!(matches!(decode(b"P5\n1 1\n"), Err(Error::Format(_))));
    assert!(matches!(
        decode(b"P5\n1 1\n70000\n\x00"),
        Err(Error::Format(_))
    ));
    // Dimensions beyond the crate limit are refused before allocating.
    assert!(matches!(
        decode(b"P6\n20000 20000\n255\n"),
        Err(Error::LimitsExceeded(_))
    ));
    // ASCII raster sample above maxval.
    assert!(matches!(
        decode(b"P2\n1 1\n10\n11\n"),
        Err(Error::Format(_))
    ));
    // Bad PBM digit.
    assert!(matches!(decode(b"P1\n1 1\n2\n"), Err(Error::Format(_))));
    // Unknown PAM tuple type.
    assert!(matches!(
        decode(b"P7\nWIDTH 1\nHEIGHT 1\nDEPTH 3\nMAXVAL 255\nTUPLTYPE YCBCR\nENDHDR\n\x00\x00\x00"),
        Err(Error::Unsupported(_))
    ));
    // PFM scale must be finite and nonzero.
    let mut pfm = b"Pf\n1 1\n0.0\n".to_vec();
    pfm.extend_from_slice(&0.0f32.to_le_bytes());
    assert!(matches!(decode(&pfm), Err(Error::Format(_))));

    let surface = gradient_rgba8(4, 3);
    let (bytes, _) = encode(&surface, &EncodeOptions::default()).expect("encode");
    for cut in 0..bytes.len() - 1 {
        if cut >= 18 {
            // Every truncation of the raster body is refused.
            assert!(decode(&bytes[..cut]).is_err(), "truncated at {cut}");
        }
    }
    // Width/height limits on encode.
    let wide = Surface::from_gray8(20_000, 1, vec![0; 20_000]).expect("wide surface");
    assert!(matches!(
        encode(&wide, &EncodeOptions::default()),
        Err(Error::LimitsExceeded(_))
    ));
}

#[test]
fn pnm_model_projects_to_and_from_a_surface() {
    let surface = gradient_rgb8(4, 3);
    let model = Pnm::from_surface(&surface).expect("from_surface");
    assert_eq!((model.width, model.height), (4, 3));
    assert_eq!(model.color_type, ColorType::Rgb8);
    let back = model.to_surface().expect("to_surface");
    assert_eq!(back.rgb8_pixels().unwrap(), surface.rgb8_pixels().unwrap());

    let rgba = gradient_rgba8(3, 2);
    let model = Pnm::from_surface(&rgba).expect("from_surface rgba");
    assert_eq!(model.color_type, ColorType::Rgba8);
    assert_eq!(
        model.to_surface().expect("surface").rgba8_pixels().unwrap(),
        rgba.rgba8_pixels().unwrap()
    );
}

// ---------------------------------------------------------------------------
// Ported from craft-image-codecs tests/it/pnm_headers.rs (MIT OR Apache-2.0)
// ---------------------------------------------------------------------------

const PAM_GRAY: &[u8] = b"P7\nWIDTH 1\nHEIGHT 1\nDEPTH 1\nMAXVAL 255\nENDHDR";
const ENDINGS: &[&[u8]] = &[b"\n", b" \n", b"\t \n", b"\r\n", b" \t\r\n"];

#[test]
fn pam_consumes_the_complete_endhdr_line() {
    for ending in ENDINGS {
        let mut bytes = PAM_GRAY.to_vec();
        bytes.extend_from_slice(ending);
        bytes.push(0x80);
        let (surface, _) = decode(&bytes).expect("PAM");
        assert_eq!(
            surface.gray8_pixels().unwrap(),
            &[0x80],
            "ending {ending:?}"
        );
    }
}

#[test]
fn pam_preserves_every_possible_first_raster_byte() {
    for ending in ENDINGS {
        for first in 0..=255u8 {
            let mut bytes = PAM_GRAY.to_vec();
            bytes.extend_from_slice(ending);
            bytes.push(first);
            let (surface, _) = decode(&bytes).expect("PAM");
            assert_eq!(
                surface.gray8_pixels().unwrap(),
                &[first],
                "ending {ending:?}, raster byte {first}"
            );
        }
    }
}

#[test]
fn pam_crlf_header_preserves_u16_samples_and_alpha() {
    for ending in ENDINGS {
        let mut bytes =
            b"P7\r\nWIDTH 1\r\nHEIGHT 1\r\nDEPTH 2\r\nMAXVAL 65535\r\nTUPLTYPE GRAYSCALE_ALPHA\r\nENDHDR"
                .to_vec();
        bytes.extend_from_slice(ending);
        bytes.extend_from_slice(b" \n#\r");
        let (surface, _) = decode(&bytes).expect("PAM u16");
        assert_eq!(surface.color_type, ColorType::GrayAlpha16);
        assert_eq!(
            surface.gray_alpha16_pixels().unwrap(),
            &[0x20, 0x0a, 0x23, 0x0d],
            "ending {ending:?}"
        );
    }
}

#[test]
fn pam_rejects_unterminated_or_invalid_endhdr_lines() {
    for suffix in [
        b"".as_slice(),
        b" ",
        b"\r",
        b" \t\r",
        b" \x80",
        b" \x80\n\x7f",
        b"#comment\n\x7f",
    ] {
        let mut bytes = PAM_GRAY.to_vec();
        bytes.extend_from_slice(suffix);
        assert!(
            matches!(decode(&bytes), Err(Error::Format(_))),
            "suffix {suffix:?}"
        );
    }
}

#[test]
fn pam_truncation_never_uses_header_whitespace_as_pixels() {
    for ending in ENDINGS {
        let mut bytes = PAM_GRAY.to_vec();
        bytes.extend_from_slice(ending);
        bytes.push(0x80);
        for cut in 0..bytes.len() {
            assert!(
                decode(&bytes[..cut]).is_err(),
                "ending {ending:?}, cut {cut}"
            );
        }
    }
}

#[test]
fn binary_pnm_keeps_its_single_whitespace_separator() {
    for separator in *b" \t\r\n" {
        for first in *b" \t\r\n#" {
            for (header, channels) in [(b"P5\n1 1\n255".as_slice(), 1usize), (b"P6\n1 1\n255", 3)] {
                let mut bytes = header.to_vec();
                bytes.push(separator);
                bytes.extend(std::iter::repeat(first).take(channels));
                let (surface, _) = decode(&bytes).expect("PNM");
                let pixels = surface
                    .pixels_as(if channels == 1 {
                        ColorType::Gray8
                    } else {
                        ColorType::Rgb8
                    })
                    .unwrap();
                assert_eq!(pixels, vec![first; channels]);
            }
            let mut bytes = b"P4\n8 1".to_vec();
            bytes.extend_from_slice(&[separator, first]);
            let expected: Vec<u8> = (0..8)
                .map(|bit| if first & (0x80 >> bit) == 0 { 255 } else { 0 })
                .collect();
            let (surface, _) = decode(&bytes).expect("P4");
            assert_eq!(surface.gray8_pixels().unwrap(), expected);
        }
    }
}

#[test]
fn binary_pnm_export_writes_u16_in_network_byte_order() {
    for color_type in [
        ColorType::Gray16,
        ColorType::Rgb16,
        ColorType::GrayAlpha16,
        ColorType::Rgba16,
    ] {
        let channels = color_type.channels();
        let samples: Vec<u16> = (0..6 * channels)
            .map(|i| (i as u16).wrapping_mul(1021))
            .collect();
        let pixels: Vec<u8> = samples.iter().flat_map(|v| v.to_be_bytes()).collect();
        let surface = match color_type {
            ColorType::Gray16 => Surface::from_gray16(3, 2, pixels.clone()),
            ColorType::Rgb16 => Surface::from_rgb16(3, 2, pixels.clone()),
            ColorType::GrayAlpha16 => Surface::from_gray_alpha16(3, 2, pixels.clone()),
            ColorType::Rgba16 => Surface::from_rgba16(3, 2, pixels.clone()),
            _ => unreachable!(),
        }
        .unwrap();
        let (bytes, _) = encode(&surface, &EncodeOptions::default()).expect("encode");
        let mut expected = if matches!(color_type, ColorType::GrayAlpha16 | ColorType::Rgba16) {
            let tuple = match color_type {
                ColorType::GrayAlpha16 => "GRAYSCALE_ALPHA",
                ColorType::Rgba16 => "RGB_ALPHA",
                _ => unreachable!(),
            };
            format!(
                "P7\nWIDTH 3\nHEIGHT 2\nDEPTH {channels}\nMAXVAL 65535\nTUPLTYPE {tuple}\nENDHDR\n"
            )
            .into_bytes()
        } else {
            let tag = if channels == 1 { "P5" } else { "P6" };
            format!("{tag}\n3 2\n65535\n").into_bytes()
        };
        expected.extend_from_slice(&pixels);
        assert_eq!(bytes, expected, "{color_type:?}");
    }
}

#[test]
fn pfm_export_writes_float_bits_bottom_up() {
    // 2x2 gray: row 0 = 0, 1; row 1 = 2, 3 (16-bit).
    let pixels: Vec<u8> = [0u16, 1, 2, 3]
        .iter()
        .flat_map(|v| v.to_be_bytes())
        .collect();
    let surface = Surface::from_gray16(2, 2, pixels).expect("gray16");
    let (bytes, _) = encode(&surface, &opts(PnmFlavor::Float)).expect("encode PFM");
    let mut expected = b"Pf\n2 2\n-1.0\n".to_vec();
    for v in [2u16, 3, 0, 1] {
        let normalized = f32::from(v) / 65535.0;
        expected.extend_from_slice(&normalized.to_le_bytes());
    }
    assert_eq!(bytes, expected);
}

#[test]
fn raw_pnm_accepts_a_comment_before_the_raster_separator() {
    for separator in *b"\n\r" {
        let mut bytes = b"P4\n9 2# generated bitmap".to_vec();
        bytes.push(separator);
        bytes.extend_from_slice(&[0x80, 0x80, 0x01, 0x00]);
        let (surface, _) = decode(&bytes).expect("P4");
        assert_eq!(surface.width, 9);
        assert_eq!(surface.height, 2);
        assert_eq!(
            surface.gray8_pixels().unwrap(),
            &[0, 255, 255, 255, 255, 255, 255, 255, 0, 255, 255, 255, 255, 255, 255, 255, 0, 255]
        );

        let mut bytes = b"P5\n2 1\n255# generated graymap".to_vec();
        bytes.push(separator);
        bytes.extend_from_slice(&[0x23, 0x20]);
        let (surface, _) = decode(&bytes).expect("P5");
        assert_eq!(surface.gray8_pixels().unwrap(), &[0x23, 0x20]);

        let mut bytes = b"P6\n1 1\n255# generated pixmap".to_vec();
        bytes.push(separator);
        bytes.extend_from_slice(&[0x0a, 0x23, 0x0d]);
        let (surface, _) = decode(&bytes).expect("P6");
        assert_eq!(surface.rgb8_pixels().unwrap(), &[0x0a, 0x23, 0x0d]);
    }
}

#[test]
fn wide_pgm_preserves_samples_after_a_final_header_comment() {
    let mut bytes = b"P5\n2 1\n65535# generated wide graymap\n".to_vec();
    bytes.extend_from_slice(&[0x23, 0x0a, 0x20, 0x0d]);
    let (surface, _) = decode(&bytes).expect("wide P5");
    assert_eq!(surface.color_type, ColorType::Gray16);
    assert_eq!(surface.gray16_pixels().unwrap(), &[0x23, 0x0a, 0x20, 0x0d]);
}

#[test]
fn binary_pnm_rejects_unterminated_final_comment() {
    let bytes = b"P5\n1 1\n255# no terminating separator";
    assert!(matches!(decode(bytes), Err(Error::Format(_))));
}

#[test]
fn binary_pnm_rejects_missing_raster_after_final_comment() {
    for bytes in [
        b"P5\n1 1\n255# no raster\n".as_slice(),
        b"P5\n1 1\n255# no raster\r",
    ] {
        assert!(
            matches!(decode(bytes), Err(Error::Format(_))),
            "fixture {bytes:?}"
        );
    }
}

#[test]
fn binary_pnm_accepts_comments_between_header_values() {
    let (surface, _) = decode(b"P5\n2# width\n1# height\n255\n\x23\x20").expect("P5 comments");
    assert_eq!(surface.gray8_pixels().unwrap(), &[0x23, 0x20]);
}

#[test]
fn final_header_comment_preserves_every_first_raster_byte() {
    for separator in *b"\n\r" {
        for first in 0..=255u8 {
            let mut bytes = b"P5\n1 1\n255# final comment".to_vec();
            bytes.extend_from_slice(&[separator, first]);
            let (surface, _) = decode(&bytes).expect("P5");
            assert_eq!(
                surface.gray8_pixels().unwrap(),
                &[first],
                "separator {separator}, first raster byte {first}"
            );
        }
    }
}
