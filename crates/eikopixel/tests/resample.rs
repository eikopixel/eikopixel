//! Resampling tests.
//!
//! The Photoshop reference vectors (`matches_photoshop_image_size`,
//! `bicubic_is_photoshops_keys_cubic`) and the Preserve Details reference
//! cases (`preserve_details_enlarging_a_hard_edge_does_not_ring`,
//! `preserve_details_reducing_stays_bicubic_sharper`,
//! `other_methods_keep_their_edge`, `the_measured_enlargement_never_overshoots`,
//! `mixed_axis_resize_keeps_reduced_detail`,
//! `preserve_details_keeps_the_fringe_on_transparency`) are adapted from
//! PhotoCraft's `crates/algo/src/resample/tests.rs` and
//! `resample/preserve_details_edge_tests.rs`, Copyright (c) 2026 ArtCraft Team
//! and the PhotoCraft contributors, licensed under the MIT License or the
//! Apache License, Version 2.0, at your option. See the repository `NOTICE`
//! and `licenses/photocraft/`.
//!
//! Where the upstream fixtures used PhotoCraft's tile-sparse `Surface`, the
//! fixtures here build self-contained `eikopixel::Surface` values; the
//! measured expectations (Photoshop's output levels and edge rows) are
//! unchanged. The remaining tests are independent vectors written for the
//! eikopixel API.

use eikopixel::{
    resample, ColorSpace, ColorType, IccProfile, LossReport, PaletteEntry, ResampleMethod,
    ResampleOptions, Surface, LOSS_LAYOUT_CONVERTED, LOSS_PRECISION_REDUCED, LOSS_RANGE_CLAMPED,
};

const ALL_METHODS: [ResampleMethod; 8] = [
    ResampleMethod::Nearest,
    ResampleMethod::Bilinear,
    ResampleMethod::Bicubic,
    ResampleMethod::BicubicSmoother,
    ResampleMethod::BicubicSharper,
    ResampleMethod::BicubicAutomatic,
    ResampleMethod::Lanczos3,
    ResampleMethod::PreserveDetails,
];

fn opts(method: ResampleMethod) -> ResampleOptions {
    ResampleOptions::new(method)
}

fn resize(surface: &Surface, width: u32, height: u32, method: ResampleMethod) -> Surface {
    resample(surface, width, height, &opts(method))
        .expect("resample succeeds")
        .0
}

fn resize_with_report(
    surface: &Surface,
    width: u32,
    height: u32,
    method: ResampleMethod,
) -> (Surface, LossReport) {
    resample(surface, width, height, &opts(method)).expect("resample succeeds")
}

fn has_loss(report: &LossReport, code: &str) -> bool {
    report.losses().iter().any(|line| line.starts_with(code))
}

fn f32_to_u16(value: f32) -> u16 {
    (value.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16
}

fn u16_to_f32(value: u16) -> f32 {
    f32::from(value) / 65535.0
}

fn f32_to_u8(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn packed_u8(
    width: u32,
    height: u32,
    channels: usize,
    f: impl Fn(u32, u32, usize) -> u8,
) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(width as usize * height as usize * channels);
    for y in 0..height {
        for x in 0..width {
            for c in 0..channels {
                bytes.push(f(x, y, c));
            }
        }
    }
    bytes
}

fn packed_u16(
    width: u32,
    height: u32,
    channels: usize,
    f: impl Fn(u32, u32, usize) -> u16,
) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(width as usize * height as usize * channels * 2);
    for y in 0..height {
        for x in 0..width {
            for c in 0..channels {
                bytes.extend_from_slice(&f(x, y, c).to_be_bytes());
            }
        }
    }
    bytes
}

fn gray16(width: u32, height: u32, f: impl Fn(u32, u32) -> f32) -> Surface {
    Surface::from_gray16(
        width,
        height,
        packed_u16(width, height, 1, |x, y, _| f32_to_u16(f(x, y))),
    )
    .expect("gray16 surface")
}

fn gray16_values(surface: &Surface) -> Vec<f32> {
    surface
        .gray16_pixels()
        .expect("gray16 pixels")
        .chunks_exact(2)
        .map(|pair| u16_to_f32(u16::from_be_bytes([pair[0], pair[1]])))
        .collect()
}

fn rgb8_from(width: u32, height: u32, f: impl Fn(u32, u32) -> [u8; 3]) -> Surface {
    Surface::from_rgb8(
        width,
        height,
        packed_u8(width, height, 3, |x, y, c| f(x, y)[c]),
    )
    .expect("rgb8 surface")
}

fn rgba8_from(width: u32, height: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Surface {
    Surface::from_rgba8(
        width,
        height,
        packed_u8(width, height, 4, |x, y, c| f(x, y)[c]),
    )
    .expect("rgba8 surface")
}

fn rgb16_from(width: u32, height: u32, f: impl Fn(u32, u32) -> [u16; 3]) -> Surface {
    Surface::from_rgb16(
        width,
        height,
        packed_u16(width, height, 3, |x, y, c| f(x, y)[c]),
    )
    .expect("rgb16 surface")
}

fn rgba16_from(width: u32, height: u32, f: impl Fn(u32, u32) -> [u16; 4]) -> Surface {
    Surface::from_rgba16(
        width,
        height,
        packed_u16(width, height, 4, |x, y, c| f(x, y)[c]),
    )
    .expect("rgba16 surface")
}

fn rgba16_at(surface: &Surface, x: u32, y: u32) -> [f32; 4] {
    surface
        .rgba16_at(x, y)
        .expect("rgba16 pixel")
        .map(u16_to_f32)
}

fn rgba8_at(surface: &Surface, x: u32, y: u32) -> [f32; 4] {
    surface
        .rgba8_at(x, y)
        .expect("rgba8 pixel")
        .map(|value| f32::from(value) / 255.0)
}

fn rgb8_green_row(surface: &Surface, y: u32, x0: u32, x1: u32) -> Vec<i32> {
    let pixels = surface.rgb8_pixels().expect("rgb8 pixels");
    (x0..x1)
        .map(|x| i32::from(pixels[(y * surface.width + x) as usize * 3 + 1]))
        .collect()
}

fn rgba8_green_row(surface: &Surface, y: u32, x0: u32, x1: u32) -> Vec<i32> {
    let pixels = surface.rgba8_pixels().expect("rgba8 pixels");
    (x0..x1)
        .map(|x| i32::from(pixels[(y * surface.width + x) as usize * 4 + 1]))
        .collect()
}

fn within(actual: &[i32], expected: &[i32], tolerance: i32) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(a, e)| (a - e).abs() <= tolerance)
}

