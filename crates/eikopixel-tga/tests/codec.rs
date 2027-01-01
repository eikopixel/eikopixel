//! Codec tests for the TGA crate over real encoded bytes and generated
//! surfaces.
//!
//! Tests marked "ported" are adapted from `craft-image-codecs`
//! (`crates/image-codecs/tests/it/tga.rs` and
//! `crates/image-codecs/src/codecs/tga.rs` in craft-libs), Copyright (c) 2026
//! ArtCraft Team and the craft-libs contributors, licensed MIT OR Apache-2.0.
//! See the repository `NOTICE`.

use eikopixel::{ColorType, FromSurface, IccProfile, PaletteEntry, Surface, ToSurface};
use eikopixel_tga::loss::{has_loss, BIT_DEPTH_REDUCED, COLORSPACE_CONVERTED, METADATA_DROPPED};
use eikopixel_tga::{decode, encode, EncodeOptions, Error, Tga};

fn sample_surface(width: u32, height: u32, color_type: ColorType) -> Surface {
    let channels = color_type.channels();
    let mut data = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let v = match x {
                _ if x < 150 => 40u8,
                _ if x % 3 == 0 => (x * 7 + y * 13) as u8,
                _ => 200,
            };
            let px = [v, v.wrapping_add(y as u8), v ^ 0x5a, 255 - v];
            data.extend_from_slice(&px[..channels]);
        }
    }
    match color_type {
        ColorType::Gray8 => Surface::from_gray8(width, height, data),
        ColorType::GrayAlpha8 => Surface::from_gray_alpha8(width, height, data),
        ColorType::Rgb8 => Surface::from_rgb8(width, height, data),
        ColorType::Rgba8 => Surface::from_rgba8(width, height, data),
        _ => unreachable!(),
    }
    .expect("surface")
}

fn header(width: u16, height: u16, image_type: u8, bpp: u8, descriptor: u8) -> Vec<u8> {
    let mut b = vec![0u8; 18];
    b[2] = image_type;
    b[12..14].copy_from_slice(&width.to_le_bytes());
    b[14..16].copy_from_slice(&height.to_le_bytes());
    b[16] = bpp;
    b[17] = descriptor;
    b
}

/// The packets of a run-length encoded Targa body, as (pixels, is a run),
/// from just after the 18-byte header (no image ID or colour map) up to
/// `pixels` pixels.
fn packets(file: &[u8], bpp: usize, pixels: usize) -> Vec<(usize, bool)> {
    let mut at = 18;
    let mut seen = 0;
    let mut out = Vec::new();
    while seen < pixels {
        let head = file[at];
        let count = usize::from(head & 0x7f) + 1;
        let run = head & 0x80 != 0;
        at += 1 + if run { bpp } else { count * bpp };
        seen += count;
        out.push((count, run));
    }
    out
}

#[test]
fn decode_uncompressed_24_bit_bgr_bottom_up() {
    // 2x2: top row red, green; bottom row blue, white. Stored bottom-up BGR.
    let mut bytes = header(2, 2, 2, 24, 0x00);
    bytes.extend_from_slice(&[
        255, 0, 0, // blue
        255, 255, 255, // white
        0, 0, 255, // red
        0, 255, 0, // green
    ]);
    let (surface, loss) = decode(&bytes).expect("decode 24-bit TGA");
    assert!(loss.is_faithful());
    assert_eq!(surface.color_type, ColorType::Rgb8);
    assert_eq!(
        surface.rgb8_pixels().unwrap(),
        &[255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255]
    );
}

