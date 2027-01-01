//! Blend, compositing, and partial-Fill tests.
//!
//! The ten partial-Fill tests (`opaque_half_fill_matches_the_eight_family_formulas`
//! through `non_finite_fill_follows_the_zero_and_full_fill_contract`) and their
//! `reference` helper are ported from craft-fill-blend's `tests/it/main.rs`,
//! Copyright (c) 2026 ArtCraft Team and the craft-libs contributors, licensed
//! under the MIT License or the Apache License, Version 2.0, at your option.
//! See the repository `NOTICE` and `licenses/craft-fill-blend/`.
//!
//! The blend-mode, compositing and surface tests are independent formula
//! vectors written against ISO 32000-2 / W3C Compositing and Blending Level 1.

use eikopixel::{
    blend_channel, blend_rgb, composite, composite_f32_pixels, composite_surface, lum,
    partial_pixel, BlendMode, ColorSpace, ColorType, FillMode, FillOptions, IccProfile, LossReport,
    PaletteEntry, Surface, LOSS_COLORSPACE_UNMANAGED, LOSS_LAYOUT_CONVERTED,
    LOSS_NON_FINITE_VALUES, LOSS_PRECISION_REDUCED, LOSS_RANGE_CLAMPED,
};

// ---------------------------------------------------------------------------
// Partial Fill (ported from craft-fill-blend/tests/it/main.rs)
// ---------------------------------------------------------------------------

const MODES: [FillMode; 8] = [
    FillMode::ColorBurn,
    FillMode::LinearBurn,
    FillMode::ColorDodge,
    FillMode::LinearDodge,
    FillMode::VividLight,
    FillMode::LinearLight,
    FillMode::HardMix,
    FillMode::Difference,
];

fn close(actual: [f32; 4], expected: [f64; 4]) {
    for (channel, (a, b)) in actual.into_iter().zip(expected).enumerate() {
        assert!(
            (f64::from(a) - b).abs() <= 2e-6 * b.abs().max(1.0),
            "channel {channel}: {actual:?} != {expected:?}"
        );
    }
}

// An independent double-precision evaluation of the transfer and coverage equation. In
// particular, Hard Mix uses the direct formula rather than the production residual trick.
fn reference(mode: FillMode, dst: [f32; 4], src: [f32; 4], fill: f32, hdr: bool) -> [f64; 4] {
    let f = f64::from(fill);
    let (sa, da) = (f64::from(src[3]), f64::from(dst[3]));
    let mut out = [0.0; 4];
    for i in 0..3 {
        let (mut b, mut s) = (f64::from(dst[i]) / da, f64::from(src[i]) / sa);
        if matches!(
            mode,
            FillMode::ColorDodge | FillMode::VividLight | FillMode::LinearLight | FillMode::HardMix
        ) {
            b = b.clamp(0.0, 1.0);
            s = s.clamp(0.0, 1.0);
        }
        let burn = |b: f64, s: f64| {
            if b >= 1.0 {
                1.0
            } else if s <= 0.0 {
                0.0
            } else {
                (1.0 - (1.0 - b) / s).max(0.0)
            }
        };
        let dodge = |b: f64, s: f64| {
            if b <= 0.0 {
                0.0
            } else if s >= 1.0 {
                1.0
            } else {
                (b / (1.0 - s)).min(1.0)
            }
        };
        let transfer = match mode {
            FillMode::ColorBurn => burn(b, 1.0 - f + f * s),
            FillMode::LinearBurn => (b - f + f * s).max(0.0),
            FillMode::ColorDodge => dodge(b, f * s),
            FillMode::LinearDodge => {
                let sum = b + f * s;
                if hdr {
                    sum
                } else {
                    sum.clamp(0.0, 1.0)
                }
            }
            FillMode::VividLight => {
                if s <= 0.5 {
                    burn(b, 1.0 - f + 2.0 * f * s)
                } else {
                    dodge(b, f * (2.0 * s - 1.0))
                }
            }
            FillMode::LinearLight => (b + f * (2.0 * s - 1.0)).clamp(0.0, 1.0),
            FillMode::HardMix => ((b - f * (1.0 - s)) / (1.0 - f)).clamp(0.0, 1.0),
            FillMode::Difference => (b - f * s).abs(),
            _ => panic!("the reference needs a formula for {mode:?}"),
        };
        out[i] = (1.0 - sa) * f64::from(dst[i])
            + sa * da * transfer
            + (1.0 - da) * f64::from(src[i]) * f;
    }
    out[3] = da + (1.0 - da) * sa * f;
    out
}

#[test]
fn opaque_half_fill_matches_the_eight_family_formulas() {
    let dst = [0.6, 0.7, 0.4, 1.0];
    let src = [0.9, 0.1, 0.8, 1.0];
    for (mode, rgb) in [
        (FillMode::ColorBurn, [0.5789474, 0.4545455, 0.3333333]),
        (FillMode::LinearBurn, [0.55, 0.25, 0.3]),
        (FillMode::ColorDodge, [1.0, 0.7368421, 0.6666667]),
        (FillMode::LinearDodge, [1.0, 0.75, 0.8]),
        (FillMode::VividLight, [1.0, 0.5, 0.5714286]),
        (FillMode::LinearLight, [1.0, 0.3, 0.7]),
        (FillMode::HardMix, [1.0, 0.5, 0.6]),
        (FillMode::Difference, [0.15, 0.65, 0.0]),
    ] {
        let actual = partial_pixel(mode, dst, src, 0.5, FillOptions::INTEGER).unwrap();
        close(actual, [rgb[0], rgb[1], rgb[2], 1.0]);
    }
}

#[test]
fn byte_range_colors_and_fractional_coverage_match_independent_formulas() {
    for mode in MODES {
        for source_alpha in [64.0 / 255.0, 128.0 / 255.0, 1.0] {
            for dest_alpha in [96.0 / 255.0, 192.0 / 255.0, 1.0] {
                let dst = [
                    64.0 / 255.0 * dest_alpha,
                    128.0 / 255.0 * dest_alpha,
                    192.0 / 255.0 * dest_alpha,
                    dest_alpha,
                ];
                let src = [
                    192.0 / 255.0 * source_alpha,
                    96.0 / 255.0 * source_alpha,
                    32.0 / 255.0 * source_alpha,
                    source_alpha,
                ];
                for fill in [64.0 / 255.0, 0.5, 192.0 / 255.0] {
                    close(
                        partial_pixel(mode, dst, src, fill, FillOptions::INTEGER).unwrap(),
                        reference(mode, dst, src, fill, false),
                    );
                }
            }
        }
    }
}

