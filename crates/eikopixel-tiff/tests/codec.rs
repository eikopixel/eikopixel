//! Codec tests for the TIFF crate over real encoded bytes and generated
//! surfaces.

use eikopixel::{ColorType, FromSurface, IccProfile, PaletteEntry, Surface, ToSurface};
use eikopixel_tiff::loss::{has_loss, BIT_DEPTH_REDUCED, MULTI_PAGE_FIRST_PAGE_ONLY};
use eikopixel_tiff::{decode, encode, EncodeOptions, Tiff, TiffCompression};
use std::io::Cursor;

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
        [0, 255, 0, 128],
        [0, 0, 255, 0],
        [255, 255, 255, 255],
    ];
    let (width, height) = (16u32, 16u32);
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let color = colors[((y >= height / 2) as usize) * 2 + (x >= width / 2) as usize];
            pixels.extend_from_slice(&color);
        }
    }
    Surface::from_rgba8(width, height, pixels).expect("rgba8")
}

fn quadrants_rgb8() -> Surface {
    let colors = [
        ([255u8, 0, 0]),
        ([0, 255, 0]),
        ([0, 0, 255]),
        ([255, 255, 255]),
    ];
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

fn gradient_gray8(width: u32, height: u32) -> Surface {
    let mut pixels = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        for x in 0..width {
            pixels.push(((x * 9 + y * 17) % 256) as u8);
        }
    }
    Surface::from_gray8(width, height, pixels).expect("gray8")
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

fn options(compression: TiffCompression) -> EncodeOptions {
    EncodeOptions { compression }
}

const COMPRESSIONS: [TiffCompression; 3] = [
    TiffCompression::Uncompressed,
    TiffCompression::Lzw,
    TiffCompression::Deflate,
];

#[test]
fn exact_round_trip_rgb8_for_every_compression() {
    let surface = gradient_rgb8(24, 16);
    for compression in COMPRESSIONS {
        let (bytes, encode_loss) = encode(&surface, &options(compression)).expect("encode");
        assert!(
            encode_loss.is_faithful(),
            "{compression:?} encode reported {encode_loss}"
        );
        let (decoded, decode_loss) = decode(&bytes).expect("decode");
        assert!(
            decode_loss.is_faithful(),
            "{compression:?} decode reported {decode_loss}"
        );
        assert_eq!(decoded.color_type, ColorType::Rgb8);
        assert_eq!(decoded.width, 24);
        assert_eq!(decoded.height, 16);
        assert_eq!(
            decoded.rgb8_pixels().unwrap(),
            surface.rgb8_pixels().unwrap()
        );
    }
}

#[test]
fn exact_round_trip_rgba8_and_gray8_for_every_compression() {
    let rgba = quadrants_rgba8();
    for compression in COMPRESSIONS {
        let (bytes, encode_loss) = encode(&rgba, &options(compression)).expect("encode");
        assert!(encode_loss.is_faithful());
        let (decoded, decode_loss) = decode(&bytes).expect("decode");
        assert!(decode_loss.is_faithful());
        assert_eq!(decoded.color_type, ColorType::Rgba8);
        assert_eq!(
            decoded.rgba8_pixels().unwrap(),
            rgba.rgba8_pixels().unwrap()
        );

        let gray = gradient_gray8(16, 8);
        let (bytes, encode_loss) = encode(&gray, &options(compression)).expect("encode");
        assert!(encode_loss.is_faithful());
        let (decoded, decode_loss) = decode(&bytes).expect("decode");
        assert!(decode_loss.is_faithful());
        assert_eq!(decoded.color_type, ColorType::Gray8);
        assert_eq!(
            decoded.gray8_pixels().unwrap(),
            gray.gray8_pixels().unwrap()
        );
    }
}

#[test]
fn gray_alpha_round_trips_as_rgba8() {
    let pixels: Vec<u8> = (0..64u8).flat_map(|value| [value, 255 - value]).collect();
    let surface = Surface::from_gray_alpha8(8, 8, pixels).expect("gray alpha");
    let (bytes, encode_loss) = encode(&surface, &options(TiffCompression::Lzw)).expect("encode");
    assert!(encode_loss.is_faithful());
    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert!(decode_loss.is_faithful());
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
fn indexed_and_cmyk_surfaces_round_trip() {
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
    let indexed = Surface::from_indexed8(2, 1, vec![0, 1], palette).expect("indexed");
    let (bytes, loss) = encode(&indexed, &EncodeOptions::default()).expect("encode");
    assert!(loss.is_faithful());
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Rgba8);
    assert_eq!(
        decoded.rgba8_pixels().unwrap(),
        &[255, 0, 0, 255, 0, 0, 255, 0]
    );

    let cmyk = Surface::from_cmyk8(
        2,
        2,
        vec![
            10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160,
        ],
    )
    .expect("cmyk");
    let (bytes, loss) = encode(&cmyk, &options(TiffCompression::Lzw)).expect("encode");
    assert!(loss.is_faithful());
    let (decoded, _) = decode(&bytes).expect("decode");
    assert_eq!(decoded.color_type, ColorType::Cmyk8);
    assert_eq!(
        decoded.cmyk8_pixels().unwrap(),
        cmyk.cmyk8_pixels().unwrap()
    );
}

#[test]
fn sixteen_bit_channel_depth_reduction_is_reported_on_encode_and_decode() {
    let rgb16 = Surface::from_rgb16(
        2,
        1,
        vec![
            0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xff, 0x00, 0x80, 0x00, 0x11, 0x22,
        ],
    )
    .expect("rgb16");
    let (bytes, encode_loss) = encode(&rgb16, &EncodeOptions::default()).expect("encode");
    assert!(has_loss(&encode_loss, BIT_DEPTH_REDUCED));
    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert!(decode_loss.is_faithful());
    assert_eq!(
        decoded.rgb8_pixels().unwrap(),
        &[0x12, 0x56, 0x9a, 0xff, 0x80, 0x11]
    );

    // A genuine 16-bit TIFF written by the tiff crate decodes with a
    // bit-depth-reduction loss report.
    let mut cursor = Cursor::new(Vec::new());
    {
        use tiff::encoder::{colortype, TiffEncoder};
        let mut encoder = TiffEncoder::new(&mut cursor).expect("tiff encoder");
        encoder
            .write_image::<colortype::RGB16>(
                2,
                1,
                &[0x1234u16, 0x5678, 0x9abc, 0xff00, 0x8000, 0x1122],
            )
            .expect("write 16-bit image");
    }
    let sixteen = cursor.into_inner();
    let (decoded, loss) = decode(&sixteen).expect("decode 16-bit TIFF");
    assert!(has_loss(&loss, BIT_DEPTH_REDUCED), "{loss}");
    assert_eq!(decoded.color_type, ColorType::Rgb8);
    assert_eq!(
        decoded.rgb8_pixels().unwrap(),
        &[0x12, 0x56, 0x9a, 0xff, 0x80, 0x11]
    );
}

#[test]
fn multi_page_tiff_decodes_first_page_and_reports_loss() {
    use tiff::encoder::{colortype, TiffEncoder};
    let first = [255u8, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255];
    let second = [0u8, 255, 0, 0, 255, 0, 0, 255, 0, 255, 0, 0];
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut encoder = TiffEncoder::new(&mut cursor).expect("tiff encoder");
        encoder
            .write_image::<colortype::RGB8>(2, 2, &first)
            .expect("first page");
        encoder
            .write_image::<colortype::RGB8>(2, 2, &second)
            .expect("second page");
    }
    let bytes = cursor.into_inner();
    let (decoded, loss) = decode(&bytes).expect("decode multi-page TIFF");
    assert!(has_loss(&loss, MULTI_PAGE_FIRST_PAGE_ONLY), "{loss}");
    assert_eq!(decoded.color_type, ColorType::Rgb8);
    assert_eq!(decoded.rgb8_pixels().unwrap(), &first);
}

