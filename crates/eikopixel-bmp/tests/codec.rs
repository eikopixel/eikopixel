//! Codec tests for the BMP crate over real encoded bytes and generated
//! surfaces.

use eikopixel::{ColorType, FromSurface, PaletteEntry, Surface, ToSurface};
use eikopixel_bmp::loss::{
    has_loss, ALPHA_DROPPED, BIT_DEPTH_REDUCED, COLORSPACE_CONVERTED, METADATA_DROPPED,
};
use eikopixel_bmp::{decode, encode, Bmp, BmpBitDepth, EncodeOptions};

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
            let a = (30 + (x * 200 / (width - 1).max(1))).min(255) as u8;
            pixels.extend_from_slice(&[r, g, b, a]);
        }
    }
    Surface::from_rgba8(width, height, pixels).expect("rgba8")
}

fn options(bit_depth: BmpBitDepth) -> EncodeOptions {
    EncodeOptions { bit_depth }
}

fn u16_le(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn u32_le(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

#[test]
fn exact_round_trip_rgb8_through_24_bit_bmp() {
    for surface in [
        solid_rgb8(6, 5, [17, 34, 51]),
        quadrants_rgb8(),
        gradient_rgb8(19, 11),
    ] {
        let (bytes, encode_loss) = encode(&surface, &EncodeOptions::default()).expect("encode");
        assert!(encode_loss.is_faithful(), "encode reported {encode_loss}");
        assert_eq!(&bytes[..2], b"BM");
        assert_eq!(u32_le(&bytes, 10), 54);
        assert_eq!(u16_le(&bytes, 28), 24);
        assert_eq!(u32_le(&bytes, 30), 0);
        let (decoded, decode_loss) = decode(&bytes).expect("decode");
        assert!(decode_loss.is_faithful(), "decode reported {decode_loss}");
        assert_eq!(decoded.color_type, ColorType::Rgb8);
        assert_eq!(decoded.width, surface.width);
        assert_eq!(decoded.height, surface.height);
        assert_eq!(
            decoded.rgb8_pixels().unwrap(),
            surface.rgb8_pixels().unwrap()
        );
    }
}

#[test]
fn exact_round_trip_rgba8_through_32_bit_v4_bmp() {
    let surface = gradient_rgba8(17, 9);
    let (bytes, encode_loss) = encode(&surface, &EncodeOptions::default()).expect("encode");
    assert!(encode_loss.is_faithful(), "encode reported {encode_loss}");
    assert_eq!(&bytes[..2], b"BM");
    assert_eq!(u32_le(&bytes, 10), 122);
    assert_eq!(u32_le(&bytes, 14), 108);
    assert_eq!(u16_le(&bytes, 28), 32);
    assert_eq!(u32_le(&bytes, 30), 3);
    assert_eq!(u32_le(&bytes, 54), 0x00FF_0000);
    assert_eq!(u32_le(&bytes, 58), 0x0000_FF00);
    assert_eq!(u32_le(&bytes, 62), 0x0000_00FF);
    assert_eq!(u32_le(&bytes, 66), 0xFF00_0000);

    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert!(decode_loss.is_faithful(), "decode reported {decode_loss}");
    assert_eq!(decoded.color_type, ColorType::Rgba8);
    assert_eq!(
        decoded.rgba8_pixels().unwrap(),
        surface.rgba8_pixels().unwrap()
    );
}

#[test]
fn opaque_rgba_auto_uses_24_bit_and_forced_depths_report_losses() {
    let opaque = Surface::from_rgba8(3, 2, [10, 20, 30, 255].repeat(6)).expect("rgba8");
    let (bytes, loss) = encode(&opaque, &EncodeOptions::default()).expect("encode");
    assert!(loss.is_faithful(), "opaque auto encode reported {loss}");
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgb8);
    assert_eq!(decoded.rgb8_pixels().unwrap(), &[10, 20, 30].repeat(6));

    let translucent = Surface::from_rgba8(2, 1, vec![1, 2, 3, 0, 4, 5, 6, 255]).expect("rgba8");
    let (bytes, loss) = encode(&translucent, &options(BmpBitDepth::Rgb24)).expect("encode");
    assert!(has_loss(&loss, ALPHA_DROPPED), "{loss}");
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgb8);
    assert_eq!(decoded.rgb8_pixels().unwrap(), &[1, 2, 3, 4, 5, 6]);

    let rgb = solid_rgb8(2, 2, [7, 8, 9]);
    let (bytes, loss) = encode(&rgb, &options(BmpBitDepth::Rgba32)).expect("encode");
    assert!(loss.is_faithful());
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgba8);
    assert_eq!(decoded.rgba8_pixels().unwrap(), &[7, 8, 9, 255].repeat(4));
}