#[test]
fn decode_uncompressed_32_bit_bgra_and_gray_layouts() {
    let mut bytes = header(2, 1, 2, 32, 0x28);
    bytes.extend_from_slice(&[3, 2, 1, 4, 252, 251, 250, 253]);
    let (surface, _) = decode(&bytes).expect("decode 32-bit TGA");
    assert_eq!(surface.color_type, ColorType::Rgba8);
    assert_eq!(
        surface.rgba8_pixels().unwrap(),
        &[1, 2, 3, 4, 250, 251, 252, 253]
    );

    let mut bytes = header(2, 1, 3, 8, 0x20);
    bytes.extend_from_slice(&[10, 200]);
    let (surface, _) = decode(&bytes).expect("decode gray TGA");
    assert_eq!(surface.color_type, ColorType::Gray8);
    assert_eq!(surface.gray8_pixels().unwrap(), &[10, 200]);

    let mut bytes = header(2, 1, 3, 16, 0x28);
    bytes.extend_from_slice(&[10, 128, 20, 255]);
    let (surface, _) = decode(&bytes).expect("decode gray+alpha TGA");
    assert_eq!(surface.color_type, ColorType::GrayAlpha8);
    assert_eq!(surface.gray_alpha8_pixels().unwrap(), &[10, 128, 20, 255]);
}

#[test]
fn decode_15_and_16_bit_true_color() {
    // 15-bit: 5 bits per channel. Red = 31 << 10.
    let mut bytes = header(1, 1, 2, 15, 0x20);
    bytes.extend_from_slice(&(31u16 << 10).to_le_bytes());
    let (surface, _) = decode(&bytes).expect("decode 15-bit TGA");
    assert_eq!(surface.color_type, ColorType::Rgb8);
    assert_eq!(surface.rgb8_pixels().unwrap(), &[255, 0, 0]);

    // 16-bit with an alpha bit: bit 15 is 1-bit transparency.
    let mut bytes = header(2, 1, 2, 16, 0x21);
    bytes.extend_from_slice(&0x001fu16.to_le_bytes()); // blue, alpha 0
    bytes.extend_from_slice(&0x801fu16.to_le_bytes()); // blue, alpha 1
    let (surface, _) = decode(&bytes).expect("decode 16-bit TGA");
    assert_eq!(surface.color_type, ColorType::Rgba8);
    assert_eq!(
        surface.rgba8_pixels().unwrap(),
        &[0, 0, 255, 0, 0, 0, 255, 255]
    );

    // Without alpha attribute bits, a 16-bit pixel is opaque RGB.
    let mut bytes = header(1, 1, 2, 16, 0x20);
    bytes.extend_from_slice(&0x001fu16.to_le_bytes());
    let (surface, _) = decode(&bytes).expect("decode 16-bit RGB TGA");
    assert_eq!(surface.color_type, ColorType::Rgb8);
    assert_eq!(surface.rgb8_pixels().unwrap(), &[0, 0, 255]);
}

#[test]
fn decode_rle_true_color_and_grayscale() {
    // 4x1: one run packet of four red pixels, top-left origin.
    let mut bytes = header(4, 1, 10, 24, 0x20);
    bytes.push(0x83);
    bytes.extend_from_slice(&[0, 0, 255]);
    let (surface, _) = decode(&bytes).expect("decode RLE TGA");
    assert_eq!(surface.color_type, ColorType::Rgb8);
    assert_eq!(surface.rgb8_pixels().unwrap(), &[255, 0, 0].repeat(4));

    // 2x1 RLE grayscale: a raw packet of two distinct gray values.
    let mut bytes = header(2, 1, 11, 8, 0x20);
    bytes.push(0x01);
    bytes.extend_from_slice(&[7, 9]);
    let (surface, _) = decode(&bytes).expect("decode RLE gray TGA");
    assert_eq!(surface.color_type, ColorType::Gray8);
    assert_eq!(surface.gray8_pixels().unwrap(), &[7, 9]);

    // RLE 32-bit BGRA, one run.
    let mut bytes = header(2, 1, 10, 32, 0x28);
    bytes.push(0x81);
    bytes.extend_from_slice(&[10, 20, 30, 40]);
    let (surface, _) = decode(&bytes).expect("decode RLE 32-bit TGA");
    assert_eq!(surface.color_type, ColorType::Rgba8);
    assert_eq!(surface.rgba8_pixels().unwrap(), &[30, 20, 10, 40].repeat(2));
}

