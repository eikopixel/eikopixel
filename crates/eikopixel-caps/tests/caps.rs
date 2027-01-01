//! Codec capability and fidelity-warning tests over the workspace codecs.

use eikopixel::{
    AnnotatedSurface, ColorType, FidelityWarning, IccProfile, PaletteEntry, Surface,
    SurfaceMetadata,
};
use eikopixel_caps::{
    caps, detect, fidelity_warning_list, fidelity_warnings, fidelity_warnings_with_metadata,
    from_extension, from_name, Format,
};

fn rgba8(pixels: Vec<u8>) -> Surface {
    let count = pixels.len() / 4;
    Surface::from_rgba8(count as u32, 1, pixels).expect("rgba8")
}

fn has_code(report: &eikopixel::LossReport, code: &str) -> bool {
    report
        .losses()
        .iter()
        .any(|entry| entry == code || entry.starts_with(&format!("{code}:")))
}

#[test]
fn every_format_declares_names_extensions_mime_and_caps() {
    assert_eq!(Format::ALL.len(), 14);
    for format in Format::ALL {
        assert!(!format.name().is_empty(), "{format:?}");
        assert!(format.mime_type().starts_with("image/"), "{format:?}");
        let extensions = format.extensions();
        assert!(!extensions.is_empty(), "{format:?}");
        for extension in extensions {
            assert_eq!(*extension, extension.to_ascii_lowercase(), "{format:?}");
            assert!(!extension.contains('.'), "{format:?}");
        }
        assert_eq!(from_extension(extensions[0]), Some(format), "{format:?}");
        assert_eq!(from_name(format.name()), Some(format), "{format:?}");
        let declared = caps(format);
        assert_eq!(declared, format.caps());
        assert!(declared.read && declared.write, "{format:?}");
        assert!(!declared.color_types.is_empty(), "{format:?}");
        // A format that declares alpha carries at least one alpha layout.
        let layouts_have_alpha = declared.color_types.iter().any(|color_type| {
            matches!(
                color_type,
                ColorType::Rgba8
                    | ColorType::Rgba16
                    | ColorType::GrayAlpha8
                    | ColorType::GrayAlpha16
                    | ColorType::Indexed8
            )
        });
        assert_eq!(declared.alpha, layouts_have_alpha, "{format:?}");
    }
    // Extension lookup is case-insensitive and accepts a path.
    assert_eq!(from_extension("photo.JPG"), Some(Format::Jpeg));
    assert_eq!(from_extension("./dir/icon.TGA"), Some(Format::Tga));
    assert_eq!(from_extension("no-such-ext"), None);
    assert_eq!(from_name("qoi"), Some(Format::Qoi));
    assert_eq!(from_name("unknown"), None);
}

#[test]
fn codec_crate_constants_match_the_matrix() {
    assert_eq!(eikopixel_pnm::FORMAT_NAME, Format::Pnm.name());
    assert_eq!(eikopixel_pnm::FORMAT_EXTENSIONS, Format::Pnm.extensions());
    assert_eq!(eikopixel_pnm::FORMAT_MIME_TYPE, Format::Pnm.mime_type());
    assert_eq!(eikopixel_pnm::CAPS, caps(Format::Pnm));

    assert_eq!(eikopixel_tga::FORMAT_NAME, Format::Tga.name());
    assert_eq!(eikopixel_tga::FORMAT_EXTENSIONS, Format::Tga.extensions());
    assert_eq!(eikopixel_tga::FORMAT_MIME_TYPE, Format::Tga.mime_type());
    assert_eq!(eikopixel_tga::CAPS, caps(Format::Tga));

    assert_eq!(eikopixel_qoi::FORMAT_NAME, Format::Qoi.name());
    assert_eq!(eikopixel_qoi::FORMAT_EXTENSIONS, Format::Qoi.extensions());
    assert_eq!(eikopixel_qoi::FORMAT_MIME_TYPE, Format::Qoi.mime_type());
    assert_eq!(eikopixel_qoi::CAPS, caps(Format::Qoi));

    assert_eq!(eikopixel_dds::FORMAT_NAME, Format::Dds.name());
    assert_eq!(eikopixel_dds::FORMAT_EXTENSIONS, Format::Dds.extensions());
    assert_eq!(eikopixel_dds::FORMAT_MIME_TYPE, Format::Dds.mime_type());
    assert_eq!(eikopixel_dds::CAPS, caps(Format::Dds));
}