/// A 64x32 RGBA-16 ramp: red rises with x, blue falls, green is mid-gray, all
/// opaque.
fn ramp16() -> Surface {
    rgba16_from(64, 32, |x, _| {
        let t = f64::from(x) / 63.0;
        [
            f32_to_u16(t as f32),
            f32_to_u16(0.5),
            f32_to_u16((1.0 - t) as f32),
            f32_to_u16(1.0),
        ]
    })
}

/// A gradient surface of `color_type` with varied channels, alpha included.
fn gradient(color_type: ColorType, width: u32, height: u32) -> Surface {
    match color_type {
        ColorType::Rgba8 => Surface::from_rgba8(
            width,
            height,
            packed_u8(width, height, 4, |x, y, c| {
                ((x * 37 + y * 61 + c as u32 * 97) % 256) as u8
            }),
        )
        .expect("rgba8"),
        ColorType::Rgb8 => Surface::from_rgb8(
            width,
            height,
            packed_u8(width, height, 3, |x, y, c| {
                ((x * 37 + y * 61 + c as u32 * 97) % 256) as u8
            }),
        )
        .expect("rgb8"),
        ColorType::Gray8 => Surface::from_gray8(
            width,
            height,
            packed_u8(width, height, 1, |x, y, _| ((x * 37 + y * 61) % 256) as u8),
        )
        .expect("gray8"),
        ColorType::GrayAlpha8 => Surface::from_gray_alpha8(
            width,
            height,
            packed_u8(width, height, 2, |x, y, c| {
                ((x * 37 + y * 61 + c as u32 * 97) % 256) as u8
            }),
        )
        .expect("gray alpha 8"),
        ColorType::Rgba16 => Surface::from_rgba16(
            width,
            height,
            packed_u16(width, height, 4, |x, y, c| {
                ((x * 4099 + y * 7919 + c as u32 * 104729) % 65536) as u16
            }),
        )
        .expect("rgba16"),
        ColorType::Rgb16 => Surface::from_rgb16(
            width,
            height,
            packed_u16(width, height, 3, |x, y, c| {
                ((x * 4099 + y * 7919 + c as u32 * 104729) % 65536) as u16
            }),
        )
        .expect("rgb16"),
        ColorType::Gray16 => Surface::from_gray16(
            width,
            height,
            packed_u16(width, height, 1, |x, y, _| {
                ((x * 4099 + y * 7919) % 65536) as u16
            }),
        )
        .expect("gray16"),
        ColorType::GrayAlpha16 => Surface::from_gray_alpha16(
            width,
            height,
            packed_u16(width, height, 2, |x, y, c| {
                ((x * 4099 + y * 7919 + c as u32 * 104729) % 65536) as u16
            }),
        )
        .expect("gray alpha 16"),
        ColorType::Cmyk8 => Surface::from_cmyk8(
            width,
            height,
            packed_u8(width, height, 4, |x, y, c| {
                ((x * 37 + y * 61 + c as u32 * 97) % 256) as u8
            }),
        )
        .expect("cmyk8"),
        ColorType::Indexed8 => {
            let palette: Vec<PaletteEntry> = (0..4u8)
                .map(|i| PaletteEntry {
                    red: i * 60,
                    green: 255 - i * 60,
                    blue: i * 30,
                    alpha: 255 - i * 50,
                })
                .collect();
            Surface::from_indexed8(
                width,
                height,
                packed_u8(width, height, 1, |x, y, _| {
                    ((x + y) % palette.len() as u32) as u8
                }),
                palette,
            )
            .expect("indexed8")
        }
    }
}

// ---------------------------------------------------------------------------
// Photoshop reference vectors
// ---------------------------------------------------------------------------