#[test]
fn gray_gray_alpha_and_indexed_surfaces_convert_without_loss() {
    let gray = Surface::from_gray8(2, 2, vec![4, 8, 12, 16]).expect("gray8");
    let (bytes, loss) = encode(&gray, &EncodeOptions::default()).expect("encode");
    assert!(loss.is_faithful());
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgb8);
    assert_eq!(
        decoded.rgb8_pixels().unwrap(),
        &[4, 4, 4, 8, 8, 8, 12, 12, 12, 16, 16, 16]
    );

    let gray_alpha = Surface::from_gray_alpha8(2, 1, vec![5, 200, 6, 100]).expect("gray alpha");
    let (bytes, loss) = encode(&gray_alpha, &EncodeOptions::default()).expect("encode");
    assert!(loss.is_faithful());
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgba8);
    assert_eq!(
        decoded.rgba8_pixels().unwrap(),
        &[5, 5, 5, 200, 6, 6, 6, 100]
    );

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
    let (bytes, loss) = encode(&indexed, &EncodeOptions::default()).expect("encode");
    assert!(loss.is_faithful());
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgba8);
    assert_eq!(
        decoded.rgba8_pixels().unwrap(),
        &[255, 0, 0, 255, 0, 255, 0, 0]
    );
}

#[test]
fn sixteen_bit_cmyk_and_metadata_losses_are_reported() {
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
    assert_eq!(
        decoded.rgb8_pixels().unwrap(),
        &[0x12, 0x56, 0x9a, 0xff, 0x80, 0x11]
    );

    let cmyk = Surface::from_cmyk8(2, 1, vec![0, 0, 0, 0, 255, 0, 0, 0]).expect("cmyk8");
    let (bytes, loss) = encode(&cmyk, &EncodeOptions::default()).expect("encode");
    assert!(has_loss(&loss, COLORSPACE_CONVERTED));
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(
        decoded.rgb8_pixels().unwrap(),
        &[255, 255, 255, 0, 255, 255]
    );

    let with_icc =
        solid_rgb8(2, 2, [1, 2, 3]).with_icc_profile(eikopixel::IccProfile::new(vec![1, 2, 3, 4]));
    let (_, loss) = encode(&with_icc, &EncodeOptions::default()).expect("encode");
    assert!(has_loss(&loss, METADATA_DROPPED), "{loss}");
}

