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
eikopixel = "0.1"
```

## Links

* crates.io: <https://crates.io/crates/eikopixel>
* DIB format model: <https://github.com/eikopixel/eikopixel-dib>
* PNG format model: <https://github.com/eikopixel/eikopixel-png>
* License: BSD-2-Clause