#[test]
fn decode_color_mapped_images() {
    // 24-bit colour map: entry 0 red, entry 1 green, indexed 8-bit.
    let mut bytes = header(2, 1, 1, 8, 0x20);
    bytes[1] = 1; // color map type
    bytes[5..7].copy_from_slice(&2u16.to_le_bytes()); // map length
    bytes[7] = 24; // map entry size
    bytes.extend_from_slice(&[0, 0, 255, 0, 255, 0]); // BGR entries
    bytes.extend_from_slice(&[0, 1]);
    let (surface, loss) = decode(&bytes).expect("decode color-mapped TGA");
    assert!(loss.is_faithful());
    assert_eq!(surface.color_type, ColorType::Rgb8);
    assert_eq!(surface.rgb8_pixels().unwrap(), &[255, 0, 0, 0, 255, 0]);

    // 32-bit colour map keeps alpha.
    let mut bytes = header(2, 1, 1, 8, 0x20);
    bytes[1] = 1;
    bytes[5..7].copy_from_slice(&2u16.to_le_bytes());
    bytes[7] = 32;
    bytes.extend_from_slice(&[0, 0, 255, 128, 0, 255, 0, 255]);
    bytes.extend_from_slice(&[0, 1]);
    let (surface, _) = decode(&bytes).expect("decode RGBA color-mapped TGA");
    assert_eq!(surface.color_type, ColorType::Rgba8);
    assert_eq!(
        surface.rgba8_pixels().unwrap(),
        &[255, 0, 0, 128, 0, 255, 0, 255]
    );

    // RLE color-mapped, top-right origin: two pixels stored right-to-left.
    let mut bytes = header(2, 1, 9, 8, 0x30);
    bytes[1] = 1;
    bytes[5..7].copy_from_slice(&2u16.to_le_bytes());
    bytes[7] = 24;
    bytes.extend_from_slice(&[0, 0, 255, 0, 255, 0]);
    bytes.push(0x01);
    bytes.extend_from_slice(&[1, 0]);
    let (surface, _) = decode(&bytes).expect("decode RLE color-mapped TGA");
    assert_eq!(surface.rgb8_pixels().unwrap(), &[255, 0, 0, 0, 255, 0]);
}

#[test]
fn decode_honors_top_right_origin_and_skips_image_id() {
    // 2x2 true-color with a 2-byte image ID, top-left origin.
    let mut bytes = header(2, 2, 2, 24, 0x20);
    bytes[0] = 2;
    bytes.extend_from_slice(b"ID");
    for px in [[0u8, 0, 255], [0, 255, 0], [255, 0, 0], [255, 255, 255]] {
        bytes.extend_from_slice(&px);
    }
    let (surface, loss) = decode(&bytes).expect("decode with image ID");
    assert!(has_loss(&loss, METADATA_DROPPED), "{loss}");
    assert_eq!(
        surface.rgb8_pixels().unwrap(),
        &[255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255]
    );

    // Top-right origin: stored order is right-to-left.
    let mut bytes = header(2, 1, 2, 24, 0x30);
    bytes.extend_from_slice(&[0, 255, 0, 0, 0, 255]); // stored: green, red
    let (surface, _) = decode(&bytes).expect("decode top-right TGA");
    assert_eq!(surface.rgb8_pixels().unwrap(), &[255, 0, 0, 0, 255, 0]);
}

#[test]
fn encode_rle_round_trips_all_native_layouts() {
    for color_type in [
        ColorType::Gray8,
        ColorType::GrayAlpha8,
        ColorType::Rgb8,
        ColorType::Rgba8,
    ] {
        for (w, h) in [(1, 1), (300, 4), (129, 3), (5, 130)] {
            let surface = sample_surface(w, h, color_type);
            let (file, loss) = encode(&surface, &EncodeOptions::default()).expect("encode");
            assert!(loss.is_faithful(), "{color_type:?}: {loss}");
            let (back, loss) = decode(&file).expect("decode");
            assert!(loss.is_faithful(), "{color_type:?}: {loss}");
            assert_eq!((back.width, back.height), (w, h), "{color_type:?} {w}x{h}");
            assert_eq!(back.color_type, color_type, "{color_type:?} {w}x{h}");
            assert_eq!(
                back.pixels_as(color_type).unwrap(),
                surface.pixels_as(color_type).unwrap(),
                "{color_type:?} {w}x{h}"
            );
        }
    }
}

