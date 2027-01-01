//! Tests for the format-neutral capability vocabulary and the optional
//! surface metadata sidecar.

use eikopixel::caps::{
    fidelity_loss_report, fidelity_warnings, planned_color_type, warnings_to_loss_report,
    FormatCaps,
};
use eikopixel::{
    AnnotatedSurface, ColorSpace, ColorType, FidelityWarning, IccProfile, Surface, SurfaceMetadata,
};

fn caps(color_types: &'static [ColorType]) -> FormatCaps {
    FormatCaps {
        read: true,
        write: true,
        color_types,
        alpha: color_types.iter().any(|color_type| {
            matches!(
                color_type,
                ColorType::Rgba8
                    | ColorType::Rgba16
                    | ColorType::GrayAlpha8
                    | ColorType::GrayAlpha16
                    | ColorType::Indexed8
            )
        }),
        icc: false,
        exif: false,
        xmp: false,
        dpi: false,
        text: false,
        animation: false,
        lossy: false,
        palette: false,
        binary_alpha: false,
        max_dimensions: None,
    }
}

#[test]
fn surface_literal_construction_still_works() {
    // The metadata sidecar must not add a field to Surface: downstream crates
    // construct it with a struct literal.
    let surface = Surface {
        width: 1,
        height: 1,
        stride: 4,
        pixels: vec![1, 2, 3, 4],
        palette: Vec::new(),
        color_type: ColorType::Rgba8,
        color_space: ColorSpace::Srgb,
        icc_profile: None,
    };
    assert_eq!(surface.rgba8_at(0, 0).unwrap(), [1, 2, 3, 4]);
    assert_eq!(surface.pixels_as(ColorType::Rgba8).unwrap(), &[1, 2, 3, 4]);
}

#[test]
fn metadata_sidecar_builders_and_annotated_surface() {
    let metadata = SurfaceMetadata::default();
    assert!(metadata.is_empty());
    assert_eq!(SurfaceMetadata::new(), metadata);
    let metadata = metadata
        .with_exif(vec![0x49, 0x49, 0x2a, 0x00])
        .with_xmp("<x:xmpmeta/>")
        .with_dpi(300.0, 300.0)
        .with_text("Author", "Ronald");
    assert!(!metadata.is_empty());
    assert_eq!(
        metadata.exif.as_deref(),
        Some(&[0x49, 0x49, 0x2a, 0x00][..])
    );
    assert_eq!(metadata.xmp.as_deref(), Some("<x:xmpmeta/>"));
    assert_eq!(metadata.dpi, Some((300.0, 300.0)));
    assert_eq!(
        metadata.text,
        vec![("Author".to_string(), "Ronald".to_string())]
    );

    let surface = Surface::from_rgb8(1, 1, vec![1, 2, 3]).expect("rgb8");
    let annotated = AnnotatedSurface::new(surface.clone());
    assert!(annotated.metadata.is_empty());
    assert_eq!(annotated.surface, surface);
    let annotated = AnnotatedSurface::with_metadata(surface.clone(), metadata.clone());
    assert_eq!(annotated.metadata, metadata);
    let annotated = annotated.set_metadata(SurfaceMetadata::new().with_exif(vec![9]));
    assert_eq!(annotated.metadata.exif, Some(vec![9]));
    // AnnotatedSurface carries the metadata but the surface itself is unchanged.
    assert_eq!(annotated.surface, surface);
}

#[test]
fn format_caps_predicts_conversions_and_metadata_drops() {
    let rgb_only = caps(&[ColorType::Rgb8]);
    let translucent = Surface::from_rgba8(2, 1, vec![1, 2, 3, 128, 4, 5, 6, 255]).expect("rgba8");
    let warnings = fidelity_warnings(&translucent, &SurfaceMetadata::new(), &rgb_only);
    assert_eq!(warnings, vec![FidelityWarning::AlphaDiscarded]);
    let report = fidelity_loss_report(&translucent, &SurfaceMetadata::new(), &rgb_only);
    assert!(report.losses()[0].starts_with("alpha_dropped: "));

    // An opaque surface loses nothing when alpha is dropped.
    let opaque = Surface::from_rgba8(1, 1, vec![1, 2, 3, 255]).expect("opaque");
    assert!(fidelity_loss_report(&opaque, &SurfaceMetadata::new(), &rgb_only).is_faithful());

    // Gray widens to RGB without loss; RGB reduces to gray with color_to_gray.
    let gray = Surface::from_gray8(1, 1, vec![7]).expect("gray8");
    assert!(fidelity_loss_report(&gray, &SurfaceMetadata::new(), &rgb_only).is_faithful());
    let gray_only = caps(&[ColorType::Gray8]);
    let rgb = Surface::from_rgb8(1, 1, vec![1, 2, 3]).expect("rgb8");
    let warnings = fidelity_warnings(&rgb, &SurfaceMetadata::new(), &gray_only);
    assert_eq!(warnings, vec![FidelityWarning::ColorToGray]);

    // Depth reduction and colour-space conversion.
    let rgba16 = Surface::from_rgba16(1, 1, vec![0, 1, 2, 3, 4, 5, 6, 7]).expect("rgba16");
    let warnings = fidelity_warnings(&rgba16, &SurfaceMetadata::new(), &rgb_only);
    assert!(warnings.contains(&FidelityWarning::DepthReduced {
        from: ColorType::Rgba16,
        to: ColorType::Rgb8
    }));
    let cmyk = Surface::from_cmyk8(1, 1, vec![1, 2, 3, 4]).expect("cmyk");
    let warnings = fidelity_warnings(&cmyk, &SurfaceMetadata::new(), &rgb_only);
    assert!(warnings.contains(&FidelityWarning::ColorSpaceConverted {
        to: ColorType::Rgb8
    }));

    // Metadata drops follow the capability flags.
    let profiled = rgb.clone().with_icc_profile(IccProfile::new(vec![1, 2, 3]));
    let metadata = SurfaceMetadata::new()
        .with_exif(vec![1])
        .with_xmp("x")
        .with_dpi(72.0, 72.0)
        .with_text("k", "v");
    let warnings = fidelity_warnings(&profiled, &metadata, &rgb_only);
    assert_eq!(
        warnings,
        vec![
            FidelityWarning::IccDropped,
            FidelityWarning::ExifDropped,
            FidelityWarning::XmpDropped,
            FidelityWarning::DpiDropped,
            FidelityWarning::TextDropped,
        ]
    );
    let report = warnings_to_loss_report(warnings);
    assert_eq!(report.losses().len(), 5);
    assert!(report
        .losses()
        .iter()
        .all(|entry| entry.starts_with("metadata_dropped:")));
}