#[test]
fn fidelity_warnings_predict_layout_depth_and_colour_losses() {
    // Lossless formats keep their native layouts.
    let rgb16 =
        Surface::from_rgb16(2, 1, vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]).expect("rgb16");
    assert!(fidelity_warnings(&rgb16, Format::Pnm).is_faithful());
    assert!(has_code(
        &fidelity_warnings(&rgb16, Format::Tga),
        "bit_depth_reduced"
    ));
    assert!(has_code(
        &fidelity_warnings(&rgb16, Format::Qoi),
        "bit_depth_reduced"
    ));
    assert!(has_code(
        &fidelity_warnings(&rgb16, Format::Dds),
        "bit_depth_reduced"
    ));
    assert!(fidelity_warnings(&rgb16, Format::Png).is_faithful());

    // 8-bit alpha surfaces stay faithful in TGA, QOI and DDS.
    let translucent = rgba8(vec![1, 2, 3, 200]);
    for format in [
        Format::Pnm,
        Format::Tga,
        Format::Qoi,
        Format::Dds,
        Format::Png,
    ] {
        assert!(
            fidelity_warnings(&translucent, format).is_faithful(),
            "{format:?}"
        );
    }

    // JPEG drops translucent alpha and is lossy.
    let report = fidelity_warnings(&translucent, Format::Jpeg);
    assert!(has_code(&report, "alpha_dropped"), "{report}");
    assert!(has_code(&report, "lossy_compression"), "{report}");

    // An opaque RGBA surface loses nothing to JPEG except its lossy encoding.
    let opaque = rgba8(vec![1, 2, 3, 255]);
    let report = fidelity_warnings(&opaque, Format::Jpeg);
    assert!(!has_code(&report, "alpha_dropped"), "{report}");
    assert!(has_code(&report, "lossy_compression"), "{report}");

    // CMYK is native in PNM, TIFF and JPEG; converted elsewhere.
    let cmyk = Surface::from_cmyk8(1, 1, vec![10, 20, 30, 40]).expect("cmyk");
    assert!(fidelity_warnings(&cmyk, Format::Pnm).is_faithful());
    assert!(fidelity_warnings(&cmyk, Format::Tiff).is_faithful());
    assert!(has_code(
        &fidelity_warnings(&cmyk, Format::Tga),
        "colorspace_converted"
    ));
    assert!(has_code(
        &fidelity_warnings(&cmyk, Format::Qoi),
        "colorspace_converted"
    ));

    // GIF always quantises to a palette and binarises semi-transparent alpha.
    let report = fidelity_warnings(&translucent, Format::Gif);
    assert!(has_code(&report, "palette_quantisation"), "{report}");
    assert!(has_code(&report, "alpha_binarized"), "{report}");

    // AVIF and HEIC are lossy and reduce 16-bit surfaces.
    let report = fidelity_warnings(&rgb16, Format::Avif);
    assert!(has_code(&report, "lossy_compression"), "{report}");
    assert!(has_code(&report, "bit_depth_reduced"), "{report}");
    let report = fidelity_warnings(&rgb16, Format::Heic);
    assert!(has_code(&report, "lossy_compression"), "{report}");
}

