//! BC1 to BC5 (DXT1, DXT3, DXT5, ATI1, ATI2) block decoders.
//!
//! Ported from `craft-dds` (`crates/dds/src/bc.rs` in craft-libs),
//! Copyright (c) 2026 ArtCraft Team and the craft-libs contributors,
//! licensed MIT OR Apache-2.0. See the repository `NOTICE`.
//!
//! The block formats follow Microsoft's public DDS documentation ("DDS",
//! "Block Compression (Direct3D 10)" and "Texture Block Compression in
//! Direct3D 11").

/// The 16 texels of a 4×4 block, row by row, as RGBA.
pub(crate) type Block = [[u8; 4]; 16];

pub(crate) fn rgb565(c: u16) -> [u8; 3] {
    let scale =
        |v: u16, max: u16| ((u32::from(v) * 255 + u32::from(max) / 2) / u32::from(max)) as u8;
    [
        scale(c >> 11, 31),
        scale((c >> 5) & 63, 63),
        scale(c & 31, 31),
    ]
}

/// The colours a colour block's indices select. Four-colour mode (BC1 with
/// `c0 > c1`, and every BC2 and BC3 block) adds two colours at thirds;
/// three-colour mode adds the midpoint and transparent black.
pub(crate) fn colour_palette(c0: u16, c1: u16, four: bool) -> [[u8; 4]; 4] {
    let (a, b) = (rgb565(c0), rgb565(c1));
    let mix = |wa: u32, wb: u32| {
        let d = wa + wb;
        let at = |i: usize| ((wa * u32::from(a[i]) + wb * u32::from(b[i]) + d / 2) / d) as u8;
        [at(0), at(1), at(2), 255]
    };
    if four {
        [
            [a[0], a[1], a[2], 255],
            [b[0], b[1], b[2], 255],
            mix(2, 1),
            mix(1, 2),
        ]
    } else {
        [
            [a[0], a[1], a[2], 255],
            [b[0], b[1], b[2], 255],
            mix(1, 1),
            [0; 4],
        ]
    }
}

/// A value block's eight values: six interpolated at sevenths when `a0 > a1`,
/// else four interpolated at fifths followed by 0 and 255.
pub(crate) fn alpha_palette(a0: u8, a1: u8) -> [u8; 8] {
    let (a0, a1) = (u32::from(a0), u32::from(a1));
    let mut palette = [a0, a1, 0, 0, 0, 0, 0, 255];
    if a0 > a1 {
        for (k, value) in palette.iter_mut().enumerate().skip(2) {
            let k = k as u32;
            *value = ((8 - k) * a0 + (k - 1) * a1 + 3) / 7;
        }
    } else {
        for (k, value) in palette.iter_mut().enumerate().take(6).skip(2) {
            let k = k as u32;
            *value = ((6 - k) * a0 + (k - 1) * a1 + 2) / 5;
        }
    }
    palette.map(|value| value as u8)
}

/// A colour block's 16 texels as RGBA. BC2 and BC3 colour blocks always have
/// four colours (`one_bit_alpha` false); only BC1's `c0 <= c1` order selects
/// three colours and transparent black. Missing bytes read as 0.
pub(crate) fn decode_colour(block: &[u8], one_bit_alpha: bool) -> Block {
    let byte = |i: usize| block.get(i).copied().unwrap_or(0);
    let (c0, c1) = (
        u16::from_le_bytes([byte(0), byte(1)]),
        u16::from_le_bytes([byte(2), byte(3)]),
    );
    let palette = colour_palette(c0, c1, c0 > c1 || !one_bit_alpha);
    let indices = u32::from_le_bytes([byte(4), byte(5), byte(6), byte(7)]);
    std::array::from_fn(|t| palette[(indices >> (2 * t)) as usize & 3])
}

/// BC2's alpha: four explicit bits per texel.
pub(crate) fn decode_bc2_alpha(block: &[u8]) -> [u8; 16] {
    let byte = |i: usize| block.get(i).copied().unwrap_or(0);
    let bits = u64::from_le_bytes([
        byte(0),
        byte(1),
        byte(2),
        byte(3),
        byte(4),
        byte(5),
        byte(6),
        byte(7),
    ]);
    std::array::from_fn(|t| ((bits >> (4 * t)) & 0xf) as u8 * 17)
}

/// A value block (BC3's alpha, BC4, either half of BC5): two endpoints and a
/// 3-bit index per texel into eight values, or into six plus 0 and 255 when
/// `a0 <= a1`. Missing bytes read as 0.
pub(crate) fn decode_values(block: &[u8]) -> [u8; 16] {
    let byte = |i: usize| block.get(i).copied().unwrap_or(0);
    let palette = alpha_palette(byte(0), byte(1));
    let bits = u64::from_le_bytes([byte(2), byte(3), byte(4), byte(5), byte(6), byte(7), 0, 0]);
    std::array::from_fn(|t| palette[((bits >> (3 * t)) & 7) as usize])
}
