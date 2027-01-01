//! Codec tests for the DDS crate over real encoded bytes and generated
//! surfaces.
//!
//! Tests marked "ported" are adapted from `craft-image-codecs`
//! (`crates/image-codecs/tests/it/dds.rs` and `tests/it/dds_write.rs` in
//! craft-libs) and `craft-dds` (`crates/dds/tests/it/*.rs`), Copyright (c)
//! 2026 ArtCraft Team and the craft-libs contributors, licensed MIT OR
//! Apache-2.0. See the repository `NOTICE`.

use eikopixel::{ColorType, FromSurface, IccProfile, PaletteEntry, Surface, ToSurface};
use eikopixel_dds::loss::{
    has_loss, BIT_DEPTH_REDUCED, COLORSPACE_CONVERTED, METADATA_DROPPED, MIP_LEVELS_DROPPED,
};
use eikopixel_dds::{decode, encode, Dds, DdsCompression, EncodeOptions, Error};

const DDPF_ALPHAPIXELS: u32 = 0x1;
const DDPF_FOURCC: u32 = 0x4;
const DDPF_RGB: u32 = 0x40;
const DDPF_LUMINANCE: u32 = 0x2_0000;
const DDSD_PITCH: u32 = 0x8;

/// A DDS_HEADER for a single-level 2D texture, after the `DDS ` signature.
fn header(
    width: u32,
    height: u32,
    pf_flags: u32,
    fourcc: &[u8; 4],
    bits: u32,
    masks: [u32; 4],
) -> Vec<u8> {
    let mut b = vec![0u8; 128];
    b[0..4].copy_from_slice(b"DDS ");
    let mut put = |at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    put(4, 124);
    put(8, 0x1007); // CAPS | HEIGHT | WIDTH | PIXELFORMAT
    put(12, height);
    put(16, width);
    put(76, 32);
    put(80, pf_flags);
    put(88, bits);
    for (i, m) in masks.into_iter().enumerate() {
        put(92 + 4 * i, m);
    }
    put(108, 0x1000); // DDSCAPS_TEXTURE
    b[84..88].copy_from_slice(fourcc);
    b
}

fn compressed(width: u32, height: u32, fourcc: &[u8; 4]) -> Vec<u8> {
    header(width, height, DDPF_FOURCC, fourcc, 0, [0; 4])
}

fn set_pitch(b: &mut [u8], pitch: u32) {
    b[8..12].copy_from_slice(&(0x1007 | DDSD_PITCH).to_le_bytes());
    b[20..24].copy_from_slice(&pitch.to_le_bytes());
}

/// The DX10 extension header after a `DX10` FourCC: format, dimension, misc flags, array size.
fn dx10(width: u32, height: u32, dxgi: u32, dimension: u32, misc: u32, array: u32) -> Vec<u8> {
    let mut b = compressed(width, height, b"DX10");
    for v in [dxgi, dimension, misc, array, 0] {
        b.extend(v.to_le_bytes());
    }
    b
}

/// BC1 colour endpoints as RGB565, then one 2-bit index per pixel, row by row.
fn bc1_block(c0: u16, c1: u16, rows: [u8; 4]) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend(c0.to_le_bytes());
    b.extend(c1.to_le_bytes());
    b.extend(rows);
    b
}

const RED: u16 = 0xf800;
const GREEN: u16 = 0x07e0;
const BLUE: u16 = 0x001f;
const BLACK: u16 = 0x0000;
const WHITE: u16 = 0xffff;

/// Indices 0, 1 on the top row and 2, 3 below them, for the top-left 2x2 pixels.
const INDICES_0123: [u8; 4] = [0x04, 0x0e, 0, 0];

/// A BC4 block of 200 everywhere (eight-value mode, a0 = 200 > a1 = 50, every index 0).
const BC4_200: [u8; 8] = [0xc8, 0x32, 0, 0, 0, 0, 0, 0];
/// A value block of 250 everywhere (six-value mode, a0 = 10 <= a1 = 250, every index 1).
const VALUES_250: [u8; 8] = [0x0a, 0xfa, 0x49, 0x92, 0x24, 0x49, 0x92, 0x24];

fn sample_rgb(width: u32, height: u32) -> Surface {
    let mut pixels = Vec::new();
    for y in 0..height {
        for x in 0..width {
            pixels.extend_from_slice(&[(x * 21) as u8, (y * 17) as u8, ((x + y) * 9) as u8]);
        }
    }
    Surface::from_rgb8(width, height, pixels).expect("rgb8")
}

