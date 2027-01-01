# eikopixel-cms

Pure-Rust ICC v2/v4 colour management over the [`eikopixel`] raster surface.
Ported from PhotoCraft's `craft-libs/crates/cms` (`craft-cms`, MIT OR
Apache-2.0); see [NOTICE](NOTICE) for attribution and the Fogra data terms.

No C, no `unsafe`, and no dependency on format crates. Dependencies: `md-5`
(ICC profile ID), optional `serde` (for `lab_f32::Lab`), and optional
`parallel` (rayon for large pixel buffers on non-wasm targets; sequential by
default; rayon 1.11+ requires Rust 1.80, so the default build keeps the
workspace's Rust 1.73 floor).

## API

```rust
use eikopixel::Surface;
use eikopixel_cms::{BlackPointCompensation, Builtin, Intent, Profile, SurfaceCmsExt, Transform};

let src = Profile::parse(&icc_bytes)?;                    // v2/v4: matrix/TRC, gray TRC, mft1/mft2/mAB/mBA
let dst = Builtin::CoatedCmyk.profile();
let t = Transform::new(&src, dst, Intent::RelativeColorimetric, true)?;
t.convert_u8(&rgba8, 4, &mut cmyka8, 5, true)?;           // also convert_u16 / convert_f32 / apply
t.eval(&[1.0, 0.0, 0.0], &mut out)?;                      // exact single colour

// Surface helpers (extension trait; `eikopixel` stays dependency-free)
let (rgb, loss) = surface.convert_to_rgb8(Intent::RelativeColorimetric, BlackPointCompensation::On)?;
let (p3, loss) = surface.convert_color_space(Builtin::DisplayP3.profile(), Intent::RelativeColorimetric, BlackPointCompensation::On)?;
let profiled = surface.with_builtin(Builtin::Srgb);       // or .with_profile(&profile)
```

Calls never panic on caller input: bad strides, non-whole buffers, short
slices and out-of-range table dimensions return `CmsError::InvalidArgument`.
Surfaces that are malformed (padded strides are supported; a short buffer or
stride below the row width is refused) return a `LossReport` error.

* `Transform::proof(src, proof, display, intent, bpc, simulate_paper)`: soft-proof chain.
* `GamutCheck::new(src, proof, ΔE)`: out-of-gamut test (gamut warning).
* `Lut3d::from_transform(&t, 33)?.to_rgba16f_bytes()`: display transform as a 3D texture.
* `Transform::gpu_matrix_shaper()`: accurate RGB display representation for shaders.
* `transform::cached(src, dst, opts)`: process-wide transform cache.
* `builtin::cicp_rgb(primaries, transfer, linear)`: profile for an ITU-T H.273 colour description.
* `lutfile::parse(name, bytes)` / `lutfile::write_cube(&lut)`: `.cube`, `.3dl` and `.look` LUT files.
* `Profile::to_bytes()` / `profile_id(bytes)` / `Profile::same_colors(&other)` /
  `Profile::named_colors()` / `NamedColors::to_device(name, dst)`.
* `SurfaceCmsExt`: `with_profile`, `with_builtin`, `cms_profile`, `convert_color_space`,
  `convert_to_rgb8`; loss codes in `eikopixel_cms::loss`.

See the upstream `craft-cms` README for the full evaluation and rendering
intent notes; the same tests (except the external moxcms oracle) are ported.

## Not implemented / approximate

* v4.4 `mpet` (multiProcessElements, D2Bx/B2Dx) tags, named colour, device link and abstract
  profiles as transform endpoints (a named-colour table is read through `named_colors()`, but
  the profile is not a transform endpoint), `chad`-based adaptation of v2 absolute colorimetry.
* Relative colorimetric BPC takes a subtractive destination's black from the BToA/AToB round trip
  and an additive one's from device zero (Adobe's curve fit for LUT profiles whose midtones are
  not straight is not implemented); v2/v4 perceptual reference black mixing is not
  modelled beyond the PRMG black for v4 LUT profiles.
* Profile ID (MD5) is not computed when writing (left zero, which the spec allows).
* eikopixel-cms Surface helpers drop alpha channels and return gray/RGB/CMYK layouts only
  (the loss is reported as `alpha_dropped`).