#[test]
fn hdr_colors_keep_each_family_clamp_policy() {
    let dst = [1.0, -0.125, 0.25, 0.5];
    let src = [0.375, 0.75, -0.125, 0.25];
    for mode in MODES {
        for (hdr, options) in [(false, FillOptions::INTEGER), (true, FillOptions::HDR)] {
            close(
                partial_pixel(mode, dst, src, 0.4, options).unwrap(),
                reference(mode, dst, src, 0.4, hdr),
            );
        }
    }
}

#[test]
fn integer_add_clips_before_source_coverage_but_hdr_does_not() {
    let dst = [0.8, 0.8, 0.8, 1.0];
    let src = [0.4, 0.4, 0.4, 0.5];
    close(
        partial_pixel(FillMode::LinearDodge, dst, src, 0.5, FillOptions::INTEGER).unwrap(),
        [0.9, 0.9, 0.9, 1.0],
    );
    close(
        partial_pixel(FillMode::LinearDodge, dst, src, 0.5, FillOptions::HDR).unwrap(),
        [1.0, 1.0, 1.0, 1.0],
    );
}

#[test]
fn retained_integer_add_keeps_clipping_at_the_last_key_only_for_add() {
    let dst = [0.8, 0.8, 0.8, 1.0];
    let src = [0.4, 0.4, 0.4, 0.5];
    let options = FillOptions::INTEGER_RETAIN_ADD;
    // The float just below 1.0 (upstream's `1.0_f32.next_down()`).
    let below_one = f32::from_bits(1.0_f32.to_bits() - 1);
    let before = partial_pixel(FillMode::LinearDodge, dst, src, below_one, options);
    let full = partial_pixel(FillMode::LinearDodge, dst, src, 1.0, options);
    assert_eq!(full, before);
    close(full.unwrap(), [0.9, 0.9, 0.9, 1.0]);
    assert_eq!(
        partial_pixel(FillMode::LinearDodge, dst, src, f32::INFINITY, options),
        full
    );
    for mode in MODES {
        if mode != FillMode::LinearDodge {
            assert_eq!(partial_pixel(mode, dst, src, 1.0, options), None);
        }
    }
}

#[test]
fn hard_mix_preserves_the_residual_near_full_fill() {
    let near_full = f32::from_bits(1.0_f32.to_bits() - 1);
    let below_half = f32::from_bits(0.5_f32.to_bits() - 1);
    let twice_below_full = f32::from_bits(1.0_f32.to_bits() - 2);
    for (bottom, top, fill) in [
        (0.4_f32, 0.6_f32, 0.9999_f32),
        (0.8, 0.2, near_full),
        (0.2, 0.8, near_full),
        (0.6, 0.4, near_full),
        (0.9, 0.1, near_full),
        (below_half, below_half, twice_below_full),
    ] {
        let dst = [bottom, bottom, bottom, 1.0];
        let src = [top, top, top, 1.0];
        close(
            partial_pixel(FillMode::HardMix, dst, src, fill, FillOptions::INTEGER).unwrap(),
            reference(FillMode::HardMix, dst, src, fill, false),
        );
    }
}

#[test]
fn hard_mix_keeps_unpremultiplication_precision_at_the_threshold() {
    let fill = f32::from_bits(1.0_f32.to_bits() - 1);
    let backdrop = [0.15, 0.15, 0.15, 0.75];
    let source = [0.6, 0.6, 0.6, 0.75];
    close(
        partial_pixel(
            FillMode::HardMix,
            backdrop,
            source,
            fill,
            FillOptions::INTEGER,
        )
        .unwrap(),
        reference(FillMode::HardMix, backdrop, source, fill, false),
    );
}

#[test]
fn full_fill_delegates_to_the_host_and_zero_fill_keeps_the_backdrop() {
    let dst = [0.3, 0.35, 0.2, 0.5];
    let src = [0.35, 0.1, 0.3, 0.5];
    for mode in MODES {
        for options in [FillOptions::INTEGER, FillOptions::HDR] {
            assert_eq!(partial_pixel(mode, dst, src, 1.0, options), None);
            assert_eq!(partial_pixel(mode, dst, src, 2.0, options), None);
            assert_eq!(partial_pixel(mode, dst, src, 0.0, options), Some(dst));
            assert_eq!(partial_pixel(mode, dst, src, -0.5, options), Some(dst));
            assert_eq!(partial_pixel(mode, dst, [0.0; 4], 0.5, options), Some(dst));
            assert_eq!(
                partial_pixel(mode, [0.0; 4], src, 0.5, options),
                Some(src.map(|v| v * 0.5))
            );
        }
    }
}

#[test]
fn hard_mix_includes_transparent_source_and_backdrop_contributions() {
    close(
        partial_pixel(
            FillMode::HardMix,
            [0.3, 0.35, 0.2, 0.5],
            [0.35, 0.1, 0.3, 0.5],
            0.5,
            FillOptions::HDR,
        )
        .unwrap(),
        [0.4625, 0.35, 0.275, 0.625],
    );
}

#[test]
fn non_finite_fill_follows_the_zero_and_full_fill_contract() {
    let dst = [0.3, 0.35, 0.2, 0.5];
    let src = [0.35, 0.1, 0.3, 0.5];
    for mode in MODES {
        for options in [FillOptions::INTEGER, FillOptions::HDR] {
            assert_eq!(partial_pixel(mode, dst, src, f32::NAN, options), Some(dst));
            assert_eq!(
                partial_pixel(mode, dst, src, f32::NEG_INFINITY, options),
                Some(dst)
            );
            assert_eq!(partial_pixel(mode, dst, src, f32::INFINITY, options), None);
        }
    }
}

// ---------------------------------------------------------------------------
// Blend modes: ISO 32000-2 / W3C formula vectors
// ---------------------------------------------------------------------------

fn near(actual: [f32; 3], expected: [f32; 3]) -> bool {
    actual
        .iter()
        .zip(expected)
        .all(|(a, b)| (a - b).abs() < 1e-5)
}