#[test]
fn icc_profile_round_trips() {
    let profile: Vec<u8> = (0..=255u8).collect();
    let surface = quadrants_rgb8().with_icc_profile(IccProfile::named("test", profile.clone()));
    let (bytes, encode_loss) = encode(&surface, &options(TiffCompression::Lzw)).expect("encode");
    assert!(encode_loss.is_faithful());
    let (decoded, decode_loss) = decode(&bytes).expect("decode");
    assert!(decode_loss.is_faithful(), "{decode_loss}");
    let carried = decoded.icc_profile.expect("ICC profile carried");
    assert_eq!(carried.data, profile);
}

#[test]
fn encode_is_deterministic() {
    let surface = quadrants_rgba8();
    for compression in COMPRESSIONS {
        let first = encode(&surface, &options(compression)).expect("encode");
        let second = encode(&surface, &options(compression)).expect("encode");
        assert_eq!(first.0, second.0, "{compression:?} differs between runs");
    }
}

#[test]
fn invalid_input_and_limits_are_rejected() {
    assert!(matches!(decode(&[]), Err(eikopixel_tiff::Error::Format(_))));
    assert!(matches!(
        decode(b"not a tiff"),
        Err(eikopixel_tiff::Error::Format(_))
    ));
    let surface = solid_rgba8(8, 8, [1, 2, 3, 4]);
    let (bytes, _) = encode(&surface, &EncodeOptions::default()).expect("encode");
    assert!(decode(&bytes[..bytes.len() / 2]).is_err());
    assert!(decode(&bytes[..10]).is_err());

    let too_wide = Surface::from_rgb8(20_000, 1, vec![0; 60_000]).expect("wide surface");
    assert!(matches!(
        encode(&too_wide, &EncodeOptions::default()),
        Err(eikopixel_tiff::Error::LimitsExceeded(_))
    ));
}

#[test]
fn tiff_model_projects_to_and_from_a_surface() {
    let surface = quadrants_rgb8();
    let model = Tiff::from_surface(&surface).expect("from_surface");
    assert_eq!((model.width, model.height), (16, 16));
    assert_eq!(model.color_type, ColorType::Rgb8);
    assert!(model.loss.is_faithful());
    let back = model.to_surface().expect("to_surface");
    assert_eq!(back.rgb8_pixels().unwrap(), surface.rgb8_pixels().unwrap());

    let rgba = quadrants_rgba8();
    let model = Tiff::from_surface(&rgba).expect("from_surface rgba");
    assert_eq!(model.color_type, ColorType::Rgba8);
    assert_eq!(
        model.to_surface().expect("surface").rgba8_pixels().unwrap(),
        rgba.rgba8_pixels().unwrap()
    );
}