#[test]
fn decode_bc1_four_colour_and_one_bit_alpha_blocks() {
    // c0 > c1: four opaque colours, the two in between at thirds.
    let mut b = compressed(2, 2, b"DXT1");
    b.extend(bc1_block(RED, BLUE, INDICES_0123));
    let (surface, loss) = decode(&b).expect("DXT1");
    assert!(loss.is_faithful());
    assert_eq!(surface.color_type, ColorType::Rgba8);
    assert_eq!(
        surface.rgba8_pixels().unwrap(),
        &[255, 0, 0, 255, 0, 0, 255, 255, 170, 0, 85, 255, 85, 0, 170, 255]
    );

    // c0 <= c1: three colours (the third halfway) and index 3 is transparent black.
    let mut b = compressed(2, 2, b"DXT1");
    b.extend(bc1_block(BLUE, RED, INDICES_0123));
    let (surface, _) = decode(&b).expect("DXT1 alpha");
    assert_eq!(
        surface.rgba8_pixels().unwrap(),
        &[0, 0, 255, 255, 255, 0, 0, 255, 128, 0, 128, 255, 0, 0, 0, 0]
    );
}

#[test]
fn decode_bc2_explicit_alpha_with_four_colour_blocks() {
    let mut b = compressed(2, 2, b"DXT3");
    // Four bits of alpha per pixel: 15, 0 on the top row, 8, 1 below.
    b.extend([0x0f, 0x00, 0x18, 0x00, 0, 0, 0, 0]);
    // c0 < c1 would mean transparency in BC1; BC2 colour blocks always have four colours.
    b.extend(bc1_block(BLACK, WHITE, [0x04, 0x0b, 0, 0]));
    let (surface, _) = decode(&b).expect("DXT3");
    assert_eq!(surface.color_type, ColorType::Rgba8);
    assert_eq!(
        surface.rgba8_pixels().unwrap(),
        &[0, 0, 0, 255, 255, 255, 255, 0, 170, 170, 170, 136, 85, 85, 85, 17]
    );
}

#[test]
fn decode_bc3_interpolated_alpha() {
    // a0 > a1: eight alpha values, six interpolated at sevenths. Indices 0, 1 / 2, 7.
    let mut b = compressed(2, 2, b"DXT5");
    b.extend([255, 0, 0x08, 0xa0, 0x03, 0, 0, 0]);
    b.extend(bc1_block(BLACK, WHITE, [0x04, 0x0b, 0, 0]));
    let (surface, _) = decode(&b).expect("DXT5");
    assert_eq!(
        surface.rgba8_pixels().unwrap(),
        &[0, 0, 0, 255, 255, 255, 255, 0, 170, 170, 170, 219, 85, 85, 85, 36]
    );

    // a0 <= a1: six values, four interpolated at fifths, then 0 and 255. Indices 2, 5 / 6, 7.
    let mut b = compressed(2, 2, b"DXT5");
    let bits: u64 = 2 | 5 << 3 | 6 << 12 | 7 << 15;
    b.extend([0, 255]);
    b.extend(&bits.to_le_bytes()[..6]);
    b.extend(bc1_block(GREEN, GREEN, [0; 4]));
    let (surface, _) = decode(&b).expect("DXT5 six-value");
    assert_eq!(
        surface.rgba8_pixels().unwrap(),
        &[0, 255, 0, 51, 0, 255, 0, 204, 0, 255, 0, 0, 0, 255, 0, 255]
    );
}

#[test]
fn bc_textures_need_not_be_a_multiple_of_four() {
    // 5x3 is two blocks wide and one high; the right block's first column is x = 4.
    let mut b = compressed(5, 3, b"DXT1");
    b.extend(bc1_block(RED, RED, [0; 4]));
    b.extend(bc1_block(BLUE, BLUE, [0; 4]));
    let (surface, _) = decode(&b).expect("5x3 DXT1");
    let px = |x: usize, y: usize| {
        let pixels = surface.rgba8_pixels().unwrap();
        &pixels[(y * 5 + x) * 4..(y * 5 + x + 1) * 4]
    };
    assert_eq!(
        (px(3, 2), px(4, 0), px(4, 2)),
        (
            &[255, 0, 0, 255][..],
            &[0, 0, 255, 255][..],
            &[0, 0, 255, 255][..]
        )
    );
}