fn close_channel(actual: f32, expected: f32) -> bool {
    (actual - expected).abs() < 1e-5
}

#[test]
fn blend_mode_labels_parse_and_spot_ink_rule() {
    assert_eq!(BlendMode::ALL.len(), 16);
    assert_eq!(BlendMode::default(), BlendMode::Normal);
    let mut labels = std::collections::HashSet::new();
    let mut separable = 0;
    for mode in BlendMode::ALL {
        assert!(
            labels.insert(mode.label()),
            "duplicate label {}",
            mode.label()
        );
        assert_eq!(BlendMode::parse(mode.label()), Some(mode));
        assert_eq!(BlendMode::parse(&format!("{mode:?}")), Some(mode));
        assert_eq!(
            BlendMode::parse(&mode.label().to_uppercase().replace(' ', "_-")),
            Some(mode)
        );
        if mode.is_separable() {
            separable += 1;
        }
        let expected_spot = if mode.is_separable()
            && !matches!(mode, BlendMode::Difference | BlendMode::Exclusion)
        {
            mode
        } else {
            BlendMode::Normal
        };
        assert_eq!(mode.on_spot_ink(), expected_spot, "{mode:?}");
    }
    assert_eq!(separable, 12);
    assert_eq!(BlendMode::parse("color burn"), Some(BlendMode::ColorBurn));
    assert_eq!(BlendMode::parse("ColorBurn"), Some(BlendMode::ColorBurn));
    assert_eq!(BlendMode::parse("soft_light"), Some(BlendMode::SoftLight));
    assert_eq!(BlendMode::parse("nope"), None);
    assert_eq!(BlendMode::parse(""), None);
    assert_eq!(BlendMode::parse("Color"), Some(BlendMode::Color));
    assert_eq!(BlendMode::parse("Color Dodge"), Some(BlendMode::ColorDodge));
    assert_eq!(BlendMode::parse("HARD-LIGHT"), Some(BlendMode::HardLight));
    assert_eq!(BlendMode::Multiply.on_spot_ink(), BlendMode::Multiply);
    assert_eq!(BlendMode::Difference.on_spot_ink(), BlendMode::Normal);
    assert_eq!(BlendMode::Exclusion.on_spot_ink(), BlendMode::Normal);
    assert_eq!(BlendMode::Luminosity.on_spot_ink(), BlendMode::Normal);
}

#[test]
fn separable_formula_vectors() {
    let (b, s) = ([0.2f32, 0.5, 0.9], [0.6f32, 0.25, 0.5]);
    let soft_light_r = 0.2 + 0.2 * (((16.0 * 0.2 - 12.0) * 0.2 + 4.0) * 0.2 - 0.2);
    let cases: [(BlendMode, [f32; 3]); 12] = [
        (BlendMode::Normal, s),
        (BlendMode::Multiply, [0.12, 0.125, 0.45]),
        (BlendMode::Screen, [0.68, 0.625, 0.95]),
        (BlendMode::Darken, [0.2, 0.25, 0.5]),
        (BlendMode::Lighten, [0.6, 0.5, 0.9]),
        (BlendMode::Difference, [0.4, 0.25, 0.4]),
        (BlendMode::Exclusion, [0.56, 0.5, 0.5]),
        // Overlay = Hard Light with the layers swapped: b <= 1/2 multiplies, else screens.
        (BlendMode::Overlay, [0.24, 0.25, 0.9]),
        (BlendMode::HardLight, [0.36, 0.25, 0.9]),
        (BlendMode::ColorDodge, [0.5, 0.666_666_7, 1.0]),
        (BlendMode::ColorBurn, [0.0, 0.0, 0.8]),
        // s <= 1/2 darkens by b(1-b)(1-2s); s > 1/2 lightens towards D(b).
        (BlendMode::SoftLight, [soft_light_r, 0.375, 0.9]),
    ];
    for (mode, want) in cases {
        let got = blend_rgb(mode, b, s);
        assert!(near(got, want), "{mode:?}: {got:?} != {want:?}");
    }

    // blend_channel is the separable per-channel formula.
    for mode in BlendMode::ALL.into_iter().filter(|m| m.is_separable()) {
        let got = blend_rgb(mode, b, s);
        let by_channel = [
            blend_channel(mode, b[0], s[0]),
            blend_channel(mode, b[1], s[1]),
            blend_channel(mode, b[2], s[2]),
        ];
        assert_eq!(got, by_channel, "{mode:?}");
    }
    // Non-separable modes have no per-channel function: blend_channel returns the clamped source.
    for mode in [
        BlendMode::Hue,
        BlendMode::Saturation,
        BlendMode::Color,
        BlendMode::Luminosity,
    ] {
        assert_eq!(blend_channel(mode, 0.2, 0.7), 0.7);
        assert_eq!(blend_channel(mode, 0.2, 2.0), 1.0);
    }

    // Known values.
    assert!(close_channel(
        blend_channel(BlendMode::Multiply, 0.5, 0.5),
        0.25
    ));
    assert!(close_channel(
        blend_channel(BlendMode::Screen, 0.5, 0.5),
        0.75
    ));
    assert!(close_channel(
        blend_channel(BlendMode::Overlay, 0.25, 0.5),
        0.25
    ));
    assert!(close_channel(
        blend_channel(BlendMode::Overlay, 0.75, 1.0),
        1.0
    ));
    assert!(close_channel(
        blend_channel(BlendMode::ColorDodge, 0.5, 0.5),
        1.0
    ));
    assert!(close_channel(
        blend_channel(BlendMode::ColorBurn, 0.5, 0.5),
        0.0
    ));
    assert!(close_channel(
        blend_channel(BlendMode::ColorBurn, 1.0, 0.0),
        1.0
    ));
    assert!(close_channel(
        blend_channel(BlendMode::ColorDodge, 0.0, 1.0),
        0.0
    ));
    assert!(close_channel(
        blend_channel(BlendMode::Exclusion, 0.5, 0.5),
        0.5
    ));
    assert!(close_channel(
        blend_channel(BlendMode::SoftLight, 0.25, 1.0),
        0.5
    ));
    assert!(close_channel(
        blend_channel(BlendMode::SoftLight, -0.1, 1.0),
        0.0
    ));
}

