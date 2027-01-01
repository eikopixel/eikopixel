//! DDS decoding into the eikopixel super-model: uncompressed (channel masks
//! and 16-bit UNORM) and BC1–BC5 block-compressed 2D textures, with or
//! without the DX10 extension header.
//!
//! Ported from `craft-dds` (`crates/dds/src/lib.rs` and `src/bc.rs` in
//! craft-libs), Copyright (c) 2026 ArtCraft Team and the craft-libs
//! contributors, MIT OR Apache-2.0. See the repository `NOTICE`.

use crate::bc;
use crate::loss;
use crate::{error::Error, Dds, DdsCompression};
use ::eikopixel::{ColorType, LossReport};

/// `DDS ` plus the 124-byte DDS_HEADER.
const HEADER: usize = 128;
/// DDS_HEADER_DXT10, present when the FourCC is `DX10`.
const DX10_HEADER: usize = 20;

const DDSD_DEPTH: u32 = 0x80_0000;
const DDSD_PITCH: u32 = 0x8;
const DDPF_ALPHAPIXELS: u32 = 0x1;
const DDPF_FOURCC: u32 = 0x4;
const DDPF_RGB: u32 = 0x40;
const DDPF_LUMINANCE: u32 = 0x2_0000;
const DDSCAPS2_CUBEMAP: u32 = 0x200;
const DDSCAPS2_VOLUME: u32 = 0x20_0000;
const DIMENSION_TEXTURE2D: u32 = 3;
const MISC_TEXTURECUBE: u32 = 0x4;
/// The legacy FourCC (a number, not text) of 16-bit RGBA.
const D3DFMT_A16B16G16R16: u32 = 36;

fn err(msg: impl std::fmt::Display) -> Error {
    Error::Format(msg.to_string())
}

fn unsupported(msg: impl Into<String>) -> Error {
    Error::Unsupported(msg.into())
}