#[test]
fn decode_uncompressed_rgba_bgra_and_packed_masks() {
    let rgba = [0xff, 0xff00, 0xff_0000, 0xff00_0000];
    let mut b = header(2, 1, DDPF_RGB | DDPF_ALPHAPIXELS, &[0; 4], 32, rgba);
    b.extend([1, 2, 3, 4, 250, 251, 252, 253]);
    let (surface, _) = decode(&b).expect("RGBA masks");
    assert_eq!(surface.color_type, ColorType::Rgba8);
    assert_eq!(
        surface.rgba8_pixels().unwrap(),
        &[1, 2, 3, 4, 250, 251, 252, 253]
    );

    let bgra = [0xff_0000, 0xff00, 0xff, 0xff00_0000];
    let mut b = header(2, 1, DDPF_RGB | DDPF_ALPHAPIXELS, &[0; 4], 32, bgra);
    b.extend([3, 2, 1, 4, 252, 251, 250, 253]);
    let (surface, _) = decode(&b).expect("BGRA masks");
    assert_eq!(surface.color_type, ColorType::Rgba8);
    assert_eq!(
        surface.rgba8_pixels().unwrap(),
        &[1, 2, 3, 4, 250, 251, 252, 253]
    );

    // An alpha mask without DDPF_ALPHAPIXELS is not alpha: X8R8G8B8 opens as RGB.
    let mut b = header(1, 1, DDPF_RGB, &[0; 4], 32, bgra);
    b.extend([3, 2, 1, 0]);
    let (surface, _) = decode(&b).expect("BGRX masks");
    assert_eq!(surface.color_type, ColorType::Rgb8);
    assert_eq!(surface.rgb8_pixels().unwrap(), &[1, 2, 3]);

    // R5G6B5: each field scaled to 0..255; 3 of 31 is 25.
    let mut b = header(4, 1, DDPF_RGB, &[0; 4], 16, [0xf800, 0x07e0, 0x001f, 0]);
    for v in [RED, GREEN, BLUE, 3 << 11] {
        b.extend(v.to_le_bytes());
    }
    let (surface, _) = decode(&b).expect("R5G6B5");
    assert_eq!(surface.color_type, ColorType::Rgb8);
    assert_eq!(
        surface.rgb8_pixels().unwrap(),
        &[255, 0, 0, 0, 255, 0, 0, 0, 255, 25, 0, 0]
    );

    // 24-bit rows are packed three bytes a pixel, without padding.
    let mut b = header(2, 2, DDPF_RGB, &[0; 4], 24, [0xff_0000, 0xff00, 0xff, 0]);
    b.extend([3, 2, 1, 6, 5, 4, 9, 8, 7, 12, 11, 10]);
    let (surface, _) = decode(&b).expect("24-bit masks");
    assert_eq!(
        surface.rgb8_pixels().unwrap(),
        &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
    );

    let mut b = header(
        2,
        1,
        DDPF_LUMINANCE | DDPF_ALPHAPIXELS,
        &[0; 4],
        16,
        [0xff, 0, 0, 0xff00],
    );
    b.extend([10, 20, 30, 40]);
    let (surface, _) = decode(&b).expect("luminance alpha");
    assert_eq!(surface.color_type, ColorType::GrayAlpha8);
    assert_eq!(surface.gray_alpha8_pixels().unwrap(), &[10, 20, 30, 40]);
}