#[test]
fn separable_identities_and_corners() {
    // Mode identities: neutrals leave the backdrop unchanged.
    for cb in [0.0f32, 0.1, 0.5, 0.9, 1.0] {
        assert!(close_channel(
            blend_channel(BlendMode::Multiply, cb, 1.0),
            cb
        ));
        assert!(close_channel(blend_channel(BlendMode::Screen, cb, 0.0), cb));
        assert!(close_channel(blend_channel(BlendMode::Darken, cb, 1.0), cb));
        assert!(close_channel(
            blend_channel(BlendMode::Lighten, cb, 0.0),
            cb
        ));
        assert!(close_channel(
            blend_channel(BlendMode::Difference, cb, 0.0),
            cb
        ));
        assert!(close_channel(
            blend_channel(BlendMode::Exclusion, cb, 0.0),
            cb
        ));
        assert!(close_channel(
            blend_channel(BlendMode::HardLight, cb, 0.5),
            cb
        ));
        assert!(close_channel(
            blend_channel(BlendMode::SoftLight, cb, 0.5),
            cb
        ));
        assert!(close_channel(
            blend_channel(BlendMode::Overlay, cb, 0.5),
            cb
        ));
        assert!(close_channel(
            blend_channel(BlendMode::ColorDodge, cb, 0.0),
            cb
        ));
        assert!(close_channel(
            blend_channel(BlendMode::ColorBurn, cb, 1.0),
            cb
        ));
    }

    // 0 and 1 corners for every mode stay finite and inside the unit interval.
    let corners = [0.0f32, 1.0];
    for mode in BlendMode::ALL {
        for cb in corners {
            for cs in corners {
                let out = blend_rgb(mode, [cb; 3], [cs; 3]);
                assert!(
                    out.iter()
                        .all(|v| v.is_finite() && (-1e-5..=1.0 + 1e-5).contains(v)),
                    "{mode:?} cb={cb} cs={cs}: {out:?}"
                );
            }
        }
    }

    // Endpoint behaviour of the discontinuous modes.
    assert_eq!(blend_channel(BlendMode::ColorBurn, 1.0, 0.0), 1.0);
    assert_eq!(blend_channel(BlendMode::ColorBurn, 0.0, 1.0), 0.0);
    assert_eq!(blend_channel(BlendMode::ColorDodge, 0.0, 1.0), 0.0);
    assert_eq!(blend_channel(BlendMode::ColorDodge, 1.0, 0.0), 1.0);
    for cs in [0.0f32, 0.25, 0.9, 1.0] {
        assert_eq!(blend_channel(BlendMode::Overlay, 0.0, cs), 0.0);
        assert_eq!(blend_channel(BlendMode::Overlay, 1.0, cs), 1.0);
    }
    for cb in [0.0f32, 0.25, 0.9, 1.0] {
        assert_eq!(blend_channel(BlendMode::HardLight, cb, 0.0), 0.0);
        assert_eq!(blend_channel(BlendMode::HardLight, cb, 1.0), 1.0);
    }
    assert_eq!(blend_channel(BlendMode::SoftLight, 0.25, 1.0), 0.5);
    assert_eq!(blend_channel(BlendMode::SoftLight, 0.0, 1.0), 0.0);
    assert_eq!(blend_channel(BlendMode::SoftLight, 1.0, 1.0), 1.0);
    assert_eq!(blend_channel(BlendMode::Difference, 1.0, 1.0), 0.0);
    assert_eq!(blend_channel(BlendMode::Difference, 1.0, 0.0), 1.0);
    assert_eq!(blend_channel(BlendMode::Exclusion, 1.0, 1.0), 0.0);
    assert_eq!(blend_channel(BlendMode::Exclusion, 0.0, 1.0), 1.0);
}

#[test]
fn soft_light_matches_the_w3c_formula() {
    let d = |cb: f32| {
        if cb <= 0.25 {
            ((16.0 * cb - 12.0) * cb + 4.0) * cb
        } else {
            cb.sqrt()
        }
    };
    let w3c = |cb: f32, cs: f32| {
        if cs <= 0.5 {
            cb - (1.0 - 2.0 * cs) * cb * (1.0 - cb)
        } else {
            cb + (2.0 * cs - 1.0) * (d(cb) - cb)
        }
    };
    for b in (0..=255u8).step_by(3) {
        for s in (0..=255u8).step_by(5) {
            let (cb, cs) = (f32::from(b) / 255.0, f32::from(s) / 255.0);
            let got = blend_channel(BlendMode::SoftLight, cb, cs);
            assert!(
                (got - w3c(cb, cs)).abs() < 1e-5,
                "cb {b} cs {s}: {got} vs {}",
                w3c(cb, cs)
            );
        }
    }
    // Continuous where the two halves of D meet (both give 0.5 at cb = 0.25).
    let below = blend_channel(BlendMode::SoftLight, 0.25, 1.0);
    let above = blend_channel(BlendMode::SoftLight, 0.25 + 1e-6, 1.0);
    assert!(close_channel(below, 0.5) && (above - below).abs() < 1e-4);
}

