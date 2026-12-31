//! `eikopixel` projection for the decoded JPEG model.

use crate::Jpeg;
use ::eikopixel::{FromSurface, LossReport, Surface, ToSurface};

impl Jpeg {
    /// Build the eikopixel surface described by this decoded image.
    pub(crate) fn build_surface(&self) -> Result<Surface, LossReport> {
        let surface = match self.color_type {
            ::eikopixel::ColorType::Rgb8 => {
                Surface::from_rgb8(self.width, self.height, self.pixels.clone())?
            }
            ::eikopixel::ColorType::Gray8 => {
                Surface::from_gray8(self.width, self.height, self.pixels.clone())?
            }
            ::eikopixel::ColorType::Cmyk8 => {
                Surface::from_cmyk8(self.width, self.height, self.pixels.clone())?
            }
            other => {
                return Err(LossReport::single(format!(
                    "decoded JPEG colour type {} is not a JPEG layout",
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

impl ToSurface for Jpeg {
    fn to_surface(&self) -> Result<Surface, LossReport> {
        self.build_surface()
    }
}

impl FromSurface for Jpeg {
    fn from_surface(surface: &Surface) -> Result<Self, LossReport> {
        let (bytes, _loss) = crate::encode(surface, &crate::EncodeOptions::default())
            .map_err(|error| LossReport::single(format!("JPEG encode failed: {error}")))?;
        Jpeg::decode(&bytes)
            .map_err(|error| LossReport::single(format!("JPEG decode failed: {error}")))
    }
}