#[test]
fn decode_padded_rows_and_dx10_headers() {
    // DWORD-aligned 24-bit rows: the fourth byte is padding, not the next pixel.
    let mut b = header(1, 2, DDPF_RGB, &[0; 4], 24, [0xff, 0xff00, 0xff_0000, 0]);
    set_pitch(&mut b, 4);
    b.extend([255, 0, 0, 99, 0, 255, 0, 88]);
    let (surface, _) = decode(&b).expect("padded RGB");
    assert_eq!((surface.width, surface.height), (1, 2));
    assert_eq!(surface.rgb8_pixels().unwrap(), &[255, 0, 0, 0, 255, 0]);

    // Padding can contain whole pixels; only the declared width is decoded.
    let mut b = header(2, 2, DDPF_RGB, &[0; 4], 16, [0xf800, 0x07e0, 0x001f, 0]);
    set_pitch(&mut b, 8);
    for v in [RED, GREEN, WHITE, WHITE, BLUE, BLACK, WHITE, WHITE] {
        b.extend(v.to_le_bytes());
    }
    let (surface, _) = decode(&b).expect("padded 16-bit");
    assert_eq!(
        surface.rgb8_pixels().unwrap(),
        &[255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0]
    );

    // Padded luminance rows.
    let mut b = header(2, 2, DDPF_LUMINANCE, &[0; 4], 8, [0xff, 0, 0, 0]);
    set_pitch(&mut b, 4);
    b.extend([10, 20, 99, 98, 30, 40, 97, 96]);
    let (surface, _) = decode(&b).expect("padded luminance");
    assert_eq!(surface.gray8_pixels().unwrap(), &[10, 20, 30, 40]);

    // Padded DX10 rows.
    let mut b = dx10(1, 2, 28, 3, 0, 1); // R8G8B8A8_UNORM
    set_pitch(&mut b, 8);
    b.extend([1, 2, 3, 4, 99, 98, 97, 96, 5, 6, 7, 8, 95, 94, 93, 92]);
    let (surface, _) = decode(&b).expect("padded DX10");
    assert_eq!(surface.rgba8_pixels().unwrap(), &[1, 2, 3, 4, 5, 6, 7, 8]);

    // DX10 RGBA, BGRA sRGB and BC1.
    let mut b = dx10(1, 1, 28, 3, 0, 1);
    b.extend([1, 2, 3, 4]);
    assert_eq!(decode(&b).unwrap().0.rgba8_pixels().unwrap(), &[1, 2, 3, 4]);
    let mut b = dx10(1, 1, 91, 3, 0, 1);
    b.extend([3, 2, 1, 4]);
    assert_eq!(decode(&b).unwrap().0.rgba8_pixels().unwrap(), &[1, 2, 3, 4]);
    let mut b = dx10(2, 2, 71, 3, 0, 1);
    b.extend(bc1_block(BLUE, RED, INDICES_0123));
    assert_eq!(
        decode(&b).unwrap().0.rgba8_pixels().unwrap(),
        &[0, 0, 255, 255, 255, 0, 0, 255, 128, 0, 128, 255, 0, 0, 0, 0]
    );
}

#[test]
fn pitch_and_linear_size_rules() {
    // A pitch without the pitch flag is ignored.
    let mut b = header(1, 2, DDPF_RGB, &[0; 4], 24, [0xff, 0xff00, 0xff_0000, 0]);
    b[20..24].copy_from_slice(&u32::MAX.to_le_bytes());
    b.extend([255, 0, 0, 0, 255, 0]);
    assert!(decode(&b).is_ok());
    set_pitch(&mut b, 3);
    assert!(decode(&b).is_ok());

    // A compressed linear size is not a row pitch.
    let mut b = compressed(4, 8, b"DXT1");
    b[8..12].copy_from_slice(&(0x1007u32 | 0x8_0000).to_le_bytes());
    b[20..24].copy_from_slice(&16u32.to_le_bytes());
    b.extend(bc1_block(RED, RED, [0; 4]));
    b.extend(bc1_block(BLUE, BLUE, [0; 4]));
    let (surface, _) = decode(&b).expect("linear size");
    let pixels = surface.rgba8_pixels().unwrap();
    assert!(pixels[..64].chunks(4).all(|p| p == [255, 0, 0, 255]));
    assert!(pixels[64..].chunks(4).all(|p| p == [0, 0, 255, 255]));

    // A pitch smaller than one pixel row is refused.
    for pitch in [0u32, 1, 2] {
        let mut b = header(1, 2, DDPF_RGB, &[0; 4], 24, [0xff, 0xff00, 0xff_0000, 0]);
        set_pitch(&mut b, pitch);
        b.extend([255, 0, 0, 0, 255, 0]);
        assert!(matches!(decode(&b), Err(Error::Format(_))), "pitch {pitch}");
    }

    // Truncated padded rows fail at every cut.
    let mut b = header(1, 2, DDPF_RGB, &[0; 4], 24, [0xff, 0xff00, 0xff_0000, 0]);
    set_pitch(&mut b, 4);
    b.extend([255, 0, 0, 99, 0, 255, 0, 88]);
    assert!(decode(&b).is_ok());
    for n in 128..b.len() {
        assert!(
            matches!(decode(&b[..n]), Err(Error::Format(_))),
            "decoded {n}"
        );
    }

    // A huge pitch is refused without allocating.
    let mut b = header(1, 2, DDPF_LUMINANCE, &[0; 4], 8, [0xff, 0, 0, 0]);
    set_pitch(&mut b, u32::MAX);
    b.extend([10, 20]);
    assert!(decode(&b).is_err());
}

