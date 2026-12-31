//! `eikopixel` projection for the decoded TIFF model.

use crate::Tiff;
use ::eikopixel::{FromSurface, LossReport, Surface, ToSurface};

impl Tiff {
    /// Build the eikopixel surface described by this decoded image.
    pub(crate) fn build_surface(&self) -> Result<Surface, LossReport> {
        let surface = match self.color_type {
            ::eikopixel::ColorType::Rgb8 => {
                Surface::from_rgb8(self.width, self.height, self.pixels.clone())?
            }
            ::eikopixel::ColorType::Rgba8 => {
                Surface::from_rgba8(self.width, self.height, self.pixels.clone())?
            }
            ::eikopixel::ColorType::Gray8 => {
                Surface::from_gray8(self.width, self.height, self.pixels.clone())?
            }
            ::eikopixel::ColorType::GrayAlpha8 => {
                Surface::from_gray_alpha8(self.width, self.height, self.pixels.clone())?
            }
            ::eikopixel::ColorType::Cmyk8 => {
                Surface::from_cmyk8(self.width, self.height, self.pixels.clone())?
            }
            other => {
                return Err(LossReport::single(format!(
                    "decoded TIFF colour type {} is not a TIFF layout",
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

impl ToSurface for Tiff {
    fn to_surface(&self) -> Result<Surface, LossReport> {
        self.build_surface()
    }
}

impl FromSurface for Tiff {
    fn from_surface(surface: &Surface) -> Result<Self, LossReport> {
        let (bytes, _loss) = crate::encode(surface, &crate::EncodeOptions::default())
            .map_err(|error| LossReport::single(format!("TIFF encode failed: {error}")))?;
        Tiff::decode(&bytes)
            .map_err(|error| LossReport::single(format!("TIFF decode failed: {error}")))
    }
}