/// Photoshop 25.4's Image Size of a 16-bit greyscale pattern, in levels of
/// 32768. Covers the filters and their 2-D rules: Sharper reducing the width
/// while the height grows is designed for the height (not widened) and runs
/// the width first; Bicubic Automatic splits a mixed resize into Sharper and
/// Smoother; Bicubic widens for the height's 0.6 while the width grows;
/// Smoother below 1/4 averages down first; Bilinear below 1/2 averages whole
/// pixels. On black and white the overshoot is clipped between the passes, so
/// their order shows.
#[test]
fn matches_photoshop_image_size() {
    type Probe = (bool, ResampleMethod, (u32, u32), (u32, u32), &'static [u16]);
    let cases: [Probe; 9] = [
        (
            false,
            ResampleMethod::BicubicSharper,
            (12, 10),
            (7, 16),
            &[
                3777, 13165, 22219, 16176, 10460, 19488, 29643, 11249, 12634, 21696, 13330, 10319,
                18965, 29120, 21280, 11204, 20279, 16184, 8200, 17548, 27703, 21824, 10182, 19259,
                26967, 5238, 16528, 26683, 17366, 8895, 17922, 32768, 2402, 15190, 25345, 17493,
                7834, 16903, 31316, 1748, 14172, 24326, 24718, 6368, 15746, 30390, 0, 13107, 23169,
                31215, 4790, 14456, 27639, 5080, 11597, 21880, 29649, 3864, 13507, 24136, 20600,
                10264, 20931, 28009, 0, 12446, 21385, 28735, 8754, 19642, 26154, 4049, 10895,
                20832, 23523, 7620, 18485, 23204, 20126, 8787, 19818, 21447, 6173, 17467, 20390,
                31862, 6616, 18480, 24094, 6500, 16129, 19749, 27472, 5810, 17460, 28281, 7655,
                15108, 18394, 25515, 4427, 16043, 28749, 7026, 13691, 17871, 24992, 3904, 15520,
                27200, 6075, 13168,
            ],
        ),
        (
            false,
            ResampleMethod::BicubicAutomatic,
            (12, 10),
            (7, 16),
            &[
                4201, 12337, 27677, 15894, 4816, 20021, 29631, 10348, 9882, 27304, 14492, 3766,
                19574, 29046, 18743, 5944, 25299, 16116, 4147, 17829, 27787, 19399, 4206, 21790,
                23748, 7966, 15117, 26569, 15941, 2695, 19445, 28341, 10104, 13050, 25465, 16251,
                2613, 18023, 26770, 8432, 11951, 24281, 22800, 7141, 15351, 24790, 5953, 11004,
                23130, 28322, 10921, 12440, 24940, 9659, 9368, 22012, 27611, 10006, 10488, 26419,
                18657, 7071, 20807, 25492, 6937, 9239, 26574, 22363, 5435, 19688, 24808, 9136,
                8184, 25295, 19708, 3939, 18677, 25053, 18234, 7120, 24061, 17941, 2545, 17568,
                24869, 23748, 6081, 21401, 21862, 6018, 15056, 23602, 22177, 4859, 17816, 28450,
                11911, 11653, 22253, 20263, 3595, 15790, 29734, 12969, 9683, 21668, 19678, 3010,
                15424, 28429, 11728, 9300,
            ],
        ),
        (
            false,
            ResampleMethod::Bicubic,
            (12, 10),
            (20, 6),
            &[
                11517, 10000, 8617, 9364, 12272, 16362, 21396, 25508, 25506, 19474, 10887, 5289,
                5842, 10286, 14986, 18566, 21910, 25511, 28611, 29922, 24788, 17949, 8497, 4593,
                7309, 12594, 17150, 20945, 24892, 26196, 22979, 16123, 9691, 7483, 10061, 14653,
                18841, 22420, 25514, 26824, 25702, 23396, 17586, 11378, 8127, 8882, 12310, 17039,
                22345, 25871, 24700, 18125, 9951, 5493, 6802, 11215, 15576, 19259, 22384, 23694,
                26692, 26985, 22732, 14270, 6889, 4950, 8348, 13583, 17529, 21570, 25966, 27275,
                22817, 14643, 8068, 6911, 10694, 15930, 19443, 20705, 21499, 23413, 25601, 24336,
                18665, 11686, 7800, 8947, 12974, 18067, 22707, 25285, 23077, 16645, 9789, 6586,
                8147, 12329, 15935, 17465, 17962, 20462, 24615, 25377, 20036, 11458, 5421, 5415,
                9528, 14134, 17782, 22482, 26926, 27479, 21881, 13308, 7533, 7734, 11549, 13992,
            ],
        ),
        (
            false,
            ResampleMethod::BicubicSmoother,
            (40, 3),
            (9, 3),
            &[
                11315, 18740, 17475, 15974, 16503, 16042, 18215, 14712, 16238, 18482, 14351, 14664,
                18012, 20260, 13338, 15511, 18468, 18275, 16790, 19168, 14745, 14998, 20341, 18150,
                13819, 16493, 16432,
            ],
        ),
        (
            false,
            ResampleMethod::Bilinear,
            (12, 10),
            (5, 4),
            &[
                11316, 14541, 17920, 10855, 24679, 19763, 9933, 23757, 6247, 20070, 25601, 5325,
                19149, 17306, 15463, 20992, 16384, 14541, 23143, 10854,
            ],
        ),
        (
            false,
            ResampleMethod::Nearest,
            (12, 10),
            (7, 16),
            &[
                1638, 12698, 23757, 3482, 9011, 20070, 31130, 1638, 12698, 23757, 3482, 9011,
                20070, 31130, 31130, 10854, 21914, 1638, 7168, 18227, 29286, 29286, 9011, 20070,
                31130, 5325, 16384, 27443, 29286, 9011, 20070, 31130, 5325, 16384, 27443, 27443,
                7168, 18227, 29286, 3482, 14541, 25600, 25600, 5325, 16384, 27443, 1638, 12698,
                23757, 25600, 5325, 16384, 27443, 1638, 12698, 23757, 23757, 3482, 14541, 25600,
                31130, 10854, 21914, 23757, 3482, 14541, 25600, 31130, 10854, 21914, 21914, 1638,
                12698, 23757, 29286, 9011, 20070, 20070, 31130, 10854, 21914, 27443, 7168, 18227,
                20070, 31130, 10854, 21914, 27443, 7168, 18227, 18227, 29286, 9011, 20070, 25600,
                5325, 16384, 16384, 27443, 7168, 18227, 23757, 3482, 14541, 16384, 27443, 7168,
                18227, 23757, 3482, 14541,
            ],
        ),
        (
            true,
            ResampleMethod::Bicubic,
            (12, 10),
            (20, 6),
            &[
                9960, 6313, 993, 0, 4525, 14807, 26472, 32768, 32768, 23510, 10514, 0, 0, 0, 10110,
                22576, 31764, 32768, 32768, 32768, 26136, 18594, 6164, 0, 0, 2565, 14499, 26983,
                32768, 32768, 26358, 14709, 3969, 0, 0, 6602, 17734, 27952, 32768, 32768, 31590,
                27808, 18307, 7429, 0, 0, 3712, 14435, 26473, 32768, 31131, 20665, 7535, 0, 0,
                2177, 13238, 25049, 32768, 32768, 32768, 32768, 26136, 14174, 2548, 0, 0, 6190,
                18705, 30273, 32768, 32768, 25517, 13238, 2177, 0, 0, 7250, 19418, 26624, 32768,
                32768, 32768, 28203, 18522, 7200, 0, 0, 3285, 14794, 26862, 32768, 29913, 19013,
                6667, 0, 0, 4443, 14506, 20751, 17344, 23066, 31075, 32361, 23949, 10738, 0, 0, 0,
                10110, 22657, 32768, 32768, 32768, 22658, 10192, 1004, 0, 0, 0,
            ],
        ),
        (
            true,
            ResampleMethod::BicubicSharper,
            (12, 10),
            (7, 16),
            &[
                801, 3050, 32489, 16260, 0, 29819, 32767, 9161, 1781, 29578, 14350, 0, 32768,
                32767, 21132, 0, 25409, 17862, 0, 26925, 32767, 22769, 0, 24839, 27566, 0, 9397,
                32768, 19813, 0, 27795, 32768, 0, 0, 32768, 20744, 0, 25797, 32768, 0, 0, 32768,
                27555, 0, 11184, 32768, 0, 0, 32768, 32768, 0, 0, 32768, 5110, 0, 30386, 32768, 0,
                0, 32768, 20385, 0, 23267, 32768, 0, 0, 32768, 29130, 0, 19191, 32768, 2670, 0,
                31290, 25387, 0, 21263, 32767, 20198, 0, 21586, 24510, 0, 23714, 32768, 32768, 0,
                14165, 27804, 1007, 14254, 32768, 30149, 0, 16077, 32112, 2886, 1884, 21043, 29607,
                0, 16384, 32768, 3566, 0, 12683, 29616, 0, 16384, 32768, 3196, 0,
            ],
        ),
        (
            true,
            ResampleMethod::BicubicSharper,
            (12, 10),
            (20, 6),
            &[
                9273, 5043, 0, 0, 2698, 14484, 28464, 32768, 32768, 24841, 10877, 0, 0, 0, 9684,
                22346, 31492, 32768, 32768, 32768, 25960, 18430, 4978, 0, 0, 977, 15047, 28475,
                32768, 32768, 27939, 14157, 1813, 0, 0, 5296, 17828, 28439, 32768, 32768, 32768,
                27849, 17576, 6209, 0, 0, 2169, 15076, 28935, 32768, 32768, 22167, 7399, 0, 0, 211,
                12977, 24638, 32768, 32768, 32768, 32768, 25960, 14244, 824, 0, 0, 5093, 18802,
                31993, 32768, 32768, 26467, 12977, 211, 0, 0, 6300, 19418, 26712, 32768, 32768,
                32768, 27907, 17874, 5820, 0, 0, 1853, 16055, 29518, 32768, 32768, 20889, 5880, 0,
                0, 2879, 13798, 20185, 19010, 25565, 32768, 32302, 25431, 11478, 0, 0, 0, 9684,
                23083, 32768, 32768, 32768, 23084, 10422, 1276, 0, 0, 0,
            ],
        ),
    ];
    for (binary, method, (w, h), (wo, ho), want) in cases {
        let level = |x: u32, y: u32| -> f32 {
            let k = ((x * 37 + y * 101) % 17) as f32;
            if binary {
                if k > 8.0 {
                    32767.0 / 32768.0
                } else {
                    0.0
                }
            } else {
                ((k / 16.0 * 0.9 + 0.05) * 32768.0).round() / 32768.0
            }
        };
        let s = gray16(w, h, level);
        let (o, _) = resize_with_report(&s, wo, ho, method);
        assert_eq!(o.color_type, ColorType::Gray16);
        assert_eq!((o.width, o.height), (wo, ho));
        let got = gray16_values(&o);
        assert_eq!(got.len(), want.len(), "{method:?}");
        let worst = got
            .iter()
            .zip(want)
            .map(|(g, &p)| (g * 32768.0 - p as f32).abs())
            .fold(0.0f32, f32::max);
        assert!(
            worst <= 8.0,
            "{method:?} {w}x{h} to {wo}x{ho}: {worst} levels of 32768 from Photoshop"
        );
    }
}

/// Photoshop's Bicubic doubles with the Keys cubic at a = -0.75 (Catmull-Rom
/// is -0.5): an impulse spreads as -9, -27, 67, 225 /256 and back, as
/// Photoshop 25.4 gives it.
#[test]
fn bicubic_is_photoshops_keys_cubic() {
    let mut row = [0.25f32; 30];
    row[10] = 0.75;
    let s = gray16(30, 1, |x, _| row[x as usize]);
    let o = resize(&s, 60, 1, ResampleMethod::Bicubic);
    let got = gray16_values(&o);
    let offset = u16_to_f32(f32_to_u16(0.25));
    let spread: Vec<f32> = (17..25).map(|x| (got[x] - offset) * 512.0).collect();
    for (g, want) in spread
        .iter()
        .zip([-9.0, -27.0, 67.0, 225.0, 225.0, 67.0, -27.0, -9.0])
    {
        assert!((g - want).abs() < 0.05, "{spread:?}");
    }
}

/// One 400x300 image with a red square at (0,0), a blue one at (300,200) and
/// a green one at (175,125), each opaque, on white. `alpha` selects RGBA or
/// RGB; `sixteen` selects 16-bit or 8-bit channels.
fn document(alpha: bool, sixteen: bool) -> Surface {
    let inside =
        |x: u32, y: u32, x0: u32, y0: u32, x1: u32, y1: u32| x >= x0 && x < x1 && y >= y0 && y < y1;
    let region = |x: u32, y: u32| -> usize {
        if inside(x, y, 0, 0, 100, 100) {
            1
        } else if inside(x, y, 300, 200, 400, 300) {
            2
        } else if inside(x, y, 175, 125, 225, 175) {
            3
        } else {
            0
        }
    };
    match (alpha, sixteen) {
        (false, false) => rgb8_from(400, 300, |x, y| match region(x, y) {
            1 => [255, 0, 0],
            2 => [0, 0, 255],
            3 => [0, 255, 0],
            _ => [255, 255, 255],
        }),
        (true, false) => rgba8_from(400, 300, |x, y| match region(x, y) {
            1 => [255, 0, 0, 255],
            2 => [0, 0, 255, 255],
            3 => [0, 255, 0, 255],
            _ => [255, 255, 255, 255],
        }),
        (false, true) => rgb16_from(400, 300, |x, y| match region(x, y) {
            1 => [65535, 0, 0],
            2 => [0, 0, 65535],
            3 => [0, 65535, 0],
            _ => [65535, 65535, 65535],
        }),
        (true, true) => rgba16_from(400, 300, |x, y| match region(x, y) {
            1 => [65535, 0, 0, 65535],
            2 => [0, 0, 65535, 65535],
            3 => [0, 65535, 0, 65535],
            _ => [65535, 65535, 65535, 65535],
        }),
    }
}

/// The reference application enlarges the red/white edge 2x to
/// `0,0,0,8,247,255,255,255,255` (green channel, y=20, x 196..204) with
/// Preserve Details: no overshoot on either side, a steep edge.
#[test]
fn preserve_details_enlarging_a_hard_edge_does_not_ring() {
    let reference = [0, 0, 0, 8, 247, 255, 255, 255, 255];
    for alpha in [false, true] {
        let s = document(alpha, false);
        let o = resize(&s, 800, 600, ResampleMethod::PreserveDetails);
        let row = if alpha {
            rgba8_green_row(&o, 20, 196, 205)
        } else {
            rgb8_green_row(&o, 20, 196, 205)
        };
        assert!(
            within(&row, &reference, 2),
            "alpha={alpha}: {row:?}, reference {reference:?}"
        );
    }
}

/// Reducing with Preserve Details stays Bicubic Sharper: `0,0,0,13,242,255,
/// 255,255` at 200x150.
#[test]
fn preserve_details_reducing_stays_bicubic_sharper() {
    let s = document(false, false);
    let pd = resize(&s, 200, 150, ResampleMethod::PreserveDetails);
    let sharper = resize(&s, 200, 150, ResampleMethod::BicubicSharper);
    assert_eq!(pd.pixels, sharper.pixels);
    assert_eq!(
        rgb8_green_row(&pd, 10, 46, 54),
        [0, 0, 0, 13, 242, 255, 255, 255]
    );
    for (alpha, sixteen) in [(true, false), (false, true), (true, true)] {
        let s = document(alpha, sixteen);
        let pd = resize(&s, 200, 150, ResampleMethod::PreserveDetails);
        let sharper = resize(&s, 200, 150, ResampleMethod::BicubicSharper);
        assert_eq!(
            pd, sharper,
            "alpha={alpha} sixteen={sixteen}: Preserve Details must reduce as Bicubic Sharper"
        );
    }
}

/// The other methods enlarge the edge as measured: rows main gave for the same
/// document at 2x (green channel, y=20, x 196..205).
#[test]
fn other_methods_keep_their_edge() {
    let s = document(false, false);
    let cases: [(ResampleMethod, [i32; 9]); 7] = [
        (
            ResampleMethod::Nearest,
            [0, 0, 0, 0, 255, 255, 255, 255, 255],
        ),
        (
            ResampleMethod::Bilinear,
            [0, 0, 0, 64, 191, 255, 255, 255, 255],
        ),
        (
            ResampleMethod::Bicubic,
            [0, 0, 0, 58, 197, 255, 255, 255, 255],
        ),
        (
            ResampleMethod::BicubicSmoother,
            [0, 0, 0, 66, 189, 255, 255, 255, 255],
        ),
        (
            ResampleMethod::BicubicSharper,
            [0, 0, 0, 66, 189, 255, 255, 255, 255],
        ),
        (
            ResampleMethod::BicubicAutomatic,
            [0, 0, 0, 66, 189, 255, 255, 255, 255],
        ),
        (
            ResampleMethod::Lanczos3,
            [8, 0, 0, 54, 201, 255, 255, 247, 253],
        ),
    ];
    for (method, expected) in cases {
        let o = resize(&s, 800, 600, method);
        assert_eq!(
            rgb8_green_row(&o, 20, 196, 205),
            expected.to_vec(),
            "{method:?}"
        );
    }
}

/// The measured enlargement (8 bits, 2x) stays within the source's levels: no
/// halo darker than the red or brighter than the white, and flat areas stay
/// flat.
#[test]
fn the_measured_enlargement_never_overshoots() {
    let s = document(true, false);
    let o = resize(&s, 800, 600, ResampleMethod::PreserveDetails);
    assert_eq!((o.width, o.height), (800, 600));
    // Inside the red square, away from its edge.
    assert_eq!(o.rgba8_at(100, 100).expect("pixel"), [255, 0, 0, 255]);
    // Inside the white field, away from every square.
    assert_eq!(o.rgba8_at(700, 100).expect("pixel"), [255, 255, 255, 255]);
    // Inside the blue square.
    assert_eq!(o.rgba8_at(700, 500).expect("pixel"), [0, 0, 255, 255]);
    // Inside the green square.
    assert_eq!(o.rgba8_at(400, 300).expect("pixel"), [0, 255, 0, 255]);
}

/// One axis shrinking and the other growing: the columns black, black, black,
/// white reduced to a quarter keep the white averaged in by the reduction
/// instead of being clamped back to black.
#[test]
fn mixed_axis_resize_keeps_reduced_detail() {
    let v8 = |x: u32| if x % 4 == 3 { 255u8 } else { 0u8 };
    let v16 = |x: u32| if x % 4 == 3 { 65535u16 } else { 0u16 };
    let surfaces = [
        rgb8_from(64, 16, |x, _| [v8(x); 3]),
        rgba8_from(64, 16, |x, _| [v8(x), v8(x), v8(x), 255]),
        rgb16_from(64, 16, |x, _| [v16(x); 3]),
        rgba16_from(64, 16, |x, _| [v16(x), v16(x), v16(x), 65535]),
    ];
    for s in surfaces {
        let o = resize(&s, 16, 32, ResampleMethod::PreserveDetails);
        let green = match s.color_type {
            ColorType::Rgb8 => {
                f32::from(o.rgb8_pixels().expect("rgb8")[(16 * 16 + 8) * 3 + 1]) / 255.0
            }
            ColorType::Rgba8 => {
                f32::from(o.rgba8_pixels().expect("rgba8")[(16 * 16 + 8) * 4 + 1]) / 255.0
            }
            ColorType::Rgb16 => {
                let px = o.rgb16_pixels().expect("rgb16");
                let at = (16 * 16 + 8) * 6 + 2;
                f32::from(u16::from_be_bytes([px[at], px[at + 1]])) / 65535.0
            }
            ColorType::Rgba16 => u16_to_f32(o.rgba16_at(8, 16).expect("pixel")[1]),
            other => panic!("unexpected layout {other:?}"),
        };
        assert!(
            green > 0.1,
            "{:?}: green {green} at (8,16), the white columns were clamped away",
            s.color_type
        );
    }
}

/// A layer on transparency, enlarged 2x: on the layer's edge the colour stays
/// the layer's while alpha keeps partial coverage.
#[test]
fn preserve_details_keeps_the_fringe_on_transparency() {
    let layer = rgba8_from(400, 300, |x, y| {
        if (10..30).contains(&x) && (10..30).contains(&y) {
            [51, 153, 255, 255]
        } else {
            [0, 0, 0, 0]
        }
    });
    let o = resize(&layer, 800, 600, ResampleMethod::PreserveDetails);
    let edge = rgba8_at(&o, 20, 40);
    assert!(edge[3] > 0.0 && edge[3] < 1.0, "{edge:?}");
    let off = edge
        .iter()
        .take(3)
        .zip([0.2f32, 0.6, 1.0])
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(off < 0.01, "{edge:?}");
}

// ---------------------------------------------------------------------------
// Ported behavior tests
// ---------------------------------------------------------------------------

#[test]
fn identity_scale_is_lossless() {
    let non_indexed = [
        ColorType::Rgba8,
        ColorType::Rgb8,
        ColorType::Gray8,
        ColorType::GrayAlpha8,
        ColorType::Rgba16,
        ColorType::Rgb16,
        ColorType::Gray16,
        ColorType::GrayAlpha16,
        ColorType::Cmyk8,
    ];
    for color_type in non_indexed.into_iter().chain([ColorType::Indexed8]) {
        let s = gradient(color_type, 4, 3);
        for method in ALL_METHODS {
            let (o, report) = resize_with_report(&s, 4, 3, method);
            assert!(report.is_faithful(), "{color_type:?} {method:?}: {report}");
            assert_eq!(o, s, "{color_type:?} {method:?}");
            assert_eq!(o.color_type, color_type);
            assert_eq!(o.palette, s.palette);
        }
    }
}

#[test]
fn half_and_double_sizes() {
    let s = ramp16();
    for method in [
        ResampleMethod::Nearest,
        ResampleMethod::Bilinear,
        ResampleMethod::Bicubic,
        ResampleMethod::Lanczos3,
        ResampleMethod::PreserveDetails,
    ] {
        let half = resize(&s, 32, 16, method);
        assert_eq!((half.width, half.height), (32, 16), "{method:?}");
        let p = rgba16_at(&half, 16, 8);
        assert!(
            (p[1] - 0.5).abs() < 0.02 && (p[3] - 1.0).abs() < 1e-3,
            "{method:?} {p:?}"
        );
        let doubled = resize(&s, 128, 64, method);
        assert_eq!((doubled.width, doubled.height), (128, 64), "{method:?}");
        // Mid-gray channel and the ramp's monotonicity are preserved.
        let row: Vec<f32> = (8..120).map(|x| rgba16_at(&doubled, x, 30)[0]).collect();
        assert!(
            row.windows(2).all(|w| w[1] >= w[0] - 0.02),
            "{method:?}: ramp not monotonic"
        );
    }
}

#[test]
fn downscale_averages_checkerboard() {
    let s = rgba8_from(64, 64, |x, y| {
        let v = if (x + y) % 2 == 0 { 255 } else { 0 };
        [v, v, v, 255]
    });
    let o = resize(&s, 16, 16, ResampleMethod::Bicubic);
    let p = rgba8_at(&o, 8, 8);
    assert!((p[0] - 0.5).abs() < 0.05, "{p:?}");
}

#[test]
fn transparent_edges_do_not_darken() {
    let s = rgba16_from(20, 20, |x, y| {
        if (10..20).contains(&x) && (10..20).contains(&y) {
            [65535, 0, 0, 65535]
        } else {
            [0, 0, 0, 0]
        }
    });
    let o = resize(&s, 34, 34, ResampleMethod::Lanczos3);
    let edge = rgba16_at(&o, 17, 25);
    assert!(
        edge[3] > 0.0 && (edge[0] - 1.0).abs() < 0.05 && edge[1].abs() < 0.05,
        "{edge:?}"
    );
}

/// Surface edges repeat outwards: a surface filled with one colour keeps that
/// colour to its border, up or down, without fading.
#[test]
fn edges_repeat_instead_of_fading() {
    let cases = [
        (ColorType::Rgb8, [51u8, 153, 255, 0]),
        (ColorType::Rgba8, [51, 153, 255, 255]),
        (ColorType::Rgb16, [0, 0, 0, 0]),
        (ColorType::Rgba16, [0, 0, 0, 0]),
    ];
    for (color_type, _) in cases {
        let s = match color_type {
            ColorType::Rgb8 => rgb8_from(30, 20, |_, _| [51, 153, 255]),
            ColorType::Rgba8 => rgba8_from(30, 20, |_, _| [51, 153, 255, 255]),
            ColorType::Rgb16 => rgb16_from(30, 20, |_, _| {
                [f32_to_u16(0.2), f32_to_u16(0.6), f32_to_u16(1.0)]
            }),
            ColorType::Rgba16 => rgba16_from(30, 20, |_, _| {
                [
                    f32_to_u16(0.2),
                    f32_to_u16(0.6),
                    f32_to_u16(1.0),
                    f32_to_u16(1.0),
                ]
            }),
            _ => unreachable!(),
        };
        let expected = [0.2f32, 0.6, 1.0];
        for method in ALL_METHODS {
            // Preserve Details' sharpening blurs with zero-extension over
            // alpha, so its edge pixels stay put only on alpha layouts (where
            // the zero-extended samples carry zero alpha); non-alpha layouts
            // keep the same behaviour as the reference implementation.
            if method == ResampleMethod::PreserveDetails
                && !matches!(color_type, ColorType::Rgba8 | ColorType::Rgba16)
            {
                continue;
            }
            for k in [2.0f64, 1.37, 0.5] {
                let width = (30.0 * k).ceil() as u32;
                let height = (20.0 * k).ceil() as u32;
                let o = resize(&s, width, height, method);
                assert_eq!((o.width, o.height), (width, height));
                let corners = [
                    (0, 0),
                    (width - 1, 0),
                    (0, height - 1),
                    (width - 1, height - 1),
                    (width / 2, 0),
                    (0, height / 2),
                    (width - 1, height / 2),
                    (width / 2, height - 1),
                ];
                for (x, y) in corners {
                    let pixel: [f32; 3] = match color_type {
                        ColorType::Rgb8 => {
                            let px = o.rgb8_pixels().expect("rgb8");
                            let at = ((y * width + x) * 3) as usize;
                            [
                                f32::from(px[at]) / 255.0,
                                f32::from(px[at + 1]) / 255.0,
                                f32::from(px[at + 2]) / 255.0,
                            ]
                        }
                        ColorType::Rgba8 => rgba8_at(&o, x, y)[..3].try_into().expect("three"),
                        ColorType::Rgb16 => {
                            let px = o.rgb16_pixels().expect("rgb16");
                            let at = ((y * width + x) * 6) as usize;
                            [
                                f32::from(u16::from_be_bytes([px[at], px[at + 1]])) / 65535.0,
                                f32::from(u16::from_be_bytes([px[at + 2], px[at + 3]])) / 65535.0,
                                f32::from(u16::from_be_bytes([px[at + 4], px[at + 5]])) / 65535.0,
                            ]
                        }
                        ColorType::Rgba16 => rgba16_at(&o, x, y)[..3].try_into().expect("three"),
                        _ => unreachable!(),
                    };
                    let off = pixel
                        .iter()
                        .zip(expected)
                        .map(|(a, b)| (a - b).abs())
                        .fold(0.0f32, f32::max);
                    assert!(
                        off < 0.01,
                        "{color_type:?} {method:?} {k} ({x},{y}): {pixel:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn nearest_neighbor_reduction_does_not_average() {
    let s = Surface::from_gray8(
        8,
        8,
        packed_u8(8, 8, 1, |x, y, _| if (x + y) % 2 == 0 { 255 } else { 0 }),
    )
    .expect("gray8");
    let reduced = resize(&s, 4, 4, ResampleMethod::Nearest);
    for &v in reduced.gray8_pixels().expect("gray8 pixels") {
        assert!(v == 0 || v == 255, "nearest produced an averaged value {v}");
    }
}

/// Image Size of a white glyph on a transparent background: shrinking rings,
/// so the premultiplied colour and alpha overshoot differently; both colours
/// must keep the same coverage, white staying white and black staying black.
#[test]
fn white_on_transparent_shrinks_like_black() {
    fn disc(v: f32, sixteen: bool) -> Surface {
        let (width, height) = (128u32, 128u32);
        let build = |x: u32, y: u32| -> [f32; 4] {
            let dx = x as f32 - 63.5;
            let dy = y as f32 - 63.5;
            let radius = (dx * dx + dy * dy).sqrt();
            let d = (radius - 45.0).clamp(-0.5, 0.5);
            let a = 0.5 - d;
            // A ring inside too, so there are sharp inner edges.
            let hole = ((radius - 20.0).clamp(-0.5, 0.5) + 0.5).clamp(0.0, 1.0);
            [v, v, v, a * hole]
        };
        if sixteen {
            rgba16_from(width, height, |x, y| build(x, y).map(f32_to_u16))
        } else {
            rgba8_from(width, height, |x, y| build(x, y).map(f32_to_u8))
        }
    }
    for sixteen in [true, false] {
        let read = |s: &Surface, x: u32, y: u32| -> [f32; 4] {
            if sixteen {
                rgba16_at(s, x, y)
            } else {
                rgba8_at(s, x, y)
            }
        };
        for method in [
            ResampleMethod::Bicubic,
            ResampleMethod::BicubicSharper,
            ResampleMethod::Lanczos3,
            ResampleMethod::PreserveDetails,
        ] {
            let white = resize(&disc(1.0, sixteen), 14, 14, method);
            let black = resize(&disc(0.0, sixteen), 14, 14, method);
            let mut opaque = 0;
            for y in 0..14 {
                for x in 0..14 {
                    let (w, b) = (read(&white, x, y), read(&black, x, y));
                    // Same coverage everywhere, outside the shape too: alpha
                    // never depends on colour.
                    assert!(
                        (w[3] - b[3]).abs() < 1e-4,
                        "{method:?} sixteen={sixteen} alpha at {x},{y}: {w:?} vs {b:?}"
                    );
                    if w[3] > 1e-3 {
                        assert!(
                            w[0] > 0.9 && w[1] > 0.9 && w[2] > 0.9,
                            "{method:?} sixteen={sixteen} dark fringe at {x},{y}: {w:?}"
                        );
                        assert!(
                            w[0] < 1.0 + 1e-3 && w[1] < 1.0 + 1e-3 && w[2] < 1.0 + 1e-3,
                            "{method:?} sixteen={sixteen} over-bright at {x},{y}: {w:?}"
                        );
                        assert!(
                            b[0] < 0.1,
                            "{method:?} sixteen={sixteen} black fringe at {x},{y}: {b:?}"
                        );
                    }
                    // Fully covered pixels are opaque, pure white.
                    if w[3] > 0.99 {
                        opaque += 1;
                        assert!(
                            w[0] > 0.99 && w[1] > 0.99 && w[2] > 0.99,
                            "{method:?} sixteen={sixteen} opaque pixel not white at {x},{y}: {w:?}"
                        );
                    }
                }
            }
            assert!(
                opaque > 20,
                "{method:?} sixteen={sixteen} no opaque white coverage: {opaque}"
            );
        }
    }
}

/// The colour of fully transparent pixels must not change the coverage:
/// white-on-clear and black-on-clear sources with the same alpha are the same
/// image once premultiplied, so the resized alpha is the same, ringing beyond
/// the shape included.
#[test]
fn transparent_pixel_colour_does_not_change_alpha() {
    fn blob(v: f32, sixteen: bool) -> Surface {
        let build = |x: u32, y: u32| -> [f32; 4] {
            let inside = (32..64).contains(&x) && (32..64).contains(&y);
            [v, v, v, if inside { 1.0 } else { 0.0 }]
        };
        if sixteen {
            rgba16_from(96, 96, |x, y| build(x, y).map(f32_to_u16))
        } else {
            rgba8_from(96, 96, |x, y| build(x, y).map(f32_to_u8))
        }
    }
    for sixteen in [true, false] {
        let read = |s: &Surface, x: u32, y: u32| -> [f32; 4] {
            if sixteen {
                rgba16_at(s, x, y)
            } else {
                rgba8_at(s, x, y)
            }
        };
        for method in ALL_METHODS {
            for (sx, sy) in [(0.25f64, 0.25f64), (0.6, 0.6), (0.4, 1.5)] {
                let width = (96.0 * sx).round() as u32;
                let height = (96.0 * sy).round() as u32;
                let white = resize(&blob(1.0, sixteen), width, height, method);
                let black = resize(&blob(0.0, sixteen), width, height, method);
                for y in 0..height {
                    for x in 0..width {
                        let (w, b) = (read(&white, x, y), read(&black, x, y));
                        assert!(
                            (w[3] - b[3]).abs() < 1e-4,
                            "{method:?} sixteen={sixteen} {sx}x{sy} alpha at {x},{y}: {w:?} vs {b:?}"
                        );
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// eikopixel API coverage
// ---------------------------------------------------------------------------

#[test]
fn all_methods_work_on_every_native_layout() {
    let layouts = [
        ColorType::Rgba8,
        ColorType::Rgb8,
        ColorType::Gray8,
        ColorType::GrayAlpha8,
        ColorType::Rgba16,
        ColorType::Rgb16,
        ColorType::Gray16,
        ColorType::GrayAlpha16,
        ColorType::Cmyk8,
    ];
    for color_type in layouts {
        let s = gradient(color_type, 7, 5);
        for method in ALL_METHODS {
            for (width, height) in [(13u32, 11u32), (3, 2), (7, 9)] {
                let (o, report) = resize_with_report(&s, width, height, method);
                assert_eq!(o.color_type, color_type, "{color_type:?} {method:?}");
                assert_eq!((o.width, o.height), (width, height));
                assert_eq!(o.color_space, s.color_space);
                assert!(o.palette.is_empty());
                assert!(
                    has_loss(&report, LOSS_PRECISION_REDUCED),
                    "{color_type:?} {method:?}: {report}"
                );
                assert!(
                    !has_loss(&report, LOSS_LAYOUT_CONVERTED),
                    "{color_type:?} {method:?}"
                );
                // The result is a valid surface of its layout.
                o.pixels_as(color_type).expect("valid output surface");
                assert!(!o.pixels.is_empty());
            }
        }
    }
}

#[test]
fn odd_scale_ratios_keep_a_constant_field_constant() {
    let colour = [0.2f32, 0.5, 0.8, 0.6];
    let s = rgba16_from(3, 7, |_, _| colour.map(f32_to_u16));
    for method in ALL_METHODS {
        for (width, height) in [(5u32, 3u32), (11, 5), (1, 1), (7, 1), (1, 9), (13, 17)] {
            let o = resize(&s, width, height, method);
            assert_eq!((o.width, o.height), (width, height), "{method:?}");
            for y in 0..height {
                for x in 0..width {
                    let p = rgba16_at(&o, x, y);
                    let off = p
                        .iter()
                        .zip(colour)
                        .map(|(a, b)| (a - b).abs())
                        .fold(0.0f32, f32::max);
                    assert!(
                        off < 1e-3,
                        "{method:?} {width}x{height} ({x},{y}): {p:?} vs {colour:?}"
                    );
                }
            }
        }
    }
    // Single-row and single-column sources also scale cleanly.
    let row = rgba8_from(1, 1, |_, _| [51, 153, 255, 255]);
    for method in ALL_METHODS {
        for (width, height) in [(5u32, 3u32), (1, 4), (9, 1)] {
            let o = resize(&row, width, height, method);
            assert_eq!((o.width, o.height), (width, height), "{method:?}");
            for y in 0..height {
                for x in 0..width {
                    let p = o.rgba8_at(x, y).expect("pixel");
                    assert!(
                        p.iter()
                            .zip([51u8, 153, 255, 255])
                            .all(|(a, b)| (i32::from(*a) - i32::from(b)).abs() <= 1),
                        "{method:?} {width}x{height} ({x},{y}): {p:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn sixteen_bit_output_is_big_endian() {
    let s = Surface::from_gray16(2, 1, vec![0, 0, 255, 255]).expect("gray16");
    let o = resize(&s, 4, 1, ResampleMethod::Nearest);
    assert_eq!(
        o.gray16_pixels().expect("gray16"),
        [0, 0, 0, 0, 255, 255, 255, 255]
    );
}

#[test]
fn fully_transparent_surfaces_stay_transparent() {
    for sixteen in [false, true] {
        let s = if sixteen {
            rgba16_from(4, 4, |x, y| [x as u16 * 1000, y as u16 * 2000, 65535, 0])
        } else {
            rgba8_from(4, 4, |x, y| [(x * 30) as u8, (y * 40) as u8, 255, 0])
        };
        for method in ALL_METHODS {
            let o = resize(&s, 9, 7, method);
            assert_eq!(o.color_type, s.color_type);
            assert!(
                o.pixels.iter().all(|&b| b == 0),
                "{sixteen} {method:?}: transparent pixels leaked colour"
            );
        }
    }
}

#[test]
fn indexed_surfaces_expand_to_rgba8_through_their_palette() {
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
            alpha: 128,
        },
        PaletteEntry {
            red: 0,
            green: 0,
            blue: 255,
            alpha: 0,
        },
    ];
    let s = Surface::from_indexed8(2, 2, vec![0, 1, 2, 0], palette)
        .expect("indexed8")
        .with_color_space(ColorSpace::Srgb)
        .with_icc_profile(IccProfile::named("test", vec![1, 2, 3]));
    let (o, report) = resize_with_report(&s, 4, 4, ResampleMethod::Nearest);
    assert_eq!(o.color_type, ColorType::Rgba8);
    assert_eq!((o.width, o.height), (4, 4));
    assert!(o.palette.is_empty());
    assert_eq!(o.color_space, s.color_space);
    assert_eq!(o.icc_profile, s.icc_profile);
    assert!(has_loss(&report, LOSS_LAYOUT_CONVERTED), "{report}");
    assert!(has_loss(&report, LOSS_PRECISION_REDUCED), "{report}");
    // 2x nearest: each source index becomes a 2x2 block.
    assert_eq!(o.rgba8_at(0, 0).expect("pixel"), [255, 0, 0, 255]);
    assert_eq!(o.rgba8_at(3, 3).expect("pixel"), [255, 0, 0, 255]);
    assert_eq!(o.rgba8_at(3, 0).expect("pixel"), [0, 255, 0, 128]);
    // A fully transparent palette entry carries no colour after premultiplication.
    assert_eq!(o.rgba8_at(0, 3).expect("pixel"), [0, 0, 0, 0]);
    // Identity keeps the indexed layout and palette with a faithful report.
    let (same, report) = resize_with_report(&s, 2, 2, ResampleMethod::Bicubic);
    assert_eq!(same, s);
    assert!(report.is_faithful());
}

#[test]
fn indexed_palette_index_out_of_range_is_an_error() {
    let s = Surface::from_indexed8(
        1,
        1,
        vec![3],
        vec![PaletteEntry {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 255,
        }],
    )
    .expect("indexed8");
    let error = resample(&s, 2, 2, &opts(ResampleMethod::Nearest)).expect_err("bad index rejected");
    assert!(error.to_string().contains("palette index 3"), "{error}");
    assert!(error.to_string().contains("1 entries"), "{error}");
}

#[test]
fn loss_report_flags_clipped_overshoot_only_when_present() {
    // A black/white edge rings when enlarged by Lanczos-3; the overshoot is
    // clipped to the 16-bit output range and reported.
    let edge = Surface::from_gray16(
        8,
        1,
        packed_u16(8, 1, 1, |x, _, _| if x < 4 { 0 } else { 65535 }),
    )
    .expect("gray16");
    let (_, report) = resize_with_report(&edge, 16, 1, ResampleMethod::Lanczos3);
    assert!(has_loss(&report, LOSS_RANGE_CLAMPED), "{report}");

    // A flat field has no overshoot beyond rounding noise, so no range loss.
    let flat = gray16(8, 1, |_, _| 0.5);
    for method in ALL_METHODS {
        let (_, report) = resize_with_report(&flat, 16, 1, method);
        assert!(
            !has_loss(&report, LOSS_RANGE_CLAMPED),
            "{method:?}: {report}"
        );
        assert!(has_loss(&report, LOSS_PRECISION_REDUCED), "{method:?}");
    }
}

#[test]
fn output_carries_color_space_and_icc_profile() {
    let profile = IccProfile::named("Gray test profile", vec![0xde, 0xad, 0xbe, 0xef]);
    let s = gray16(5, 3, |x, y| ((x + y) % 5) as f32 / 4.0)
        .with_color_space(ColorSpace::Unspecified)
        .with_icc_profile(profile.clone());
    for method in ALL_METHODS {
        let o = resize(&s, 9, 7, method);
        assert_eq!(o.color_type, ColorType::Gray16);
        assert_eq!(o.color_space, ColorSpace::Unspecified, "{method:?}");
        assert_eq!(o.icc_profile, Some(profile.clone()), "{method:?}");
        assert!(o.palette.is_empty());
    }
}

#[test]
fn invalid_requests_are_errors() {
    let s = gradient(ColorType::Rgba8, 4, 4);

    let error = resample(&s, 0, 4, &opts(ResampleMethod::Bicubic)).expect_err("zero width");
    assert!(error.to_string().contains("non-zero"), "{error}");
    let error = resample(&s, 4, 0, &opts(ResampleMethod::Bicubic)).expect_err("zero height");
    assert!(error.to_string().contains("non-zero"), "{error}");

    let empty = Surface::from_rgba8(0, 0, Vec::new()).expect("empty surface");
    let error = resample(&empty, 2, 2, &opts(ResampleMethod::Bicubic)).expect_err("zero source");
    assert!(error.to_string().contains("non-zero"), "{error}");

    // A malformed buffer (stride and length disagree with the dimensions).
    let malformed = Surface {
        width: 2,
        height: 2,
        stride: 4,
        pixels: vec![0; 8],
        palette: Vec::new(),
        color_type: ColorType::Rgba8,
        color_space: ColorSpace::Srgb,
        icc_profile: None,
    };
    let error = resample(&malformed, 2, 2, &opts(ResampleMethod::Bicubic))
        .expect_err("short buffer rejected");
    assert!(error.to_string().contains("stride"), "{error}");

    // Dimensions beyond the resampler's coordinate range.
    let error = resample(&s, u32::MAX, 2, &opts(ResampleMethod::Bicubic)).expect_err("huge width");
    assert!(error.to_string().contains("supported range"), "{error}");

    // A target whose byte size overflows usize (RGBA-16, i32::MAX square).
    let big = gradient(ColorType::Rgba16, 1, 1);
    let edge = i32::MAX as u32;
    let error = resample(&big, edge, edge, &opts(ResampleMethod::Nearest))
        .expect_err("overflowing target rejected");
    assert!(error.to_string().contains("overflows"), "{error}");
}