#[test]
fn blend_clamps_out_of_range_and_non_finite_inputs() {
    // Out-of-range inputs are clamped to 0..=1.
    assert_eq!(
        blend_rgb(BlendMode::Normal, [0.5; 3], [-1.0, 2.0, 0.5]),
        [0.0, 1.0, 0.5]
    );
    assert_eq!(blend_channel(BlendMode::Multiply, 2.0, 3.0), 1.0);
    assert_eq!(blend_channel(BlendMode::Multiply, -1.0, 3.0), 0.0);
    // Infinity clamps to the endpoint.
    assert_eq!(
        blend_rgb(
            BlendMode::Normal,
            [0.0; 3],
            [f32::INFINITY, f32::NEG_INFINITY, 0.25]
        ),
        [1.0, 0.0, 0.25]
    );
    // NaN propagates through the separable formulas.
    assert!(blend_rgb(BlendMode::Normal, [0.0; 3], [f32::NAN, 0.0, 0.0])[0].is_nan());
    assert!(blend_channel(BlendMode::Screen, f32::NAN, 0.5).is_nan());
    assert!(blend_channel(BlendMode::Multiply, 0.5, f32::NAN).is_nan());
    // Non-separable modes with infinite inputs still produce finite unit-range output.
    for mode in [
        BlendMode::Hue,
        BlendMode::Saturation,
        BlendMode::Color,
        BlendMode::Luminosity,
    ] {
        let out = blend_rgb(
            mode,
            [f32::INFINITY, f32::NEG_INFINITY, 0.5],
            [0.25, f32::INFINITY, f32::NEG_INFINITY],
        );
        assert!(
            out.iter()
                .all(|v| v.is_finite() && (-1e-5..=1.0 + 1e-5).contains(v)),
            "{mode:?}: {out:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Non-separable modes
// ---------------------------------------------------------------------------

fn spec_set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    if x <= n {
        [0.0; 3]
    } else {
        c.map(|v| (v - n) * s / (x - n))
    }
}

fn spec_clip_color(c: [f32; 3]) -> [f32; 3] {
    let l = lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    let mut out = c;
    if n < 0.0 {
        let d = l - n;
        for v in &mut out {
            *v = if d.abs() < 1e-12 {
                l
            } else {
                l + (*v - l) * l / d
            };
        }
    }
    if x > 1.0 {
        let d = x - l;
        for v in &mut out {
            *v = if d.abs() < 1e-12 {
                l
            } else {
                l + (*v - l) * (1.0 - l) / d
            };
        }
    }
    out
}

fn spec_blend_rgb(mode: BlendMode, cb: [f32; 3], cs: [f32; 3]) -> [f32; 3] {
    let set_lum = |c: [f32; 3], l: f32| {
        let d = l - lum(c);
        spec_clip_color([c[0] + d, c[1] + d, c[2] + d])
    };
    let sat = |c: [f32; 3]| c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2]);
    match mode {
        BlendMode::Hue => set_lum(spec_set_sat(cs, sat(cb)), lum(cb)),
        BlendMode::Saturation => set_lum(spec_set_sat(cb, sat(cs)), lum(cb)),
        BlendMode::Color => set_lum(cs, lum(cb)),
        BlendMode::Luminosity => set_lum(cb, lum(cs)),
        _ => blend_rgb(mode, cb, cs),
    }
}

#[test]
fn non_separable_keeps_luminosity_and_handles_greys() {
    let (b, s) = ([0.8f32, 0.3, 0.2], [0.1f32, 0.4, 0.9]);
    let non_separable = [
        BlendMode::Hue,
        BlendMode::Saturation,
        BlendMode::Color,
        BlendMode::Luminosity,
    ];
    for mode in [BlendMode::Hue, BlendMode::Saturation, BlendMode::Color] {
        assert!(
            (lum(blend_rgb(mode, b, s)) - lum(b)).abs() < 1e-5,
            "{mode:?}"
        );
    }
    assert!((lum(blend_rgb(BlendMode::Luminosity, b, s)) - lum(s)).abs() < 1e-5);
    for mode in non_separable {
        for (backdrop, source) in [
            ([0.7f32; 3], [0.0f32; 3]),
            ([0.0; 3], [0.3; 3]),
            ([1.0; 3], [0.9; 3]),
            ([0.9; 3], [1.0; 3]),
            ([0.0; 3], [0.0; 3]),
            ([1.0; 3], [1.0; 3]),
        ] {
            let out = blend_rgb(mode, backdrop, source);
            assert!(
                out.iter()
                    .all(|v| v.is_finite() && (-1e-5..=1.0 + 1e-5).contains(v)),
                "{mode:?} {backdrop:?} {source:?}: {out:?}"
            );
        }
    }
    // A zero-saturation source desaturates the backdrop to its luminosity.
    let l = lum(b);
    let desaturated = blend_rgb(BlendMode::Saturation, b, [0.5; 3]);
    assert!(near(desaturated, [l; 3]), "{desaturated:?}");
    // Hue of the source with the backdrop's saturation: blue-ish stays blue-ish.
    let hue = blend_rgb(BlendMode::Hue, b, s);
    assert!(hue[2] > hue[1] && hue[1] > hue[0], "{hue:?}");
    let sat = |c: [f32; 3]| c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2]);
    assert!((sat(hue) - sat(b)).abs() < 1e-5);
    // Out-of-range source channels clamp before the non-separable formulas.
    let out = blend_rgb(BlendMode::Luminosity, [0.5, 0.25, 0.125], [2.0; 3]);
    assert!(out.iter().all(|v| v.is_finite()));
    assert!(near(out, [1.0; 3]), "{out:?}");
}

