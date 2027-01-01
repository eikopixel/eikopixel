//! `eikopixel` projection for the decoded QOI model.

use crate::Qoi;
use ::eikopixel::{ColorType, FromSurface, LossReport, Surface, ToSurface};

impl Qoi {
    /// Build the eikopixel surface described by this decoded image.
    pub(crate) fn build_surface(&self) -> Result<Surface, LossReport> {
        let pixels = self.pixels.clone();
        let surface = match self.color_type {
            ColorType::Rgb8 => Surface::from_rgb8(self.width, self.height, pixels)?
                .with_color_space(self.color_space),
            ColorType::Rgba8 => Surface::from_rgba8(self.width, self.height, pixels)?
                .with_color_space(self.color_space),
            other => {
                return Err(LossReport::single(format!(
                    "decoded QOI colour type {} is not a QOI layout",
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

impl ToSurface for Qoi {
    fn to_surface(&self) -> Result<Surface, LossReport> {
        self.build_surface()
    }
}

impl FromSurface for Qoi {
    fn from_surface(surface: &Surface) -> Result<Self, LossReport> {
        let (bytes, _loss) = crate::encode(surface, &crate::EncodeOptions::default())
            .map_err(|error| LossReport::single(format!("QOI encode failed: {error}")))?;
        Qoi::decode(&bytes)
            .map_err(|error| LossReport::single(format!("QOI decode failed: {error}")))
    }
}