fn le32(bytes: &[u8], at: usize) -> Result<u32, Error> {
    let end = at.checked_add(4).ok_or_else(|| err("truncated header"))?;
    let slice = bytes.get(at..end).ok_or_else(|| err("truncated header"))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// A FourCC as text when it is printable, else as the number legacy writers
/// store there.
fn fourcc_name(fourcc: u32) -> String {
    let bytes = fourcc.to_le_bytes();
    if bytes.iter().all(|c| c.is_ascii_graphic() || *c == b' ') {
        bytes.iter().map(|&c| char::from(c)).collect()
    } else {
        fourcc.to_string()
    }
}

/// Levels in a full mip chain: the larger side halves down to 1.
fn mip_levels(width: u32, height: u32) -> u32 {
    32 - width.max(height).max(1).leading_zeros()
}

/// One channel of an uncompressed pixel: where it sits and its largest value.
#[derive(Clone, Copy)]
struct Field {
    shift: u32,
    max: u32,
}

impl Field {
    /// `None` for an empty mask; an error for one with gaps or wider than the pixel.
    fn new(mask: u32, bits: u32) -> Result<Option<Field>, Error> {
        if mask == 0 {
            return Ok(None);
        }
        let shift = mask.trailing_zeros();
        let max = mask >> shift;
        if max & max.wrapping_add(1) != 0 || (bits < 32 && mask >> bits != 0) {
            return Err(err(format!(
                "channel mask {mask:#x} is not a contiguous field of a {bits}-bit pixel"
            )));
        }
        Ok(Some(Field { shift, max }))
    }

    fn get(self, pixel: u32) -> u8 {
        let value = u64::from((pixel >> self.shift) & self.max);
        let max = u64::from(self.max);
        ((value * 255 + max / 2) / max) as u8
    }

    fn width(self) -> u32 {
        32 - self.max.leading_zeros()
    }
}

#[derive(Clone, Copy)]
enum Encoding {
    /// Uncompressed: bytes per pixel, then red (or luminance), green, blue and alpha.
    Masks {
        bytes: usize,
        gray: bool,
        fields: [Option<Field>; 4],
    },
    Bc1,
    Bc2,
    Bc3,
    /// 16 bits per channel, little-endian: gray, red and green (read as RGB
    /// with blue 0), or RGBA.
    Unorm16 {
        channels: usize,
    },
    /// One value block: gray.
    Bc4,
    /// Two value blocks: red, then green.
    Bc5,
}

impl Encoding {
    fn masks(bits: u32, masks: [u32; 4], gray: bool) -> Result<Encoding, Error> {
        if !matches!(bits, 8 | 16 | 24 | 32) {
            return Err(err(format!("{bits} bits per pixel is not 8, 16, 24 or 32")));
        }
        let mut fields = [None; 4];
        for (field, mask) in fields.iter_mut().zip(masks) {
            *field = Field::new(mask, bits)?;
        }
        let colour = if gray {
            fields[0].is_some()
        } else {
            fields[..3].iter().any(|field| field.is_some())
        };
        if !colour {
            return Err(err("the pixel format has no colour channel masks"));
        }
        Ok(Encoding::Masks {
            bytes: bits as usize / 8,
            gray,
            fields,
        })
    }

    fn layout(self) -> ColorType {
        match self {
            Encoding::Masks {
                gray: true, fields, ..
            } if fields[3].is_some() => ColorType::GrayAlpha8,
            Encoding::Masks { gray: true, .. } => ColorType::Gray8,
            Encoding::Masks { fields, .. } if fields[3].is_none() => ColorType::Rgb8,
            Encoding::Unorm16 { channels: 1 } => ColorType::Gray8,
            Encoding::Unorm16 { channels: 2 } => ColorType::Rgb8,
            Encoding::Bc4 => ColorType::Gray8,
            Encoding::Bc5 => ColorType::Rgb8,
            _ => ColorType::Rgba8,
        }
    }

    /// Bytes per 4×4 block; 0 for uncompressed pixels.
    fn block_size(self) -> usize {
        match self {
            Encoding::Masks { .. } | Encoding::Unorm16 { .. } => 0,
            Encoding::Bc1 | Encoding::Bc4 => 8,
            Encoding::Bc2 | Encoding::Bc3 | Encoding::Bc5 => 16,
        }
    }

    fn compression(self) -> DdsCompression {
        match self {
            Encoding::Masks { .. } | Encoding::Unorm16 { .. } => DdsCompression::None,
            Encoding::Bc1 => DdsCompression::Bc1,
            Encoding::Bc2 => DdsCompression::Bc2,
            Encoding::Bc3 => DdsCompression::Bc3,
            Encoding::Bc4 => DdsCompression::Bc4,
            Encoding::Bc5 => DdsCompression::Bc5,
        }
    }

    /// Bits in the widest channel the file stores: 16 for the 16-bit formats,
    /// the widest mask field for other uncompressed pixels, 8 for blocks.
    fn bits_per_channel(self) -> u32 {
        match self {
            Encoding::Unorm16 { .. } => 16,
            Encoding::Masks { fields, .. } => fields
                .iter()
                .flatten()
                .map(|field| field.width())
                .max()
                .unwrap_or(0),
            Encoding::Bc1 | Encoding::Bc2 | Encoding::Bc3 | Encoding::Bc4 | Encoding::Bc5 => 8,
        }
    }

    /// Stored row stride and byte size of the top mip level (block rows for
    /// BC).
    fn level_layout(
        &self,
        width: u32,
        height: u32,
        pitch: Option<u32>,
    ) -> Result<(usize, usize), Error> {
        let overflow = || Error::LimitsExceeded("DDS pixel data size overflows".to_string());
        let width_usize = usize::try_from(width).map_err(|_| overflow())?;
        let height_usize = usize::try_from(height).map_err(|_| overflow())?;
        let pixel_bytes = match self {
            Encoding::Masks { bytes, .. } => Some(*bytes),
            Encoding::Unorm16 { channels } => Some(2 * channels),
            _ => None,
        };
        let (row_bytes, rows) = match pixel_bytes {
            Some(bytes) => {
                let packed = width_usize.checked_mul(bytes).ok_or_else(overflow)?;
                let row_bytes = match pitch {
                    Some(pitch) => {
                        let pitch = usize::try_from(pitch).map_err(|_| overflow())?;
                        if pitch < packed {
                            return Err(err(format!(
                                "row pitch {pitch} is smaller than the {packed}-byte pixel row"
                            )));
                        }
                        pitch
                    }
                    None => packed,
                };
                (row_bytes, height_usize)
            }
            None => (
                width_usize
                    .div_ceil(4)
                    .checked_mul(self.block_size())
                    .ok_or_else(overflow)?,
                height_usize.div_ceil(4),
            ),
        };
        let size = row_bytes.checked_mul(rows).ok_or_else(overflow)?;
        Ok((row_bytes, size))
    }
}

/// The legacy pixel format: a FourCC, or channel masks.
fn legacy_encoding(bytes: &[u8]) -> Result<Encoding, Error> {
    let (flags, fourcc, bits) = (le32(bytes, 80)?, le32(bytes, 84)?, le32(bytes, 88)?);
    let alpha = if flags & DDPF_ALPHAPIXELS != 0 {
        le32(bytes, 104)?
    } else {
        0
    };
    if flags & DDPF_FOURCC != 0 {
        // D3DFMT_A16B16G16R16, the legacy name of R16G16B16A16_UNORM.
        if fourcc == D3DFMT_A16B16G16R16 {
            return Ok(Encoding::Unorm16 { channels: 4 });
        }
        return match &fourcc.to_le_bytes() {
            b"DXT1" => Ok(Encoding::Bc1),
            b"DXT3" => Ok(Encoding::Bc2),
            b"DXT5" => Ok(Encoding::Bc3),
            // Microsoft's mapping (DirectXTex reads ATI2 as BC5_UNORM, as
            // Pillow does): red in the first block, green in the second.
            b"ATI1" | b"BC4U" => Ok(Encoding::Bc4),
            b"ATI2" | b"BC5U" => Ok(Encoding::Bc5),
            b"BC4S" | b"BC5S" => Err(unsupported(format!(
                "signed (SNORM) `{}` textures are not supported",
                fourcc_name(fourcc)
            ))),
            b"DXT2" | b"DXT4" => Err(unsupported(
                "premultiplied-alpha DXT2/DXT4 textures are not supported",
            )),
            _ => Err(unsupported(format!(
                "compression `{}` is not supported (DXT1, DXT3, DXT5, ATI1/BC4U and ATI2/BC5U are)",
                fourcc_name(fourcc)
            ))),
        };
    }
    if flags & DDPF_RGB != 0 {
        return Encoding::masks(
            bits,
            [le32(bytes, 92)?, le32(bytes, 96)?, le32(bytes, 100)?, alpha],
            false,
        );
    }
    if flags & DDPF_LUMINANCE != 0 {
        return Encoding::masks(bits, [le32(bytes, 92)?, 0, 0, alpha], true);
    }
    Err(unsupported(format!(
        "pixel format flags {flags:#x} are not RGB, luminance or a supported compression"
    )))
}

/// The DX10 header's DXGI format, refusing anything but a single 2D texture.
fn dx10_encoding(bytes: &[u8]) -> Result<Encoding, Error> {
    let dxgi = le32(bytes, HEADER)?;
    let dimension = le32(bytes, HEADER + 4)?;
    let misc = le32(bytes, HEADER + 8)?;
    let array = le32(bytes, HEADER + 12)?;
    if misc & MISC_TEXTURECUBE != 0 {
        return Err(unsupported("cubemaps are not supported"));
    }
    if dimension != DIMENSION_TEXTURE2D {
        return Err(unsupported(format!(
            "only 2D textures are supported (resource dimension {dimension})"
        )));
    }
    if array > 1 {
        return Err(unsupported(format!(
            "texture arrays are not supported ({array} textures)"
        )));
    }
    // miscFlags2 bits 0-2 are the alpha mode; 2 is premultiplied. Only the
    // formats with a real alpha channel are affected, and the legacy path
    // refuses their DXT2/DXT4 equivalents too.
    if le32(bytes, HEADER + 16)? & 0x7 == 2
        && matches!(dxgi, 9 | 11 | 27..=29 | 73..=78 | 87 | 90 | 91)
    {
        return Err(unsupported(format!(
            "premultiplied-alpha DX10 textures are not supported (DXGI format {dxgi})"
        )));
    }
    const RGBA: [u32; 4] = [0xff, 0xff00, 0xff_0000, 0xff00_0000];
    const BGRA: [u32; 4] = [0xff_0000, 0xff00, 0xff, 0xff00_0000];
    const BGRX: [u32; 4] = [0xff_0000, 0xff00, 0xff, 0];
    match dxgi {
        27..=29 => Encoding::masks(32, RGBA, false),
        9 | 11 => Ok(Encoding::Unorm16 { channels: 4 }),
        33 | 35 => Ok(Encoding::Unorm16 { channels: 2 }),
        53 | 56 => Ok(Encoding::Unorm16 { channels: 1 }),
        87 | 90 | 91 => Encoding::masks(32, BGRA, false),
        88 | 92 | 93 => Encoding::masks(32, BGRX, false),
        70..=72 => Ok(Encoding::Bc1),
        73..=75 => Ok(Encoding::Bc2),
        76..=78 => Ok(Encoding::Bc3),
        79 | 80 => Ok(Encoding::Bc4),
        82 | 83 => Ok(Encoding::Bc5),
        81 | 84 => Err(unsupported(format!(
            "signed (SNORM) BC4 and BC5 textures are not supported (DXGI format {dxgi})"
        ))),
        _ => Err(unsupported(format!(
            "DXGI format {dxgi} is not supported (BC1 to BC5, 8-bit RGBA or BGRA and 16-bit R, RG or RGBA are)"
        ))),
    }
}

struct Masks {
    bytes: usize,
    gray: bool,
    fields: [Option<Field>; 4],
}

fn decode_masks(
    masks: Masks,
    data: &[u8],
    row_pitch: usize,
    width: usize,
    height: usize,
    color_type: ColorType,
    pixels: &mut Vec<u8>,
) {
    let channels = color_type.channels();
    for y in 0..height {
        let row_start = y * row_pitch;
        let row = &data[row_start..row_start + width * masks.bytes];
        for x in 0..width {
            let src = &row[x * masks.bytes..(x + 1) * masks.bytes];
            let pixel = src
                .iter()
                .rev()
                .fold(0u32, |value, &byte| value << 8 | u32::from(byte));
            let channel = |index: usize| masks.fields[index].map_or(0, |field| field.get(pixel));
            let values = if masks.gray {
                [channel(0), channel(3), 0, 0]
            } else {
                [channel(0), channel(1), channel(2), channel(3)]
            };
            pixels.extend_from_slice(&values[..channels]);
        }
    }
}

/// A 16-bit sample rounded to the nearest 8-bit level.
fn to8(value: u16) -> u8 {
    ((u32::from(value) + 128) / 257) as u8
}

/// One row of 16-bit little-endian samples, `stored` a pixel. Two stored
/// channels are red and green: they fill RGB pixels with blue 0.
fn decode_unorm16(
    stored: usize,
    data: &[u8],
    row_pitch: usize,
    width: usize,
    height: usize,
    pixels: &mut Vec<u8>,
) {
    let row_bytes = width * stored * 2;
    for y in 0..height {
        let start = y * row_pitch;
        let row = &data[start..start + row_bytes];
        match stored {
            1 => {
                for pair in row.chunks_exact(2) {
                    pixels.push(to8(u16::from_le_bytes([pair[0], pair[1]])));
                }
            }
            2 => {
                for pixel in row.chunks_exact(4) {
                    let red = to8(u16::from_le_bytes([pixel[0], pixel[1]]));
                    let green = to8(u16::from_le_bytes([pixel[2], pixel[3]]));
                    pixels.extend_from_slice(&[red, green, 0]);
                }
            }
            _ => {
                for pixel in row.chunks_exact(8) {
                    for channel in 0..4 {
                        let at = channel * 2;
                        pixels.push(to8(u16::from_le_bytes([pixel[at], pixel[at + 1]])));
                    }
                }
            }
        }
    }
}

fn with_alpha(mut texels: [[u8; 4]; 16], alpha: [u8; 16]) -> [[u8; 4]; 16] {
    for (texel, value) in texels.iter_mut().zip(alpha) {
        texel[3] = value;
    }
    texels
}

fn bc4_texels(block: &[u8]) -> [[u8; 4]; 16] {
    let values = bc::decode_values(block);
    std::array::from_fn(|t| [values[t], 0, 0, 0])
}

fn bc5_texels(block: &[u8]) -> [[u8; 4]; 16] {
    let red = bc::decode_values(block);
    let green = bc::decode_values(block.get(8..).unwrap_or(&[]));
    std::array::from_fn(|t| [red[t], green[t], 0, 0])
}

fn decode_blocks(
    encoding: Encoding,
    data: &[u8],
    width: usize,
    height: usize,
    color_type: ColorType,
    pixels: &mut [u8],
) {
    let block_size = encoding.block_size();
    let blocks_x = width.div_ceil(4);
    let blocks_y = height.div_ceil(4);
    let channels = color_type.channels();
    for by in 0..blocks_y {
        for bx in 0..blocks_x {
            let at = (by * blocks_x + bx) * block_size;
            let block = &data[at..at + block_size];
            let texels: [[u8; 4]; 16] = match encoding {
                Encoding::Bc1 => bc::decode_colour(block, true),
                Encoding::Bc2 => with_alpha(
                    bc::decode_colour(block.get(8..).unwrap_or(&[]), false),
                    bc::decode_bc2_alpha(block),
                ),
                Encoding::Bc3 => with_alpha(
                    bc::decode_colour(block.get(8..).unwrap_or(&[]), false),
                    bc::decode_values(block),
                ),
                Encoding::Bc4 => bc4_texels(block),
                Encoding::Bc5 => bc5_texels(block),
                _ => unreachable!(),
            };
            for ty in 0..4 {
                let y = by * 4 + ty;
                if y >= height {
                    break;
                }
                for tx in 0..4 {
                    let x = bx * 4 + tx;
                    if x >= width {
                        break;
                    }
                    let dst = (y * width + x) * channels;
                    pixels[dst..dst + channels].copy_from_slice(&texels[ty * 4 + tx][..channels]);
                }
            }
        }
    }
}

/// Decode a DDS stream into the decoded-image model.
pub(crate) fn decode_model(bytes: &[u8]) -> Result<Dds, Error> {
    if bytes.len() < 4 || &bytes[..4] != b"DDS " {
        return Err(err("DDS signature (`DDS `) is missing"));
    }
    if bytes.len() < HEADER {
        return Err(err("DDS header is truncated"));
    }
    if le32(bytes, 4)? != 124 {
        return Err(err("DDS header size is not 124"));
    }
    let flags = le32(bytes, 8)?;
    let height = le32(bytes, 12)?;
    let width = le32(bytes, 16)?;
    let depth = le32(bytes, 24)?;
    let caps2 = le32(bytes, 112)?;
    if caps2 & DDSCAPS2_CUBEMAP != 0 {
        return Err(unsupported("cubemaps are not supported"));
    }
    if caps2 & DDSCAPS2_VOLUME != 0 || (flags & DDSD_DEPTH != 0 && depth > 1) {
        return Err(unsupported("volume textures are not supported"));
    }
    let dx10 = le32(bytes, 80)? & DDPF_FOURCC != 0 && &le32(bytes, 84)?.to_le_bytes() == b"DX10";
    let (encoding, start) = if dx10 {
        if bytes.len() < HEADER + DX10_HEADER {
            return Err(err("DDS DX10 header is truncated"));
        }
        (dx10_encoding(bytes)?, HEADER + DX10_HEADER)
    } else {
        (legacy_encoding(bytes)?, HEADER)
    };
    if width == 0 || height == 0 {
        return Err(err("DDS texture dimensions must be nonzero"));
    }
    crate::validate_dimensions(width, height)?;
    let levels = le32(bytes, 28)?.max(1).min(mip_levels(width, height));
    let pitch = if flags & DDSD_PITCH != 0 {
        Some(le32(bytes, 20)?)
    } else {
        None
    };
    let (row_pitch, size) = encoding.level_layout(width, height, pitch)?;
    let data = bytes
        .get(start..)
        .and_then(|data| data.get(..size))
        .ok_or_else(|| err(format!("truncated DDS pixel data: {size} bytes needed")))?;

    let color_type = encoding.layout();
    let output_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(color_type.channels()))
        .ok_or_else(|| Error::LimitsExceeded("DDS output size overflows".to_string()))?;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(output_len).map_err(|_| {
        Error::LimitsExceeded(format!("cannot allocate {output_len} bytes for DDS pixels"))
    })?;

    match encoding {
        Encoding::Masks {
            bytes: pixel_bytes,
            gray,
            fields,
        } => decode_masks(
            Masks {
                bytes: pixel_bytes,
                gray,
                fields,
            },
            data,
            row_pitch,
            width as usize,
            height as usize,
            color_type,
            &mut pixels,
        ),
        Encoding::Unorm16 { channels } => decode_unorm16(
            channels,
            data,
            row_pitch,
            width as usize,
            height as usize,
            &mut pixels,
        ),
        Encoding::Bc1 | Encoding::Bc2 | Encoding::Bc3 | Encoding::Bc4 | Encoding::Bc5 => {
            pixels.resize(output_len, 0);
            decode_blocks(
                encoding,
                data,
                width as usize,
                height as usize,
                color_type,
                &mut pixels,
            );
        }
    }

    let mut report = LossReport::new();
    if levels > 1 {
        report.push(format!(
            "{}: {} mip levels declared; only the top level was decoded",
            loss::MIP_LEVELS_DROPPED,
            levels
        ));
    }
    let stored_bits = encoding.bits_per_channel();
    if stored_bits > 8 {
        report.push(format!(
            "{}: {stored_bits}-bit channels were reduced to 8-bit",
            loss::BIT_DEPTH_REDUCED
        ));
    }
    Ok(Dds {
        width,
        height,
        color_type,
        pixels,
        compression: encoding.compression(),
        icc_profile: None,
        loss: report,
    })
}
