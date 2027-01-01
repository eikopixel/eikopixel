// Ported from PhotoCraft's craft-cms (crates/cms, revision b3222ee8e7e6bcb4799c37f904c595f20f9baf5e):
// Copyright (c) 2026 ArtCraft Team and the PhotoCraft contributors.
// Licensed MIT OR Apache-2.0. See NOTICE, LICENSE-MIT and LICENSE-APACHE.
use eikopixel_cms::{Builtin, Curve, Intent, Mat3, Profile, Transform};

#[test]
fn test_curve_constructors() {
    // Gamma
    let g22 = Curve::gamma(2.2).expect("valid gamma");
    assert_eq!(g22, Curve::Gamma(2.2));

    let g10 = Curve::gamma(1.0).expect("gamma 1.0 is identity");
    assert_eq!(g10, Curve::Identity);

    let g_near = Curve::gamma(1.0 + 1e-7).expect("near-identity gamma normalized");
    assert_eq!(g_near, Curve::Identity);

    assert!(Curve::gamma(0.0).is_err());
    assert!(Curve::gamma(-2.2).is_err());
    assert!(Curve::gamma(f64::NAN).is_err());
    assert!(Curve::gamma(f64::INFINITY).is_err());

    // Parametric
    let p0 =
        Curve::parametric(0, [2.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]).expect("valid parametric type 0");
    assert_eq!(
        p0,
        Curve::Parametric {
            kind: 0,
            p: [2.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
        }
    );

    assert!(Curve::parametric(5, [0.0; 7]).is_err());
    assert!(Curve::parametric(0, [f64::NAN, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]).is_err());

    // Sampled table
    let table = Curve::from_table(vec![0.0, 0.5, 1.0]).expect("valid sampled table");
    assert_eq!(table, Curve::Table(vec![0.0, 0.5, 1.0]));

    assert!(Curve::from_table(vec![0.5]).is_err());
    assert!(Curve::from_table(vec![0.0, f32::NAN]).is_err());
    assert!(Curve::from_table(vec![0.0, -0.1, 1.0]).is_err());
    assert!(Curve::from_table(vec![0.0, 2.0]).is_err());
    assert!(Curve::from_table(vec![0.0, 1.0001]).is_err());
}

#[test]
fn test_profile_constructors() {
    let srgb = Builtin::Srgb.profile();
    let white_d65 = [0.95047, 1.0, 1.08883];

    // 1. Matrix shaper with already PCS D50-adapted matrix (e.g. read from ICC tags)
    let pcs_d50_matrix: Mat3 = [
        [0.4360747, 0.3850649, 0.1430804],
        [0.2225045, 0.7168786, 0.0606169],
        [0.0139322, 0.0971045, 0.7141733],
    ];
    let trc = [
        eikopixel_cms::curve::srgb_trc(),
        eikopixel_cms::curve::srgb_trc(),
        eikopixel_cms::curve::srgb_trc(),
    ];
    let custom_from_pcs = Profile::matrix_shaper(white_d65, pcs_d50_matrix, trc.clone())
        .expect("matrix shaper from PCS D50");
    assert_eq!(custom_from_pcs.color_space, eikopixel_cms::ColorSpace::Rgb);
    assert!(
        custom_from_pcs.same_colors(srgb),
        "custom profile from PCS D50 matrix should match reference sRGB"
    );

    // 2. Matrix shaper from unadapted D65 source primaries (undergoes single Bradford adaptation)
    let source_d65_matrix: Mat3 = [
        [0.4124564, 0.3575761, 0.1804375],
        [0.2126729, 0.7151522, 0.0721750],
        [0.0193339, 0.1191920, 0.9503041],
    ];
    let custom_from_source = Profile::from_source_matrix(white_d65, source_d65_matrix, trc)
        .expect("matrix shaper from source");
    assert!(
        custom_from_source.same_colors(srgb),
        "custom profile adapted from source primaries should match reference sRGB"
    );

    // Evaluate transform
    let xform = Transform::new(&custom_from_pcs, srgb, Intent::RelativeColorimetric, true)
        .expect("transform from custom RGB to sRGB");
    let mut out = [0.0f32; 3];
    xform.eval(&[0.5, 0.5, 0.5], &mut out).expect("eval");
    assert!((out[0] - 0.5).abs() < 1e-2);
    assert!((out[1] - 0.5).abs() < 1e-2);
    assert!((out[2] - 0.5).abs() < 1e-2);

    // Invalid matrix shaper inputs
    assert!(Profile::matrix_shaper(
        [0.0, 1.0, 1.0],
        pcs_d50_matrix,
        [Curve::Identity, Curve::Identity, Curve::Identity]
    )
    .is_err());
    assert!(Profile::matrix_shaper(
        [f64::NAN, 1.0, 1.0],
        pcs_d50_matrix,
        [Curve::Identity, Curve::Identity, Curve::Identity]
    )
    .is_err());
    let singular: Mat3 = [[0.0; 3]; 3];
    assert!(Profile::matrix_shaper(
        white_d65,
        singular,
        [Curve::Identity, Curve::Identity, Curve::Identity]
    )
    .is_err());

    // Near-degenerate matrix that is invertible before quantization but becomes singular after
    let d50 = [0.9642, 1.0, 0.8249];
    let near_degenerate: Mat3 = [
        [d50[0] - 0.000001, 0.000001, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 0.0, d50[2]],
    ];
    assert!(Profile::matrix_shaper(
        d50,
        near_degenerate,
        [Curve::Identity, Curve::Identity, Curve::Identity]
    )
    .is_err());

    // Gray profile
    let gray = Profile::gray(white_d65, Curve::gamma(2.2).expect("curve")).expect("gray profile");
    assert_eq!(gray.color_space, eikopixel_cms::ColorSpace::Gray);

    let gray_to_srgb = Transform::new(&gray, srgb, Intent::RelativeColorimetric, true)
        .expect("transform from gray to sRGB");
    let mut srgb_out = [0.0f32; 3];
    gray_to_srgb.eval(&[0.5], &mut srgb_out).expect("eval");
    assert!((srgb_out[0] - srgb_out[1]).abs() < 1e-3);
    assert!((srgb_out[1] - srgb_out[2]).abs() < 1e-3);
}

#[test]
fn constructor_never_returns_a_nonfinite_adaptation() {
    let matrix = [
        [0.4360747, 0.3850649, 0.1430804],
        [0.2225045, 0.7168786, 0.0606169],
        [0.0139322, 0.0971045, 0.7141733],
    ];
    for white in [
        [f64::MAX; 3],
        [f64::MIN_POSITIVE; 3],
        [1.0, 1.0, (0.8951 + 0.2664) / 0.1614],
    ] {
        if let Ok(profile) = Profile::matrix_shaper(
            white,
            matrix,
            [Curve::Identity, Curve::Identity, Curve::Identity],
        ) {
            assert!(
                profile
                    .chad
                    .unwrap()
                    .iter()
                    .flatten()
                    .all(|v| v.is_finite()),
                "nonfinite adaptation for {white:?}"
            );
        }
    }
}

#[test]
fn constructors_reject_values_that_saturate_icc_fixed_point() {
    assert!(Profile::gray([f64::MAX; 3], Curve::Identity).is_err());
    assert!(Profile::gray([f64::MIN_POSITIVE; 3], Curve::Identity).is_err());
    assert!(Curve::gamma(32768.0).is_err());
    assert!(Curve::gamma(f64::MIN_POSITIVE).is_err());
    assert!(Curve::parametric(0, [32768.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]).is_err());
    let matrix = [[40000.0, -39999.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    assert!(Profile::matrix_shaper(
        [0.9642, 1.0, 0.8249],
        matrix,
        [Curve::Identity, Curve::Identity, Curve::Identity]
    )
    .is_err());
}

#[test]
fn profile_constructors_validate_direct_curve_variants() {
    let white = [0.9642, 1.0, 0.8249];
    let matrix = [
        [0.4360747, 0.3850649, 0.1430804],
        [0.2225045, 0.7168786, 0.0606169],
        [0.0139322, 0.0971045, 0.7141733],
    ];
    for curve in [
        Curve::Gamma(f64::NAN),
        Curve::Gamma(32768.0),
        Curve::Parametric {
            kind: 5,
            p: [0.0; 7],
        },
        Curve::Table(vec![0.0, f32::NAN]),
        Curve::Table(vec![]),
    ] {
        assert!(Profile::gray(white, curve.clone()).is_err());
        assert!(Profile::matrix_shaper(
            white,
            matrix,
            [curve.clone(), Curve::Identity, Curve::Identity]
        )
        .is_err());
        assert!(Profile::from_source_matrix(
            white,
            matrix,
            [Curve::Identity, Curve::Identity, curve]
        )
        .is_err());
    }
}

#[test]
fn icc_fixed_point_boundaries_remain_accepted() {
    let max = f64::from(i32::MAX) / 65536.0;
    let min = f64::from(i32::MIN) / 65536.0;
    assert!(Curve::gamma(max).is_ok());
    assert!(Curve::gamma(1.0 / 65536.0).is_ok());
    assert!(Curve::parametric(4, [1.0, 1.0, min, max, 0.0, 0.0, 0.0]).is_ok());
    assert!(Profile::gray([max; 3], Curve::Identity).is_ok());
}
