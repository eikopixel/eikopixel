//! `eikopixel` projection for the decoded WebP model.

use crate::Webp;
use ::eikopixel::{FromSurface, LossReport, Surface, ToSurface};

impl Webp {
    /// Build the eikopixel surface described by this decoded image.
    pub(crate) fn build_surface(&self) -> Result<Surface, LossReport> {
        let surface = match self.color_type {
            ::eikopixel::ColorType::Rgb8 => {
                Surface::from_rgb8(self.width, self.height, self.pixels.clone())?
            }
            ::eikopixel::ColorType::Rgba8 => {
                Surface::from_rgba8(self.width, self.height, self.pixels.clone())?
            }
            other => {
                return Err(LossReport::single(format!(
                    "decoded WebP colour type {} is not a WebP layout",
                    other.label()
                )))
            }
        };
        Ok(match &self.icc_profile {
            Some(profile) => surface.with_icc_profile(profile.clone()),
            None => surface,
        })
    }
}

impl ToSurface for Webp {
    fn to_surface(&self) -> Result<Surface, LossReport> {
        self.build_surface()
    }
}

impl FromSurface for Webp {
    fn from_surface(surface: &Surface) -> Result<Self, LossReport> {
        let (bytes, _loss) = crate::encode(surface, &crate::EncodeOptions::default())
            .map_err(|error| LossReport::single(format!("WebP encode failed: {error}")))?;
        Webp::decode(&bytes)
            .map_err(|error| LossReport::single(format!("WebP decode failed: {error}")))
    }
}