#[test]
fn only_the_top_mip_level_is_read_and_reported() {
    let mut b = compressed(4, 4, b"DXT1");
    b[28..32].copy_from_slice(&3u32.to_le_bytes());
    b.extend(bc1_block(RED, RED, [0; 4]));
    b.extend(bc1_block(BLUE, BLUE, [0; 4]));
    b.extend(bc1_block(GREEN, GREEN, [0; 4]));
    let (surface, loss) = decode(&b).expect("mipmapped DDS");
    assert!(loss
        .losses()
        .iter()
        .any(|entry| entry.starts_with(MIP_LEVELS_DROPPED)));
    let pixels = surface.rgba8_pixels().unwrap();
    assert!(pixels.chunks(4).all(|p| p == [255, 0, 0, 255]));
}

#[test]
fn cube_volume_array_and_unsupported_compressions_are_refused() {
    let unsupported = |b: &[u8], what: &str| match decode(b) {
        Err(Error::Unsupported(reason)) => assert!(reason.contains(what), "{reason}"),
        other => panic!("{what}: {other:?}"),
    };
    let mut cube = compressed(4, 4, b"DXT1");
    cube[112..116].copy_from_slice(&0xfe00u32.to_le_bytes());
    cube.extend([0; 8 * 6]);
    unsupported(&cube, "cubemap");
    let mut volume = compressed(4, 4, b"DXT1");
    volume[8..12].copy_from_slice(&(0x1007u32 | 0x80_0000).to_le_bytes());
    volume[24..28].copy_from_slice(&4u32.to_le_bytes());
    volume[112..116].copy_from_slice(&0x20_0000u32.to_le_bytes());
    volume.extend([0; 8 * 4]);
    unsupported(&volume, "volume");
    unsupported(&dx10(4, 4, 71, 3, 0x4, 1), "cubemap");
    unsupported(&dx10(4, 4, 71, 3, 0, 6), "array");
    unsupported(&dx10(4, 4, 71, 4, 0, 1), "2D");
    unsupported(&dx10(4, 4, 98, 3, 0, 1), "98"); // BC7_UNORM
    unsupported(&compressed(4, 4, b"ATI3"), "ATI3");
    unsupported(&compressed(4, 4, b"DXT2"), "premultiplied");
    for mut b in [
        compressed(4, 4, b"BC4S"),
        compressed(4, 4, b"BC5S"),
        dx10(4, 4, 81, 3, 0, 1),
        dx10(4, 4, 84, 3, 0, 1),
    ] {
        b.extend([0; 16]);
        match decode(&b) {
            Err(Error::Unsupported(reason)) => assert!(reason.contains("SNORM"), "{reason}"),
            other => panic!("SNORM: {other:?}"),
        }
    }
}

#[test]
fn premultiplied_alpha_dx10_textures_are_refused() {
    let alpha_mode = |dxgi: u32, mode: u32| {
        let mut b = dx10(1, 1, dxgi, 3, 0, 1);
        let n = b.len();
        b[n - 4..].copy_from_slice(&mode.to_le_bytes());
        b.extend([0u8; 16]);
        b
    };
    for dxgi in [27, 28, 29, 87, 90, 91, 73, 74, 75, 76, 77, 78] {
        match decode(&alpha_mode(dxgi, 2)) {
            Err(Error::Unsupported(reason)) => {
                assert!(reason.contains("premultiplied"), "{dxgi}: {reason}")
            }
            other => panic!("DXGI {dxgi}: {:?}", other.map(|_| ())),
        }
    }
    for dxgi in [28, 87, 74, 77] {
        for mode in [0, 1, 3, 4] {
            assert!(
                decode(&alpha_mode(dxgi, mode)).is_ok(),
                "{dxgi} mode {mode}"
            );
        }
    }
    for dxgi in [88, 71, 80, 83] {
        assert!(decode(&alpha_mode(dxgi, 2)).is_ok(), "{dxgi}");
    }
}

