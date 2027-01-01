//! Optional surface metadata carried beside a [`Surface`].
//!
//! [`Surface`]'s fields are public and downstream crates construct it with
//! struct literals, so metadata cannot be added as a new `Surface` field
//! without breaking them. [`SurfaceMetadata`] is a separate optional sidecar
//! and [`AnnotatedSurface`] pairs it with a surface when a codec or
//! conversion needs both.
//!
//! The metadata vocabulary follows the format-independent metadata of the
//! raster codec crates: raw EXIF, an XMP packet, physical resolution and
//! free-form key/value text.

use crate::caps::{fidelity_loss_report, FormatCaps};
use crate::{LossReport, Surface};

/// Basic, format-independent metadata for a [`Surface`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SurfaceMetadata {
    /// Raw EXIF payload in TIFF structure (starting with `II*\0`/`MM\0*`),
    /// without the JPEG `Exif\0\0` prefix.
    pub exif: Option<Vec<u8>>,
    /// XMP packet as UTF-8 text.
    pub xmp: Option<String>,
    /// Horizontal and vertical resolution in dots per inch.
    pub dpi: Option<(f32, f32)>,
    /// Free-form key/value text (PNG `tEXt`/`iTXt`, TIFF ASCII tags).
    pub text: Vec<(String, String)>,
}

impl SurfaceMetadata {
    /// Empty metadata.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether no metadata field is set.
    pub fn is_empty(&self) -> bool {
        self.exif.is_none() && self.xmp.is_none() && self.dpi.is_none() && self.text.is_empty()
    }

    /// Attach a raw EXIF payload.
    pub fn with_exif(mut self, exif: impl Into<Vec<u8>>) -> Self {
        self.exif = Some(exif.into());
        self
    }

    /// Attach an XMP packet.
    pub fn with_xmp(mut self, xmp: impl Into<String>) -> Self {
        self.xmp = Some(xmp.into());
        self
    }

    /// Attach a horizontal and vertical resolution in dots per inch.
    pub fn with_dpi(mut self, x: f32, y: f32) -> Self {
        self.dpi = Some((x, y));
        self
    }

    /// Attach a free-form key/value text entry.
    pub fn with_text(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.text.push((key.into(), value.into()));
        self
    }
}

/// A [`Surface`] paired with its optional [`SurfaceMetadata`].
#[derive(Clone, Debug, PartialEq)]
pub struct AnnotatedSurface {
    pub surface: Surface,
    pub metadata: SurfaceMetadata,
}

impl AnnotatedSurface {
    /// A surface with empty metadata.
    pub fn new(surface: Surface) -> Self {
        Self {
            surface,
            metadata: SurfaceMetadata::new(),
        }
    }

    /// A surface with the given metadata.
    pub fn with_metadata(surface: Surface, metadata: SurfaceMetadata) -> Self {
        Self { surface, metadata }
    }

    /// Replace the metadata sidecar.
    pub fn set_metadata(mut self, metadata: SurfaceMetadata) -> Self {
        self.metadata = metadata;
        self
    }

    /// Predict the losses of encoding this annotated surface in a format
    /// described by `caps`, as a [`LossReport`].
    pub fn fidelity_loss_report(&self, caps: &FormatCaps) -> LossReport {
        fidelity_loss_report(&self.surface, &self.metadata, caps)
    }
}
