//! `eikopixel` projection for the decoded TGA model.

use crate::Tga;
use ::eikopixel::{ColorType, FromSurface, LossReport, Surface, ToSurface};

impl Tga {
    /// Build the eikopixel surface described by this decoded image.
    pub(crate) fn build_surface(&self) -> Result<Surface, LossReport> {
        let pixels = self.pixels.clone();
        let surface = match self.color_type {
            ColorType::Gray8 => Surface::from_gray8(self.width, self.height, pixels)?,
            ColorType::GrayAlpha8 => Surface::from_gray_alpha8(self.width, self.height, pixels)?,
            ColorType::Rgb8 => Surface::from_rgb8(self.width, self.height, pixels)?,
            ColorType::Rgba8 => Surface::from_rgba8(self.width, self.height, pixels)?,
            other => {
                return Err(LossReport::single(format!(
                    "decoded TGA colour type {} is not a TGA layout",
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

impl ToSurface for Tga {
    fn to_surface(&self) -> Result<Surface, LossReport> {
        self.build_surface()
    }
}

impl FromSurface for Tga {
    fn from_surface(surface: &Surface) -> Result<Self, LossReport> {
        let (bytes, _loss) = crate::encode(surface, &crate::EncodeOptions::default())
            .map_err(|error| LossReport::single(format!("TGA encode failed: {error}")))?;
        Tga::decode(&bytes)
            .map_err(|error| LossReport::single(format!("TGA decode failed: {error}")))
    }
}