#[test]
fn decode_bc4_as_gray_and_bc5_as_red_green_blue_zero() {
    let blocks = [BC4_200, BC4_200].concat();
    let mut files = Vec::new();
    for fourcc in [b"ATI1", b"BC4U"] {
        let mut b = compressed(5, 3, fourcc);
        b.extend(&blocks);
        files.push((String::from_utf8_lossy(fourcc).into_owned(), b));
    }
    for dxgi in [79, 80] {
        let mut b = dx10(5, 3, dxgi, 3, 0, 1);
        b.extend(&blocks);
        files.push((format!("DXGI {dxgi}"), b));
    }
    for (name, b) in files {
        let (surface, loss) = decode(&b).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(loss.is_faithful(), "{name}: {loss}");
        assert_eq!(surface.color_type, ColorType::Gray8, "{name}");
        assert_eq!(surface.gray8_pixels().unwrap(), &[200; 15], "{name}");
    }

    let block = [BC4_200, VALUES_250].concat();
    let mut files = Vec::new();
    for fourcc in [b"ATI2", b"BC5U"] {
        let mut b = compressed(3, 2, fourcc);
        b.extend(&block);
        files.push((String::from_utf8_lossy(fourcc).into_owned(), b));
    }
    for dxgi in [82, 83] {
        let mut b = dx10(3, 2, dxgi, 3, 0, 1);
        b.extend(&block);
        files.push((format!("DXGI {dxgi}"), b));
    }
    for (name, b) in files {
        let (surface, _) = decode(&b).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(surface.color_type, ColorType::Rgb8, "{name}");
        assert!(surface
            .rgb8_pixels()
            .unwrap()
            .chunks(3)
            .all(|p| p == [200, 250, 0]));
    }
}

#[test]
fn sixteen_bit_textures_reduce_to_eight_bit_with_loss() {
    let samples =
        |n: usize| -> Vec<u16> { (0..n).map(|i| (i as u32 * 7919 % 65536) as u16).collect() };
    let le = |s: &[u16]| -> Vec<u8> { s.iter().flat_map(|v| v.to_le_bytes()).collect() };
    let to8 = |v: u16| -> u8 { ((u32::from(v) + 128) / 257) as u8 };
    let (gray, rg, rgba) = (samples(6), samples(12), samples(24));
    let expected_gray: Vec<u8> = gray.iter().map(|&v| to8(v)).collect();
    let expected_rg: Vec<u8> = rg
        .chunks(2)
        .flat_map(|p| [to8(p[0]), to8(p[1]), 0])
        .collect();
    let expected_rgba: Vec<u8> = rgba.iter().map(|&v| to8(v)).collect();

    let mut files = Vec::new();
    for (dxgi, stored) in [
        (56, &gray),
        (53, &gray),
        (35, &rg),
        (33, &rg),
        (11, &rgba),
        (9, &rgba),
    ] {
        let mut b = dx10(3, 2, dxgi, 3, 0, 1);
        b.extend(le(stored));
        files.push((format!("DXGI {dxgi}"), b));
    }
    // D3DFMT_A16B16G16R16, the legacy FourCC 36.
    let mut b = compressed(3, 2, &36u32.to_le_bytes());
    b.extend(le(&rgba));
    files.push(("FourCC 36".into(), b));
    // A 16-bit luminance mask (L16).
    let mut b = header(3, 2, DDPF_LUMINANCE, &[0; 4], 16, [0xffff, 0, 0, 0]);
    b.extend(le(&gray));
    files.push(("L16".into(), b));

    for (name, b) in files {
        let (surface, loss) = decode(&b).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(has_loss(&loss, BIT_DEPTH_REDUCED), "{name}: {loss}");
        let want: &[u8] = match name.as_str() {
            "DXGI 56" | "DXGI 53" | "L16" => &expected_gray,
            // R16G16 is red and green, not gray and alpha: blue is 0, as for BC5.
            "DXGI 35" | "DXGI 33" => &expected_rg,
            _ => &expected_rgba,
        };
        assert_eq!(
            surface.pixels_as(surface.color_type).unwrap(),
            want,
            "{name}"
        );
        let expected_type = match name.as_str() {
            "DXGI 56" | "DXGI 53" | "L16" => ColorType::Gray8,
            "DXGI 35" | "DXGI 33" => ColorType::Rgb8,
            _ => ColorType::Rgba8,
        };
        assert_eq!(surface.color_type, expected_type, "{name}");
    }

    // A2R10G10B10 masks: 10-bit fields are reduced to 8-bit with a reported loss.
    let mut b = header(
        1,
        1,
        DDPF_RGB | DDPF_ALPHAPIXELS,
        &[0; 4],
        32,
        [0x3ff0_0000, 0x000f_fc00, 0x3ff, 0xc000_0000],
    );
    b.extend((1023u32 << 20 | 512 << 10 | 1 | 3 << 30).to_le_bytes());
    let (surface, loss) = decode(&b).expect("A2R10G10B10");
    assert!(has_loss(&loss, BIT_DEPTH_REDUCED), "{loss}");
    assert_eq!(surface.color_type, ColorType::Rgba8);
    assert_eq!(surface.rgba8_pixels().unwrap(), &[255, 128, 0, 255]);

    // Fields of 8 bits or fewer still open at 8 bits without a depth loss.
    let mut b = header(
        1,
        1,
        DDPF_LUMINANCE | DDPF_ALPHAPIXELS,
        &[0; 4],
        16,
        [0xff, 0, 0, 0xff00],
    );
    b.extend([7, 9]);
    let (surface, loss) = decode(&b).expect("L8A8");
    assert!(loss.is_faithful());
    assert_eq!(surface.gray_alpha8_pixels().unwrap(), &[7, 9]);
}