#[test]
fn encode_uncompressed_round_trips() {
    let options = EncodeOptions { rle: false };
    for color_type in [
        ColorType::Gray8,
        ColorType::GrayAlpha8,
        ColorType::Rgb8,
        ColorType::Rgba8,
    ] {
        let surface = sample_surface(7, 5, color_type);
        let (file, loss) = encode(&surface, &options).expect("encode");
        assert!(loss.is_faithful(), "{color_type:?}: {loss}");
        assert_eq!(
            file[2],
            if color_type == ColorType::Gray8 || color_type == ColorType::GrayAlpha8 {
                3
            } else {
                2
            }
        );
        let (back, _) = decode(&file).expect("decode");
        assert_eq!(back.color_type, color_type);
        assert_eq!(
            back.pixels_as(color_type).unwrap(),
            surface.pixels_as(color_type).unwrap()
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
    let (file, loss) = encode(&rgb16, &EncodeOptions::default()).expect("encode rgb16");
    assert!(has_loss(&loss, BIT_DEPTH_REDUCED), "{loss}");
    let (back, _) = decode(&file).expect("decode");
    assert_eq!(
        back.rgb8_pixels().unwrap(),
        &[0x12, 0x56, 0x9a, 0xff, 0x80, 0x11]
    );

    let cmyk = Surface::from_cmyk8(2, 1, vec![0, 0, 0, 0, 255, 0, 0, 0]).expect("cmyk");
    let (file, loss) = encode(&cmyk, &EncodeOptions::default()).expect("encode cmyk");
    assert!(has_loss(&loss, COLORSPACE_CONVERTED), "{loss}");
    let (back, _) = decode(&file).expect("decode");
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
    let (file, loss) = encode(&indexed, &EncodeOptions::default()).expect("encode indexed");
    assert!(loss.is_faithful(), "{loss}");
    let (back, _) = decode(&file).expect("decode");
    assert_eq!(back.color_type, ColorType::Rgba8);
    assert_eq!(
        back.rgba8_pixels().unwrap(),
        &[255, 0, 0, 255, 0, 255, 0, 0]
    );

    let with_icc =
        sample_surface(2, 2, ColorType::Rgb8).with_icc_profile(IccProfile::new(vec![1, 2, 3]));
    let (_, loss) = encode(&with_icc, &EncodeOptions::default()).expect("encode icc");
    assert!(has_loss(&loss, METADATA_DROPPED), "{loss}");
}

#[test]
fn truncation_and_hostile_inputs_are_rejected() {
    let surface = sample_surface(9, 7, ColorType::Rgba8);
    let (file, _) = encode(&surface, &EncodeOptions::default()).expect("encode");
    for cut in 0..file.len() {
        // Any prefix shorter than the 18-byte header, or missing pixels, fails.
        if cut < 18 || cut < file.len() - 26 {
            assert!(decode(&file[..cut]).is_err(), "truncated at {cut}");
        }
    }

    assert!(matches!(decode(&[]), Err(Error::Format(_))));
    assert!(matches!(
        decode(&header(1, 1, 0, 24, 0)),
        Err(Error::Unsupported(_))
    ));
    // Reserved descriptor bits.
    assert!(matches!(
        decode(&header(1, 1, 2, 24, 0xc0)),
        Err(Error::Format(_))
    ));
    // Unsupported depth for true-color.
    assert!(matches!(
        decode(&header(1, 1, 2, 12, 0)),
        Err(Error::Unsupported(_))
    ));
    // Dimensions beyond the crate limit.
    let mut big = header(1, 1, 2, 24, 0);
    big[12..14].copy_from_slice(&20_000u16.to_le_bytes());
    big[14..16].copy_from_slice(&1u16.to_le_bytes());
    assert!(matches!(decode(&big), Err(Error::LimitsExceeded(_))));
    // Colour-mapped image without a map.
    assert!(matches!(
        decode(&header(1, 1, 1, 8, 0)),
        Err(Error::Format(_))
    ));
    // Truncated pixel data.
    let mut short = header(2, 2, 2, 24, 0);
    short.extend_from_slice(&[0; 3]);
    assert!(matches!(decode(&short), Err(Error::Format(_))));
    // RLE run overruns the image.
    let mut overrun = header(2, 1, 10, 24, 0x20);
    overrun.push(0x82); // 3 pixels in a 2-pixel image
    overrun.extend_from_slice(&[0, 0, 0]);
    assert!(matches!(decode(&overrun), Err(Error::Format(_))));
    // Truncated RLE packet.
    let mut truncated = header(2, 1, 10, 24, 0x20);
    truncated.push(0x81);
    truncated.extend_from_slice(&[0, 0]);
    assert!(matches!(decode(&truncated), Err(Error::Format(_))));
    // Colour map index out of range.
    let mut bad_index = header(1, 1, 1, 8, 0x20);
    bad_index[1] = 1;
    bad_index[5..7].copy_from_slice(&1u16.to_le_bytes());
    bad_index[7] = 24;
    bad_index.extend_from_slice(&[0, 0, 255]);
    bad_index.push(5);
    assert!(matches!(decode(&bad_index), Err(Error::Format(_))));
    // Image ID longer than the stream.
    let mut id = header(1, 1, 2, 24, 0x20);
    id[0] = 200;
    assert!(matches!(decode(&id), Err(Error::Format(_))));

    let wide = Surface::from_rgb8(20_000, 1, vec![0; 60_000]).expect("wide surface");
    assert!(matches!(
        encode(&wide, &EncodeOptions::default()),
        Err(Error::LimitsExceeded(_))
    ));
}

#[test]
fn tga_model_projects_to_and_from_a_surface() {
    let surface = sample_surface(6, 4, ColorType::Rgb8);
    let model = Tga::from_surface(&surface).expect("from_surface");
    assert_eq!((model.width, model.height), (6, 4));
    assert_eq!(model.color_type, ColorType::Rgb8);
    let back = model.to_surface().expect("to_surface");
    assert_eq!(back.rgb8_pixels().unwrap(), surface.rgb8_pixels().unwrap());

    let rgba = sample_surface(5, 3, ColorType::Rgba8);
    let model = Tga::from_surface(&rgba).expect("from_surface rgba");
    assert_eq!(
        model.to_surface().expect("surface").rgba8_pixels().unwrap(),
        rgba.rgba8_pixels().unwrap()
    );

    let png = sample_surface(4, 2, ColorType::Gray8);
    let model = Tga::from_surface(&png).expect("from_surface gray");
    assert_eq!(model.color_type, ColorType::Gray8);
}

#[test]
fn format_constants_and_caps_are_exposed() {
    assert_eq!(eikopixel_tga::FORMAT_NAME, "TGA");
    assert_eq!(eikopixel_tga::FORMAT_MIME_TYPE, "image/x-tga");
    assert!(eikopixel_tga::FORMAT_EXTENSIONS.contains(&"tga"));
    let caps = eikopixel_tga::caps();
    assert!(caps.read && caps.write);
    assert!(caps.alpha);
    assert!(!caps.lossy);
    assert!(caps.color_types.contains(&ColorType::Rgba8));
    // A 16-bit surface predicts a depth reduction.
    let rgb16 = Surface::from_rgb16(1, 1, vec![0, 1, 2, 3, 4, 5]).expect("rgb16");
    let report = eikopixel_tga::fidelity_warnings(&rgb16);
    assert!(has_loss(&report, BIT_DEPTH_REDUCED), "{report}");
}

// ---------------------------------------------------------------------------
// Ported from craft-image-codecs tests/it/tga.rs (MIT OR Apache-2.0)
// ---------------------------------------------------------------------------

#[test]
fn rle_packets_end_with_their_scanline() {
    for color_type in [
        ColorType::Gray8,
        ColorType::GrayAlpha8,
        ColorType::Rgb8,
        ColorType::Rgba8,
    ] {
        let (w, h) = (300u32, 4u32);
        let surface = sample_surface(w, h, color_type);
        let (file, _) = encode(&surface, &EncodeOptions::default()).unwrap();
        let bpp = color_type.channels();
        let mut col = 0;
        for (count, _) in packets(&file, bpp, (w * h) as usize) {
            assert!(
                count <= 128,
                "{color_type:?}: a packet holds at most 128 pixels"
            );
            assert!(
                col + count <= w as usize,
                "{color_type:?}: a packet runs from column {col} past the row's end"
            );
            col = (col + count) % w as usize;
        }
        // A solid image is one run per row (three packets of 128, 128 and 44), not one long run.
        let solid = match color_type {
            ColorType::Gray8 => Surface::from_gray8(w, h, vec![90; (w * h) as usize]),
            ColorType::GrayAlpha8 => {
                Surface::from_gray_alpha8(w, h, vec![90; (w * h) as usize * 2])
            }
            ColorType::Rgb8 => Surface::from_rgb8(w, h, vec![90; (w * h) as usize * 3]),
            ColorType::Rgba8 => Surface::from_rgba8(w, h, vec![90; (w * h) as usize * 4]),
            _ => unreachable!(),
        }
        .unwrap();
        let (file, _) = encode(&solid, &EncodeOptions::default()).unwrap();
        let p = packets(&file, bpp, (w * h) as usize);
        assert_eq!(p.len(), 3 * h as usize, "{color_type:?}");
        assert!(p.iter().all(|&(_, run)| run));
    }
}

#[test]
fn the_file_is_bottom_up_rle_with_its_alpha_bits_and_the_tga2_footer() {
    let mut data = vec![0u8; 2 * 2 * 4];
    for (i, px) in data.chunks_exact_mut(4).enumerate() {
        let color = if i < 2 {
            [255, 0, 0, 255]
        } else {
            [0, 0, 255, 255]
        };
        px.copy_from_slice(&color);
    }
    let surface = Surface::from_rgba8(2, 2, data).unwrap();
    let (file, _) = encode(&surface, &EncodeOptions::default()).unwrap();
    assert_eq!(file[2], 10, "run-length true colour");
    assert_eq!(
        (file[16], file[17]),
        (32, 8),
        "32 bits per pixel, 8 alpha bits, bottom-left origin"
    );
    // The first stored row is the bottom one: a run of two blue pixels, in BGRA.
    assert_eq!(&file[18..23], &[0x81, 255, 0, 0, 255]);
    assert!(file.ends_with(b"TRUEVISION-XFILE.\0"));
    let gray = Surface::from_gray8(2, 1, vec![1, 2]).unwrap();
    let (file, _) = encode(&gray, &EncodeOptions::default()).unwrap();
    assert_eq!(
        (file[2], file[16], file[17]),
        (11, 8, 0),
        "run-length grayscale, no alpha bits"
    );
}

#[test]
fn every_layout_reads_back_exactly() {
    for color_type in [
        ColorType::Gray8,
        ColorType::GrayAlpha8,
        ColorType::Rgb8,
        ColorType::Rgba8,
    ] {
        for (w, h) in [(1, 1), (300, 4), (129, 3), (5, 130)] {
            let surface = sample_surface(w, h, color_type);
            let (file, _) = encode(&surface, &EncodeOptions::default()).unwrap();
            let (back, _) = decode(&file).unwrap();
            assert_eq!((back.width, back.height), (w, h), "{color_type:?} {w}x{h}");
            assert_eq!(back.color_type, color_type, "{color_type:?} {w}x{h}");
            assert_eq!(
                back.pixels_as(color_type).unwrap(),
                surface.pixels_as(color_type).unwrap(),
                "{color_type:?} {w}x{h}"
            );
        }
    }
}