#[test]
fn decode_accepts_top_down_and_opaque_zero_alpha_bitmaps() {
    // Top-down 24-bit BMP, 2x2: red, green / blue, white.
    let mut bytes = Vec::new();
    let row = [
        0u8, 0, 255, 0, 255, 0, 0, 0, // red? (B,G,R) -> red=(0,0,255), green=(0,255,0)
        255, 0, 0, 255, 255, 255, 0, 0, // blue=(255,0,0), white=(255,255,255) padded
    ];
    assert_eq!(row.len(), 16);
    bytes.extend_from_slice(b"BM");
    bytes.extend_from_slice(&(54u32 + 16).to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&54u32.to_le_bytes());
    bytes.extend_from_slice(&40u32.to_le_bytes());
    bytes.extend_from_slice(&2i32.to_le_bytes());
    bytes.extend_from_slice(&(-2i32).to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&24u16.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&0i32.to_le_bytes());
    bytes.extend_from_slice(&0i32.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    assert_eq!(bytes.len(), 54);
    bytes.extend_from_slice(&row);
    let (decoded, loss) = decode(&bytes).expect("decode top-down BMP");
    assert!(loss.is_faithful());
    assert_eq!(decoded.color_type, ColorType::Rgb8);
    assert_eq!(
        decoded.rgb8_pixels().unwrap(),
        &[255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255]
    );

    // A 32-bit BI_RGB bitmap whose fourth byte is all zero decodes opaque.
    let mut raw32 = Vec::new();
    raw32.extend_from_slice(b"BM");
    raw32.extend_from_slice(&(54u32 + 8).to_le_bytes());
    raw32.extend_from_slice(&0u32.to_le_bytes());
    raw32.extend_from_slice(&54u32.to_le_bytes());
    raw32.extend_from_slice(&40u32.to_le_bytes());
    raw32.extend_from_slice(&1i32.to_le_bytes());
    raw32.extend_from_slice(&1i32.to_le_bytes());
    raw32.extend_from_slice(&1u16.to_le_bytes());
    raw32.extend_from_slice(&32u16.to_le_bytes());
    raw32.extend_from_slice(&0u32.to_le_bytes());
    raw32.extend_from_slice(&4u32.to_le_bytes());
    raw32.extend_from_slice(&0i32.to_le_bytes());
    raw32.extend_from_slice(&0i32.to_le_bytes());
    raw32.extend_from_slice(&0u32.to_le_bytes());
    raw32.extend_from_slice(&0u32.to_le_bytes());
    raw32.extend_from_slice(&[10, 20, 30, 0]);
    let (decoded, _) = decode(&raw32).expect("decode 32-bit BI_RGB");
    assert_eq!(decoded.color_type, ColorType::Rgba8);
    assert_eq!(decoded.rgba8_pixels().unwrap(), &[30, 20, 10, 255]);
}

#[test]
fn encode_is_deterministic() {
    let surface = gradient_rgba8(13, 7);
    let first = encode(&surface, &EncodeOptions::default()).expect("encode");
    let second = encode(&surface, &EncodeOptions::default()).expect("encode");
    assert_eq!(first.0, second.0);
}

#[test]
fn invalid_input_and_limits_are_rejected() {
    assert!(matches!(decode(&[]), Err(eikopixel_bmp::Error::Format(_))));
    assert!(matches!(
        decode(b"BM"),
        Err(eikopixel_bmp::Error::Format(_))
    ));
    assert!(matches!(
        decode(b"not a bmp at all"),
        Err(eikopixel_bmp::Error::Format(_))
    ));
    let surface = quadrants_rgb8();
    let (bytes, _) = encode(&surface, &EncodeOptions::default()).expect("encode");
    assert!(decode(&bytes[..bytes.len() / 2]).is_err());

    let mut unsupported_depth = bytes.clone();
    unsupported_depth[28..30].copy_from_slice(&8u16.to_le_bytes());
    assert!(matches!(
        decode(&unsupported_depth),
        Err(eikopixel_bmp::Error::Unsupported(_))
    ));

    let mut unsupported_compression = bytes.clone();
    unsupported_compression[30..34].copy_from_slice(&1u32.to_le_bytes());
    assert!(matches!(
        decode(&unsupported_compression),
        Err(eikopixel_bmp::Error::Unsupported(_))
    ));

    let mut bad_planes = bytes.clone();
    bad_planes[26..28].copy_from_slice(&2u16.to_le_bytes());
    assert!(matches!(
        decode(&bad_planes),
        Err(eikopixel_bmp::Error::Format(_))
    ));

    let mut huge = bytes[..54].to_vec();
    huge[18..22].copy_from_slice(&20_000i32.to_le_bytes());
    huge[22..26].copy_from_slice(&1i32.to_le_bytes());
    assert!(matches!(
        decode(&huge),
        Err(eikopixel_bmp::Error::LimitsExceeded(_))
    ));

    let too_wide = Surface::from_rgb8(20_000, 1, vec![0; 60_000]).expect("wide surface");
    assert!(matches!(
        encode(&too_wide, &EncodeOptions::default()),
        Err(eikopixel_bmp::Error::LimitsExceeded(_))
    ));
}

#[test]
fn bmp_model_projects_to_and_from_a_surface() {
    let surface = quadrants_rgb8();
    let model = Bmp::from_surface(&surface).expect("from_surface");
    assert_eq!((model.width, model.height), (16, 16));
    assert_eq!(model.color_type, ColorType::Rgb8);
    let back = model.to_surface().expect("to_surface");
    assert_eq!(back.rgb8_pixels().unwrap(), surface.rgb8_pixels().unwrap());

    let rgba = gradient_rgba8(9, 5);
    let model = Bmp::from_surface(&rgba).expect("from_surface rgba");
    assert_eq!(model.color_type, ColorType::Rgba8);
    assert_eq!(
        model.to_surface().expect("surface").rgba8_pixels().unwrap(),
        rgba.rgba8_pixels().unwrap()
    );
}