#[test]
fn truncated_inputs_are_rejected_at_every_length() {
    let mut b = dx10(5, 3, 77, 3, 0, 1); // BC3_UNORM: two 16-byte blocks
    b.extend([0x5a; 32]);
    assert!(decode(&b).is_ok());
    for n in 0..b.len() {
        assert!(decode(&b[..n]).is_err(), "decoded {n} of {} bytes", b.len());
    }
    let mut b = header(3, 2, DDPF_RGB, &[0; 4], 24, [0xff_0000, 0xff00, 0xff, 0]);
    b.extend([7; 18]);
    assert!(decode(&b).is_ok());
    assert!(decode(&b[..b.len() - 1]).is_err(), "one byte short");

    // Truncated BC4 and BC5 blocks.
    let mut b = dx10(5, 5, 83, 3, 0, 1);
    b.extend([0x5a; 64]);
    assert!(decode(&b).is_ok());
    assert!(matches!(decode(&b[..b.len() - 1]), Err(Error::Format(_))));
    let mut b = compressed(5, 5, b"ATI1");
    b.extend([0x5a; 32]);
    assert!(decode(&b).is_ok());
    assert!(matches!(decode(&b[..b.len() - 1]), Err(Error::Format(_))));
}

#[test]
fn bogus_sizes_and_pixel_formats_are_rejected() {
    // Huge dimensions are refused before anything is allocated.
    let mut huge = compressed(u32::MAX, u32::MAX, b"DXT1");
    huge.extend([0; 8]);
    assert!(matches!(decode(&huge), Err(Error::LimitsExceeded(_))));
    assert!(decode(&compressed(0, 4, b"DXT1")).is_err(), "zero width");

    let mut bad_size = compressed(4, 4, b"DXT1");
    bad_size[4..8].copy_from_slice(&100u32.to_le_bytes());
    bad_size.extend([0; 8]);
    assert!(matches!(decode(&bad_size), Err(Error::Format(_))));

    for (bits, masks) in [
        (12u32, [0xf00u32, 0xf0, 0xf, 0]),  // not a whole number of bytes
        (16, [0xff_0000, 0xff00, 0xff, 0]), // a mask wider than the pixel
        (32, [0xf0f, 0xf0f0, 0xf_0000, 0]), // a mask with a gap
        (32, [0, 0, 0, 0]),                 // no colour at all
        (0, [0xff, 0xff00, 0xff_0000, 0]),  // zero bits per pixel
    ] {
        let mut b = header(1, 1, DDPF_RGB, &[0; 4], bits, masks);
        b.extend([0; 4]);
        assert!(decode(&b).is_err(), "{bits} bits, masks {masks:x?}");
    }
    let mut no_format = header(1, 1, 0, &[0; 4], 32, [0xff, 0xff00, 0xff_0000, 0]);
    no_format.extend([0; 4]);
    assert!(matches!(decode(&no_format), Err(Error::Unsupported(_))));
    assert!(matches!(decode(b"not a dds file"), Err(Error::Format(_))));
    assert!(matches!(decode(b"DDS "), Err(Error::Format(_))));
}

