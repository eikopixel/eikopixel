//! `eikopixel` projection for the decoded AVIF model.

use crate::Avif;
use ::eikopixel::{FromSurface, LossReport, Surface, ToSurface};

impl Avif {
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
                    "decoded AVIF colour type {} is not an AVIF layout",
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

impl ToSurface for Avif {
    fn to_surface(&self) -> Result<Surface, LossReport> {
        self.build_surface()
    }
}

impl FromSurface for Avif {
    fn from_surface(surface: &Surface) -> Result<Self, LossReport> {
        let (bytes, _loss) = crate::encode(surface, &crate::EncodeOptions::default())
            .map_err(|error| LossReport::single(format!("AVIF encode failed: {error}")))?;
        Avif::decode(&bytes)
            .map_err(|error| LossReport::single(format!("AVIF decode failed: {error}")))
    }
}