#[test]
fn fidelity_warnings_handles_unwritable_lossy_and_binary_alpha_formats() {
    let surface = Surface::from_rgba8(2, 1, vec![1, 2, 3, 128, 4, 5, 6, 255]).expect("rgba8");

    let mut unwritable = caps(&[ColorType::Rgba8]);
    unwritable.write = false;
    let warnings = fidelity_warnings(&surface, &SurfaceMetadata::new(), &unwritable);
    assert_eq!(warnings, vec![FidelityWarning::WriteUnsupported]);
    assert!(warnings[0].is_fatal());

    let mut lossy = caps(&[ColorType::Rgba8]);
    lossy.lossy = true;
    assert_eq!(
        fidelity_warnings(&surface, &SurfaceMetadata::new(), &lossy),
        vec![FidelityWarning::LossyCompression]
    );

    let mut palette = caps(&[ColorType::Rgba8]);
    palette.palette = true;
    palette.lossy = true;
    palette.binary_alpha = true;
    assert_eq!(
        fidelity_warnings(&surface, &SurfaceMetadata::new(), &palette),
        vec![
            FidelityWarning::AlphaBinarized,
            FidelityWarning::PaletteQuantised
        ]
    );

    let empty = caps(&[]);
    let warnings = fidelity_warnings(&surface, &SurfaceMetadata::new(), &empty);
    assert_eq!(
        warnings,
        vec![FidelityWarning::UnsupportedLayout {
            from: ColorType::Rgba8
        }]
    );
    assert!(warnings[0].is_fatal());
}

#[test]
fn planned_color_type_uses_the_preference_order() {
    let rgb_only = caps(&[ColorType::Rgb8]);
    assert_eq!(
        planned_color_type(ColorType::Rgba8, &rgb_only),
        Some(ColorType::Rgb8)
    );
    assert_eq!(
        planned_color_type(ColorType::Gray8, &rgb_only),
        Some(ColorType::Rgb8)
    );
    assert_eq!(
        planned_color_type(ColorType::Rgb16, &rgb_only),
        Some(ColorType::Rgb8)
    );

    let rgb_alpha = caps(&[ColorType::Rgb8, ColorType::Rgba8]);
    assert_eq!(
        planned_color_type(ColorType::GrayAlpha8, &rgb_alpha),
        Some(ColorType::Rgba8)
    );
    assert_eq!(
        planned_color_type(ColorType::Rgba16, &rgb_alpha),
        Some(ColorType::Rgba8)
    );

    let wide = caps(&[ColorType::Rgba16, ColorType::Rgb8]);
    assert_eq!(
        planned_color_type(ColorType::Rgba16, &wide),
        Some(ColorType::Rgba16)
    );
    assert_eq!(
        planned_color_type(ColorType::Rgb8, &wide),
        Some(ColorType::Rgb8)
    );
}

#[test]
fn warning_display_and_loss_report_conversion() {
    let warnings = vec![
        FidelityWarning::DepthReduced {
            from: ColorType::Rgba16,
            to: ColorType::Rgba8,
        },
        FidelityWarning::AlphaBinarized,
        FidelityWarning::LossyCompression,
        FidelityWarning::DimensionsExceeded {
            max_width: 100,
            max_height: 200,
        },
    ];
    assert!(warnings[0].to_string().contains("16-bit"));
    assert!(warnings[1].to_string().contains("on/off"));
    assert!(warnings[3].to_string().contains("100x200"));
    assert!(!warnings[0].is_fatal());
    assert!(warnings[3].is_fatal());
    let report = warnings_to_loss_report(warnings);
    assert_eq!(report.losses().len(), 4);
    assert!(report.losses()[0].starts_with("bit_depth_reduced: "));
    assert!(report.losses()[1].starts_with("alpha_binarized: "));
    assert!(report.losses()[2].starts_with("lossy_compression: "));
    assert!(report.losses()[3].starts_with("dimensions_exceeded: "));
}

#[test]
fn dimensions_limit_is_reported_as_a_warning() {
    let mut limited = caps(&[ColorType::Rgba8]);
    limited.max_dimensions = Some((2, 2));
    let surface = Surface::from_rgba8(3, 1, vec![0; 12]).expect("surface");
    assert_eq!(
        fidelity_warnings(&surface, &SurfaceMetadata::new(), &limited),
        vec![FidelityWarning::DimensionsExceeded {
            max_width: 2,
            max_height: 2
        }]
    );
}