#[test]
fn encode_uncompressed_round_trips_all_layouts() {
    let mut gray_alpha = Vec::new();
    for i in 0u8..12 {
        gray_alpha.extend_from_slice(&[i * 5, i * 20]);
    }
    let surfaces = vec![
        Surface::from_gray8(4, 3, (0..12).map(|i| i as u8 * 7).collect()).expect("gray8"),
        Surface::from_gray_alpha8(4, 3, gray_alpha).expect("ga8"),
        sample_rgb(5, 4),
        Surface::from_rgba8(
            5,
            4,
            (0..20)
                .flat_map(|i| [i as u8 * 3, i as u8 * 5, i as u8 * 7, 255 - i as u8 * 4])
                .collect(),
        )
        .expect("rgba8"),
    ];
    for surface in surfaces {
        let (bytes, loss) = encode(&surface, &EncodeOptions::default()).expect("encode");
        assert!(loss.is_faithful(), "{loss}");
        assert_eq!(&bytes[..4], b"DDS ");
        assert_eq!(
            u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
            124
        );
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
fn encode_reports_layout_and_metadata_losses() {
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
    let (back, _) = decode(&bytes).expect("decode");
    assert_eq!(
        back.rgb8_pixels().unwrap(),
        &[0x12, 0x56, 0x9a, 0xff, 0x80, 0x11]
    );

    let cmyk = Surface::from_cmyk8(2, 1, vec![0, 0, 0, 0, 255, 0, 0, 0]).expect("cmyk");
    let (bytes, loss) = encode(&cmyk, &EncodeOptions::default()).expect("encode cmyk");
    assert!(has_loss(&loss, COLORSPACE_CONVERTED), "{loss}");
    let (back, _) = decode(&bytes).expect("decode");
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
    let (back, _) = decode(&bytes).expect("decode");
    assert_eq!(back.color_type, ColorType::Rgba8);
    assert_eq!(
        back.rgba8_pixels().unwrap(),
        &[255, 0, 0, 255, 0, 255, 0, 0]
    );

    let with_icc = sample_rgb(2, 2).with_icc_profile(IccProfile::new(vec![1, 2, 3]));
    let (_, loss) = encode(&with_icc, &EncodeOptions::default()).expect("encode icc");
    assert!(has_loss(&loss, METADATA_DROPPED), "{loss}");

    let wide = Surface::from_rgb8(20_000, 1, vec![0; 60_000]).expect("wide");
    assert!(matches!(
        encode(&wide, &EncodeOptions::default()),
        Err(Error::LimitsExceeded(_))
    ));
}

#[test]
fn dds_model_projects_to_and_from_a_surface() {
    let surface = sample_rgb(6, 4);
    let model = Dds::from_surface(&surface).expect("from_surface");
    assert_eq!((model.width, model.height), (6, 4));
    assert_eq!(model.color_type, ColorType::Rgb8);
    assert_eq!(model.compression, DdsCompression::None);
    let back = model.to_surface().expect("to_surface");
    assert_eq!(back.rgb8_pixels().unwrap(), surface.rgb8_pixels().unwrap());

    let rgba = Surface::from_rgba8(3, 2, (0..24).map(|i| i as u8).collect()).expect("rgba8");
    let model = Dds::from_surface(&rgba).expect("from_surface rgba");
    assert_eq!(model.color_type, ColorType::Rgba8);
    assert_eq!(
        model.to_surface().expect("surface").rgba8_pixels().unwrap(),
        rgba.rgba8_pixels().unwrap()
    );

    let gray = Surface::from_gray8(3, 2, vec![1, 2, 3, 4, 5, 6]).expect("gray8");
    let model = Dds::from_surface(&gray).expect("from_surface gray");
    assert_eq!(model.color_type, ColorType::Gray8);
    assert_eq!(
        model.to_surface().expect("surface").gray8_pixels().unwrap(),
        gray.gray8_pixels().unwrap()
    );
}

#[test]
fn format_constants_and_caps_are_exposed() {
    assert_eq!(eikopixel_dds::FORMAT_NAME, "DDS");
    assert_eq!(eikopixel_dds::FORMAT_MIME_TYPE, "image/vnd-ms.dds");
    assert_eq!(eikopixel_dds::FORMAT_EXTENSIONS, &["dds"]);
    let caps = eikopixel_dds::caps();
    assert!(caps.read && caps.write);
    assert!(caps.alpha);
    assert!(!caps.lossy);
    assert_eq!(
        caps.color_types,
        &[
            ColorType::Gray8,
            ColorType::GrayAlpha8,
            ColorType::Rgb8,
            ColorType::Rgba8
        ]
    );
    assert_eq!(DdsCompression::Bc3.name(), "bc3");
    let rgb16 = Surface::from_rgb16(1, 1, vec![0, 1, 2, 3, 4, 5]).expect("rgb16");
    let report = eikopixel_dds::fidelity_warnings(&rgb16);
    assert!(has_loss(&report, BIT_DEPTH_REDUCED), "{report}");
}
