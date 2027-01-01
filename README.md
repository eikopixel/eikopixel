# eikopixel

The **Eikogram Pixel Model** — the format-free raster super-model. A
`Surface` is a decoded pixel surface; format models implement the
`ToSurface` / `FromSurface` projection traits in their own crates
([`eikopixel-png`](https://github.com/eikopixel/eikopixel-png),
[`eikopixel-dib`](https://github.com/eikopixel/eikopixel-dib)), and every
projection carries a `LossReport`.

## What the model holds

Format-free pixel semantics only — no PNG chunk names, no DIB header names:

* **surface** — width, height, stride, row-major pixel bytes, palette;
* **colour** — `ColorType` (`Rgba8`, `Rgb8`, `Indexed8`, `Gray8`,
  `GrayAlpha8`), `ColorSpace`, `PaletteEntry`;
* **projection** — `ToSurface` / `FromSurface`, each returning a
  `LossReport` of everything the projection could not represent.

The super-model imports nothing format-specific: it has no dependencies.

## Codecs

The workspace carries pure-Rust raster codec crates that project between
their format models and `Surface`:

| Crate | Formats | Notes |
|---|---|---|
| `eikopixel-pnm` | PNM/PAM/PFM | P1–P7 and PF/Pf, including PAM `CMYK`/`CMYK_ALPHA`, ASCII and binary, 8/16-bit and float |
| `eikopixel-tga` | TGA | Uncompressed and RLE grayscale, true-color (15/16/24/32-bit BGR/BGRA) and color-mapped; RLE encode with TGA 2.0 footer |
| `eikopixel-qoi` | QOI | Lossless 3/4-channel Quite OK Image |
| `eikopixel-dds` | DDS | Uncompressed masks and 16-bit UNORM, BC1–BC5 block decode, uncompressed encode |

Existing crates cover JPEG, WebP, TIFF, GIF, BMP, AVIF, JPEG XL and HEIC.
Every codec crate exports its format-name constants (`FORMAT_NAME`,
`FORMAT_EXTENSIONS`, `FORMAT_MIME_TYPE`), a `CAPS` capability declaration
and a `fidelity_warnings` helper.

## Capabilities, fidelity and metadata

`eikopixel` carries the format-neutral capability vocabulary:

* `FormatCaps` declares read/write support, native `ColorType`s, alpha, ICC,
  EXIF, XMP, DPI and text support, animation, lossiness, palette
  quantisation, binary alpha and dimension limits;
* `fidelity_warnings` / `fidelity_loss_report` predict the losses of encoding
  a `Surface` (with optional `SurfaceMetadata`) into a format described by
  `FormatCaps`, as a `LossReport` with the same stable loss codes as the
  codecs;
* `SurfaceMetadata` is an optional sidecar (`exif`, `xmp`, `dpi`, `text`)
  and `AnnotatedSurface` pairs it with a `Surface`. It is deliberately not a
  field of `Surface`, so existing `Surface` struct-literal construction is
  unchanged.

`eikopixel-caps` maps format names to these declarations:

```rust
use eikopixel::Surface;
use eikopixel_caps::{caps, fidelity_warnings, Format};

let surface = Surface::from_rgba8(1, 1, vec![1, 2, 3, 128]).unwrap();
assert!(caps(Format::Qoi).write);
let report = fidelity_warnings(&surface, Format::Qoi);
```

`Format` carries stable names, extensions and MIME types, lookup by extension
or name, and magic-number detection (`eikopixel_caps::detect`).

## The `eikopixel` command

The workspace also carries `eikopixel-cli`, which builds the `eikopixel`
command over the published format-model crates:

```sh
cargo run -p eikopixel-cli -- validate FILE... [--profile NAME] [--json]
cargo run -p eikopixel-cli -- profiles [--json]
cargo run -p eikopixel-cli -- --version
```

`validate` detects PNG and DIB from the file's bytes. PNG runs the
`eikopixel-png` strict chunk decode (`png.structure`: signature, chunk framing,
CRCs, IHDR fields and position, IEND position, IDAT contiguity, PLTE rules) and
pixel surface decode (`png.pixels`: zlib stream, scanline filters and row
lengths); a named `--profile` adds the PNG chunk policy (`png.profile`). DIB
runs the `eikopixel-dib` structural parse (`dib.structure`: header zoo, header
and palette bounds) and pixel decode (`dib.pixels`: BI_RGB, BI_BITFIELDS,
BI_RLE8, BI_RLE4; an embedded BI_PNG payload is decoded with the PNG model).
Exit status is 0 when every file is conformant, 1 when at least one file is
nonconformant, and 2 on an operational error (bad usage, unknown profile,
unreadable file, or a file that is neither PNG nor DIB).

## Usage

```toml
[dependencies]
eikopixel = "0.2"
```

## Links

* crates.io: <https://crates.io/crates/eikopixel>
* DIB format model: <https://github.com/eikopixel/eikopixel-dib>
* PNG format model: <https://github.com/eikopixel/eikopixel-png>
* License: BSD-2-Clause
