//! `eikopixel` projection for the decoded HEIC model.

use crate::Heic;
use ::eikopixel::{FromSurface, LossReport, Surface, ToSurface};

impl Heic {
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
                    "decoded HEIC colour type {} is not a HEIC layout",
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

impl ToSurface for Heic {
    fn to_surface(&self) -> Result<Surface, LossReport> {
        self.build_surface()
    }
}

impl FromSurface for Heic {
    fn from_surface(surface: &Surface) -> Result<Self, LossReport> {
        let (bytes, _loss) = crate::encode(surface, &crate::EncodeOptions::default())
            .map_err(|error| LossReport::single(format!("HEIC encode failed: {error}")))?;
        Heic::decode(&bytes)
            .map_err(|error| LossReport::single(format!("HEIC decode failed: {error}")))
    }
}