#[test]
fn palette_and_gray_layouts_predict_faithful_expansion() {
    let opaque_palette = vec![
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
    let indexed = Surface::from_indexed8(2, 1, vec![0, 1], opaque_palette).expect("indexed");
    assert!(fidelity_warnings(&indexed, Format::Qoi).is_faithful());
    assert!(fidelity_warnings(&indexed, Format::Tga).is_faithful());
    assert!(fidelity_warnings(&indexed, Format::Dds).is_faithful());

    let translucent_palette = vec![PaletteEntry {
        red: 255,
        green: 0,
        blue: 0,
        alpha: 128,
    }];
    let indexed_alpha =
        Surface::from_indexed8(1, 1, vec![0], translucent_palette).expect("indexed alpha");
    assert!(fidelity_warnings(&indexed_alpha, Format::Qoi).is_faithful());
    let report = fidelity_warnings(&indexed_alpha, Format::Jpeg);
    assert!(has_code(&report, "alpha_dropped"), "{report}");
    // An indexed target stores the palette alpha, so DIB keeps it without loss.
    assert!(fidelity_warnings(&indexed_alpha, Format::Dib).is_faithful());

    // Gray expands to RGB without loss where only RGB is stored.
    let gray = Surface::from_gray8(2, 1, vec![4, 8]).expect("gray8");
    assert!(fidelity_warnings(&gray, Format::Qoi).is_faithful());
    assert!(fidelity_warnings(&gray, Format::Tga).is_faithful());

    // Gray + alpha expands to RGBA without loss in QOI and TGA.
    let gray_alpha = Surface::from_gray_alpha8(1, 1, vec![5, 128]).expect("gray alpha");
    assert!(fidelity_warnings(&gray_alpha, Format::Qoi).is_faithful());
    assert!(fidelity_warnings(&gray_alpha, Format::Tga).is_faithful());
}

#[test]
fn metadata_sidecar_warnings_and_annotated_surface() {
    let metadata = SurfaceMetadata::new()
        .with_exif(vec![1, 2, 3])
        .with_xmp("<x/>")
        .with_dpi(72.0, 72.0)
        .with_text("Title", "Test");
    assert!(!metadata.is_empty());
    let surface = Surface::from_rgb8(1, 1, vec![1, 2, 3]).expect("rgb8");
    let warnings = fidelity_warning_list(&surface, &metadata, Format::Qoi);
    assert_eq!(
        warnings,
        vec![
            FidelityWarning::ExifDropped,
            FidelityWarning::XmpDropped,
            FidelityWarning::DpiDropped,
            FidelityWarning::TextDropped,
        ]
    );
    let report = fidelity_warnings_with_metadata(&surface, &metadata, Format::Pnm);
    assert_eq!(report.losses().len(), 4);
    assert!(report
        .losses()
        .iter()
        .all(|entry| entry.starts_with("metadata_dropped:")));

    // PNG preserves all the metadata.
    assert!(fidelity_warnings_with_metadata(&surface, &metadata, Format::Png).is_faithful());

    // ICC profiles follow the format's `icc` capability.
    let with_icc = surface
        .clone()
        .with_icc_profile(IccProfile::new(vec![1, 2, 3]));
    assert!(has_code(
        &fidelity_warnings(&with_icc, Format::Qoi),
        "metadata_dropped"
    ));
    assert!(fidelity_warnings(&with_icc, Format::Png).is_faithful());
    let report = fidelity_warnings(&with_icc, Format::Jpeg);
    assert!(!has_code(&report, "metadata_dropped"), "{report}");
    assert!(has_code(&report, "lossy_compression"), "{report}");

    let annotated = AnnotatedSurface::with_metadata(with_icc.clone(), metadata.clone());
    assert_eq!(annotated.surface, with_icc);
    assert_eq!(annotated.metadata, metadata);
    let report = annotated.fidelity_loss_report(&caps(Format::Dds));
    assert!(has_code(&report, "metadata_dropped"), "{report}");
    assert!(has_code(
        &fidelity_warnings(&with_icc, Format::Dds),
        "metadata_dropped"
    ));
}

#[test]
fn warning_codes_display_and_fatal_classification() {
    let cases = [
        (FidelityWarning::WriteUnsupported, "write_unsupported", true),
        (
            FidelityWarning::UnsupportedLayout {
                from: ColorType::Cmyk8,
            },
            "unsupported_layout",
            true,
        ),
        (
            FidelityWarning::DimensionsExceeded {
                max_width: 16_384,
                max_height: 16_384,
            },
            "dimensions_exceeded",
            true,
        ),
        (
            FidelityWarning::DepthReduced {
                from: ColorType::Rgba16,
                to: ColorType::Rgba8,
            },
            "bit_depth_reduced",
            false,
        ),
        (FidelityWarning::AlphaDiscarded, "alpha_dropped", false),
        (FidelityWarning::AlphaBinarized, "alpha_binarized", false),
        (FidelityWarning::ColorToGray, "color_to_gray", false),
        (
            FidelityWarning::ColorSpaceConverted {
                to: ColorType::Rgb8,
            },
            "colorspace_converted",
            false,
        ),
        (
            FidelityWarning::PaletteQuantised,
            "palette_quantisation",
            false,
        ),
        (
            FidelityWarning::LossyCompression,
            "lossy_compression",
            false,
        ),
        (FidelityWarning::IccDropped, "metadata_dropped", false),
        (FidelityWarning::ExifDropped, "metadata_dropped", false),
        (FidelityWarning::XmpDropped, "metadata_dropped", false),
        (FidelityWarning::DpiDropped, "metadata_dropped", false),
        (FidelityWarning::TextDropped, "metadata_dropped", false),
    ];
    for (warning, code, fatal) in cases {
        assert_eq!(warning.loss_code(), code);
        assert_eq!(warning.is_fatal(), fatal, "{warning:?}");
        let loss = warning.clone().into_loss();
        assert!(loss.starts_with(&format!("{code}: ")), "{loss}");
        assert!(!warning.to_string().is_empty());
    }
}

#[test]
fn dimensions_beyond_the_codec_limit_are_reported() {
    let wide = Surface::from_rgb8(16_385, 1, vec![0; 16_385 * 3]).expect("wide");
    let warnings = fidelity_warning_list(&wide, &SurfaceMetadata::default(), Format::Qoi);
    assert_eq!(
        warnings,
        vec![FidelityWarning::DimensionsExceeded {
            max_width: 16_384,
            max_height: 16_384
        }]
    );
    assert!(warnings[0].is_fatal());
    assert!(has_code(
        &fidelity_warnings(&wide, Format::Qoi),
        "dimensions_exceeded"
    ));
    // PNG has no declared codec dimension limit.
    assert!(fidelity_warnings(&wide, Format::Png).is_faithful());
}

#[test]
fn detect_identifies_encoded_streams_by_magic() {
    let surface = Surface::from_rgba8(2, 1, vec![1, 2, 3, 4, 5, 6, 7, 8]).expect("rgba8");

    let (qoi, _) = eikopixel_qoi::encode(&surface, &Default::default()).expect("qoi");
    assert_eq!(detect(&qoi), Some(Format::Qoi));
    let (dds, _) = eikopixel_dds::encode(&surface, &Default::default()).expect("dds");
    assert_eq!(detect(&dds), Some(Format::Dds));
    let (tga, _) = eikopixel_tga::encode(&surface, &Default::default()).expect("tga");
    assert_eq!(detect(&tga), Some(Format::Tga));
    let (pnm, _) = eikopixel_pnm::encode(&surface, &Default::default()).expect("pnm");
    assert_eq!(detect(&pnm), Some(Format::Pnm));

    assert_eq!(detect(b"\x89PNG\r\n\x1a\nrest"), Some(Format::Png));
    assert_eq!(detect(b"\xff\xd8\xff\xdb"), Some(Format::Jpeg));
    assert_eq!(detect(b"GIF89a...."), Some(Format::Gif));
    assert_eq!(detect(b"II*\0rest"), Some(Format::Tiff));
    assert_eq!(detect(b"RIFF\0\0\0\0WEBPVP8 "), Some(Format::Webp));
    assert_eq!(detect(b"\xff\x0a"), Some(Format::Jxl));
    assert_eq!(detect(b"\0\0\0\x0cJXL \r\n\x87\n"), Some(Format::Jxl));
    let mut bmp = b"BM".to_vec();
    bmp.extend_from_slice(&[0; 20]);
    assert_eq!(detect(&bmp), Some(Format::Bmp));
    // avif and heic ftyp boxes: major brand at 8..12.
    let mut avif = vec![0, 0, 0, 24];
    avif.extend_from_slice(b"ftypavif\0\0\0\0mif1miaf");
    assert_eq!(detect(&avif), Some(Format::Avif));
    let mut heic = vec![0, 0, 0, 24];
    heic.extend_from_slice(b"ftypheic\0\0\0\0mif1heic");
    assert_eq!(detect(&heic), Some(Format::Heic));
    assert_eq!(detect(b"not an image"), None);
    assert_eq!(detect(b""), None);
}