#[test]
fn non_separable_corners_stay_in_range() {
    let values = [0.0f32, 1.0];
    for mode in [
        BlendMode::Hue,
        BlendMode::Saturation,
        BlendMode::Color,
        BlendMode::Luminosity,
    ] {
        for &r in &values {
            for &g in &values {
                for &b in &values {
                    let cb = [r, g, b];
                    for &r2 in &values {
                        for &g2 in &values {
                            for &b2 in &values {
                                let cs = [r2, g2, b2];
                                let out = blend_rgb(mode, cb, cs);
                                assert!(
                                    out.iter().all(|v| {
                                        v.is_finite() && (-1e-5..=1.0 + 1e-5).contains(v)
                                    }),
                                    "{mode:?} {cb:?} {cs:?}: {out:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn non_separable_matches_the_w3c_reference() {
    let edges = [0.0f32, 1.0 / 255.0, 0.25, 0.5, 0.75, 254.0 / 255.0, 1.0];
    let mut colors = Vec::new();
    for &r in &edges {
        for &g in &edges {
            for &b in &edges {
                colors.push([r, g, b]);
            }
        }
    }
    let modes = [
        BlendMode::Hue,
        BlendMode::Saturation,
        BlendMode::Color,
        BlendMode::Luminosity,
    ];
    for (i, &cb) in colors.iter().enumerate() {
        for &cs in colors.iter().skip(i % 7).step_by(7) {
            for mode in modes {
                let got = blend_rgb(mode, cb, cs);
                let want = spec_blend_rgb(mode, cb, cs);
                for k in 0..3 {
                    assert!(
                        (got[k] - want[k]).abs() <= 2e-5,
                        "{mode:?} cb={cb:?} cs={cs:?}: {got:?} vs {want:?}"
                    );
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Source-over compositing with backdrop alpha
// ---------------------------------------------------------------------------

#[test]
fn composite_alpha_rules() {
    let bg = [0.2f32, 0.4, 0.6, 1.0];
    // Transparent source leaves backdrop unchanged.
    assert_eq!(
        composite(BlendMode::Multiply, bg, [1.0, 0.0, 0.0, 0.0], 1.0),
        bg
    );
    // Opaque Normal source replaces.
    let r = composite(BlendMode::Normal, bg, [1.0, 0.0, 0.0, 1.0], 1.0);
    assert!(
        (r[0] - 1.0).abs() < 1e-6 && (r[3] - 1.0).abs() < 1e-6,
        "{r:?}"
    );
    // Half opacity Normal = lerp.
    let r = composite(BlendMode::Normal, bg, [1.0, 1.0, 1.0, 1.0], 0.5);
    assert!(
        (r[0] - 0.6).abs() < 1e-6
            && (r[1] - 0.7).abs() < 1e-6
            && (r[2] - 0.8).abs() < 1e-6
            && (r[3] - 1.0).abs() < 1e-6,
        "{r:?}"
    );
    // Blend over a transparent backdrop yields the source regardless of mode.
    for mode in BlendMode::ALL {
        let r = composite(mode, [0.0; 4], [0.3, 0.5, 0.7, 1.0], 1.0);
        assert!(
            (r[0] - 0.3).abs() < 1e-6
                && (r[1] - 0.5).abs() < 1e-6
                && (r[2] - 0.7).abs() < 1e-6
                && (r[3] - 1.0).abs() < 1e-6,
            "{mode:?}: {r:?}"
        );
        let r = composite(mode, [0.0; 4], [0.3, 0.5, 0.7, 0.5], 1.0);
        assert!(
            (r[0] - 0.3).abs() < 1e-6
                && (r[1] - 0.5).abs() < 1e-6
                && (r[2] - 0.7).abs() < 1e-6
                && (r[3] - 0.5).abs() < 1e-6,
            "{mode:?}: {r:?}"
        );
    }
    // Alpha accumulates: 0.5 over 0.5 is 0.75.
    let r = composite(
        BlendMode::Screen,
        [0.0, 0.0, 0.0, 0.5],
        [0.0, 0.0, 0.0, 0.5],
        1.0,
    );
    assert!((r[3] - 0.75).abs() < 1e-6, "{r:?}");
    // Zero opacity leaves the backdrop byte-for-byte.
    let bg2 = [0.3f32, 0.35, 0.2, 0.5];
    assert_eq!(
        composite(BlendMode::Overlay, bg2, [0.35, 0.1, 0.3, 0.5], 0.0),
        bg2
    );
    // Source alpha times opacity matches the same coverage passed as source alpha.
    let a = composite(BlendMode::Multiply, bg, [0.2, 0.4, 0.6, 0.8], 0.5);
    let b = composite(BlendMode::Multiply, bg, [0.2, 0.4, 0.6, 0.4], 1.0);
    for k in 0..4 {
        assert!((a[k] - b[k]).abs() < 1e-6, "{a:?} vs {b:?}");
    }
    // NaN opacity propagates rather than being treated as zero.
    let r = composite(BlendMode::Normal, bg, [1.0, 0.0, 0.0, 1.0], f32::NAN);
    assert!(r.iter().all(|v| v.is_nan()), "{r:?}");
}

#[test]
fn composite_uses_the_general_formula_with_backdrop_alpha() {
    let bg = [0.8f32, 0.4, 0.2, 0.5];
    let src = [0.5f32, 0.5, 0.5, 0.5];
    let r = composite(BlendMode::Multiply, bg, src, 1.0);
    let expected = [1.7 / 3.0, 1.1 / 3.0, 0.8 / 3.0, 0.75];
    for (got, want) in r.iter().zip(expected) {
        assert!((got - want).abs() < 1e-6, "{r:?} vs {expected:?}");
    }
    let r = composite(
        BlendMode::Multiply,
        [0.8, 0.4, 0.2, 1.0],
        [0.5, 0.5, 0.5, 0.5],
        1.0,
    );
    let expected = [0.6, 0.3, 0.15, 1.0];
    for (got, want) in r.iter().zip(expected) {
        assert!((got - want).abs() < 1e-6, "{r:?} vs {expected:?}");
    }
}

#[test]
fn composite_matches_the_w3c_general_formula_for_every_mode() {
    let cb = [0.2f32, 0.5, 0.9];
    let cs = [0.6f32, 0.25, 0.5];
    let alphas = [0.0f32, 0.25, 0.5, 0.75, 1.0];
    for mode in BlendMode::ALL {
        let b = blend_rgb(mode, cb, cs);
        for &ab in &alphas {
            for &sa in &alphas {
                for &opacity in &[0.0f32, 0.5, 1.0] {
                    let as_ = sa * opacity;
                    let backdrop = [cb[0], cb[1], cb[2], ab];
                    let source = [cs[0], cs[1], cs[2], sa];
                    let out = composite(mode, backdrop, source, opacity);
                    if as_ <= 0.0 {
                        assert_eq!(out, backdrop, "{mode:?}");
                        continue;
                    }
                    let ao = as_ + ab * (1.0 - as_);
                    for k in 0..3 {
                        let want =
                            ((1.0 - as_) * ab * cb[k] + (1.0 - ab) * as_ * cs[k] + as_ * ab * b[k])
                                / ao;
                        assert!(
                            (out[k] - want).abs() < 1e-6,
                            "{mode:?} ab={ab} sa={sa} opacity={opacity} ch={k}: {out:?} vs {want}"
                        );
                    }
                    assert!((out[3] - ao).abs() < 1e-6, "{mode:?}: {out:?}");
                }
            }
        }
    }
    // An opaque source over an opaque backdrop is exactly the blend function.
    for mode in BlendMode::ALL {
        let out = composite(
            mode,
            [cb[0], cb[1], cb[2], 1.0],
            [cs[0], cs[1], cs[2], 1.0],
            1.0,
        );
        let expected = blend_rgb(mode, cb, cs);
        for k in 0..3 {
            assert!((out[k] - expected[k]).abs() < 1e-6, "{mode:?}: {out:?}");
        }
        assert!((out[3] - 1.0).abs() < 1e-6);
    }
}

// ---------------------------------------------------------------------------
// Surface and float-pixel compositing helpers
// ---------------------------------------------------------------------------

fn has_loss(report: &LossReport, code: &str) -> bool {
    report
        .losses()
        .iter()
        .any(|entry| entry == code || entry.starts_with(&format!("{code}:")))
}

#[test]
fn rgba8_surface_composites_and_reports_quantization() {
    let backdrop =
        Surface::from_rgba8(2, 1, vec![200, 150, 100, 255, 30, 60, 90, 128]).expect("backdrop");
    let source =
        Surface::from_rgba8(2, 1, vec![100, 180, 220, 255, 240, 10, 20, 128]).expect("source");
    let (out, report) =
        composite_surface(&backdrop, &source, BlendMode::Multiply, 1.0).expect("composite");
    assert_eq!(out.color_type, ColorType::Rgba8);
    assert_eq!(out.color_space, ColorSpace::Srgb);
    assert_eq!((out.width, out.height), (2, 1));
    // 200*100/255 = 78.4 -> 78, 150*180/255 = 105.9 -> 106, 100*220/255 = 86.3 -> 86.
    assert_eq!(out.rgba8_at(0, 0).expect("pixel"), [78, 106, 86, 255]);
    assert!(has_loss(&report, LOSS_PRECISION_REDUCED), "{report}");
    assert!(!has_loss(&report, LOSS_LAYOUT_CONVERTED), "{report}");
    assert!(!has_loss(&report, LOSS_COLORSPACE_UNMANAGED), "{report}");

    // The second pixel matches the per-pixel formula rounded to 8-bit levels.
    let b = [30.0 / 255.0, 60.0 / 255.0, 90.0 / 255.0, 128.0 / 255.0];
    let s = [240.0 / 255.0, 10.0 / 255.0, 20.0 / 255.0, 128.0 / 255.0];
    let expected = composite(BlendMode::Multiply, b, s, 1.0)
        .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    assert_eq!(out.rgba8_at(1, 0).expect("pixel"), expected);
}

#[test]
fn rgba16_surface_keeps_16_bit_precision() {
    let backdrop = Surface::from_rgba16(1, 1, vec![0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF])
        .expect("backdrop");
    let source = Surface::from_rgba16(1, 1, vec![0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x80, 0x00])
        .expect("source");
    let (out, report) =
        composite_surface(&backdrop, &source, BlendMode::Normal, 1.0).expect("composite");
    assert_eq!(out.color_type, ColorType::Rgba16);
    assert_eq!(
        out.rgba16_at(0, 0).expect("pixel"),
        [0x8000, 0x8000, 0x8000, 0xFFFF]
    );
    assert_eq!(
        out.rgba16_pixels().expect("pixels"),
        [0x80, 0x00, 0x80, 0x00, 0x80, 0x00, 0xFF, 0xFF]
    );
    assert!(has_loss(&report, LOSS_PRECISION_REDUCED), "{report}");
    assert!(report.to_string().contains("16-bit"), "{report}");
    assert!(!has_loss(&report, LOSS_LAYOUT_CONVERTED), "{report}");
}

#[test]
fn mixed_layout_composite_reports_layout_and_precision() {
    let backdrop = Surface::from_rgba8(1, 1, vec![0, 0, 0, 255]).expect("backdrop");
    let source = Surface::from_rgba16(1, 1, vec![0xFF; 8]).expect("source");
    let (out, report) =
        composite_surface(&backdrop, &source, BlendMode::Normal, 1.0).expect("composite");
    assert_eq!(out.color_type, ColorType::Rgba8);
    assert_eq!(out.rgba8_at(0, 0).expect("pixel"), [255, 255, 255, 255]);
    assert!(has_loss(&report, LOSS_LAYOUT_CONVERTED), "{report}");
    assert!(has_loss(&report, LOSS_PRECISION_REDUCED), "{report}");
}

#[test]
fn unsupported_surfaces_and_inputs_are_refused_loudly() {
    let rgba8 = Surface::from_rgba8(1, 1, vec![10, 20, 30, 255]).expect("rgba8");

    // CMYK colour space.
    let cmyk = Surface::from_cmyk8(1, 1, vec![1, 2, 3, 4]).expect("cmyk");
    let error = composite_surface(&cmyk, &cmyk, BlendMode::Normal, 1.0).expect_err("cmyk refused");
    assert!(error.to_string().contains("colour space"), "{error}");
    assert!(error.to_string().contains("Cmyk"), "{error}");
    assert!(!error.is_faithful());

    // Gray colour space.
    let gray = Surface::from_gray_alpha8(1, 1, vec![10, 255]).expect("gray");
    let error = composite_surface(&rgba8, &gray, BlendMode::Normal, 1.0).expect_err("gray refused");
    assert!(error.to_string().contains("Gray"), "{error}");

    // sRGB colour space, but a colour type without straight RGBA channels.
    let rgb8 = Surface::from_rgb8(1, 1, vec![1, 2, 3]).expect("rgb8");
    let error = composite_surface(&rgb8, &rgb8, BlendMode::Normal, 1.0).expect_err("rgb8 refused");
    assert!(error.to_string().contains("RGB-8"), "{error}");

    let indexed = Surface::from_indexed8(
        1,
        1,
        vec![0],
        vec![PaletteEntry {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 255,
        }],
    )
    .expect("indexed");
    let error =
        composite_surface(&indexed, &rgba8, BlendMode::Normal, 1.0).expect_err("indexed refused");
    assert!(error.to_string().contains("indexed-8"), "{error}");

    // Unspecified colour space is refused rather than assumed sRGB.
    let unspecified = Surface::from_rgba8(1, 1, vec![10, 20, 30, 255])
        .expect("rgba8")
        .with_color_space(ColorSpace::Unspecified);
    let error = composite_surface(&unspecified, &rgba8, BlendMode::Normal, 1.0)
        .expect_err("unspecified refused");
    assert!(error.to_string().contains("Unspecified"), "{error}");

    // Mismatched dimensions.
    let wider = Surface::from_rgba8(2, 1, vec![0; 8]).expect("wider");
    let error = composite_surface(&rgba8, &wider, BlendMode::Normal, 1.0)
        .expect_err("dimension mismatch refused");
    assert!(error.to_string().contains("dimensions"), "{error}");

    // Non-finite opacity.
    let error = composite_surface(&rgba8, &rgba8, BlendMode::Normal, f32::NAN)
        .expect_err("NaN opacity refused");
    assert!(error.to_string().contains("opacity"), "{error}");
    let error = composite_surface(&rgba8, &rgba8, BlendMode::Normal, f32::INFINITY)
        .expect_err("infinite opacity refused");
    assert!(error.to_string().contains("opacity"), "{error}");

    // A malformed pixel buffer (stride corrupted through the public fields).
    let mut malformed = Surface::from_rgba8(1, 1, vec![10, 20, 30, 255]).expect("rgba8");
    malformed.stride = 1;
    let error = composite_surface(&malformed, &rgba8, BlendMode::Normal, 1.0)
        .expect_err("bad stride refused");
    assert!(error.to_string().contains("stride"), "{error}");
}

#[test]
fn icc_profiles_are_kept_or_reported() {
    let profile_a = IccProfile::named("a", vec![1, 2, 3]);
    let profile_b = IccProfile::named("b", vec![4, 5, 6]);
    let base = Surface::from_rgba8(1, 1, vec![10, 20, 30, 255]).expect("rgba8");
    let with_a = base.clone().with_icc_profile(profile_a.clone());
    let with_b = base.clone().with_icc_profile(profile_b.clone());

    // Same profile on both sides: kept, no colour-space loss.
    let (out, report) =
        composite_surface(&with_a, &with_a, BlendMode::Normal, 1.0).expect("same profile");
    assert_eq!(out.icc_profile, Some(profile_a.clone()));
    assert!(!has_loss(&report, LOSS_COLORSPACE_UNMANAGED), "{report}");

    // Different profiles: backdrop kept, loss reported.
    let (out, report) =
        composite_surface(&with_a, &with_b, BlendMode::Normal, 1.0).expect("different profiles");
    assert_eq!(out.icc_profile, Some(profile_a.clone()));
    assert!(has_loss(&report, LOSS_COLORSPACE_UNMANAGED), "{report}");

    // Backdrop carries a profile, source carries none: backdrop kept, loss reported.
    let (out, report) =
        composite_surface(&with_a, &base, BlendMode::Normal, 1.0).expect("source without profile");
    assert_eq!(out.icc_profile, Some(profile_a.clone()));
    assert!(has_loss(&report, LOSS_COLORSPACE_UNMANAGED), "{report}");

    // Source carries a profile, backdrop none: dropped with a loss report.
    let (out, report) =
        composite_surface(&base, &with_a, BlendMode::Normal, 1.0).expect("source profile dropped");
    assert_eq!(out.icc_profile, None);
    assert!(has_loss(&report, LOSS_COLORSPACE_UNMANAGED), "{report}");

    // Neither carries a profile: no colour-space loss.
    let (out, report) =
        composite_surface(&base, &base, BlendMode::Normal, 1.0).expect("no profile");
    assert_eq!(out.icc_profile, None);
    assert!(!has_loss(&report, LOSS_COLORSPACE_UNMANAGED), "{report}");
}

#[test]
fn f32_pixel_composite_preserves_precision() {
    let backdrop = [[0.2f32, 0.4, 0.6, 1.0]];
    let source = [[1.0f32, 1.0, 1.0, 1.0]];
    let (out, report) =
        composite_f32_pixels(&backdrop, &source, BlendMode::Normal, 0.1).expect("composite");
    assert_eq!(out.len(), 1);
    let r = out[0];
    for (got, want) in r.iter().zip([0.28f32, 0.46, 0.64, 1.0]) {
        assert!((got - want).abs() < 1e-6, "{r:?} vs {want}");
    }
    assert!(report.is_faithful(), "{report}");
    // The fractional result keeps precision beyond 8-bit levels.
    let eighth = (0.28f32 * 255.0).round() / 255.0;
    assert!((r[0] - eighth).abs() > 1e-4, "{r:?}");
}

#[test]
fn f32_pixel_composite_reports_range_and_non_finite() {
    // Out-of-range channels are reported as range_clamped.
    let (out, report) = composite_f32_pixels(
        &[[-0.5f32, 0.5, 2.0, 1.0]],
        &[[0.5f32, 0.5, 0.5, 1.0]],
        BlendMode::Normal,
        1.0,
    )
    .expect("composite");
    assert!(out[0].iter().all(|v| v.is_finite()), "{:?}", out[0]);
    assert!(has_loss(&report, LOSS_RANGE_CLAMPED), "{report}");
    assert!(!has_loss(&report, LOSS_NON_FINITE_VALUES), "{report}");

    // Non-finite channels are reported as non_finite_values.
    let (out, report) = composite_f32_pixels(
        &[[f32::NAN, 0.0, 0.0, 1.0]],
        &[[0.0f32, 0.0, 0.0, 1.0]],
        BlendMode::Normal,
        1.0,
    )
    .expect("composite");
    // NaN in the backdrop propagates through the weighted sum (0 * NaN is NaN).
    assert!(out[0][0].is_nan(), "{:?}", out[0]);
    assert_eq!(&out[0][1..], &[0.0, 0.0, 1.0]);
    assert!(has_loss(&report, LOSS_NON_FINITE_VALUES), "{report}");

    // NaN opacity propagates as NaN and is reported.
    let (out, report) = composite_f32_pixels(
        &[[0.2f32, 0.4, 0.6, 1.0]],
        &[[1.0f32, 0.0, 0.0, 1.0]],
        BlendMode::Normal,
        f32::NAN,
    )
    .expect("composite");
    assert!(out[0].iter().all(|v| v.is_nan()), "{:?}", out[0]);
    assert!(has_loss(&report, LOSS_NON_FINITE_VALUES), "{report}");
}

#[test]
fn f32_pixel_composite_rejects_mismatched_lengths() {
    let error = composite_f32_pixels(&[[0.0f32; 4]], &[], BlendMode::Normal, 1.0)
        .expect_err("mismatched lengths refused");
    assert!(error.to_string().contains("lengths"), "{error}");
    let (out, report) =
        composite_f32_pixels(&[], &[], BlendMode::Normal, 1.0).expect("empty composite");
    assert!(out.is_empty());
    assert!(report.is_faithful(), "{report}");
}
