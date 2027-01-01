//! `eikopixel` projection for the decoded Netpbm model.

use crate::Pnm;
use ::eikopixel::{ColorSpace, ColorType, FromSurface, LossReport, Surface, ToSurface};

impl Pnm {
    /// Build the eikopixel surface described by this decoded image.
    pub(crate) fn build_surface(&self) -> Result<Surface, LossReport> {
        let pixels = self.pixels.clone();
        let mut surface = match self.color_type {
            ColorType::Gray8 => Surface::from_gray8(self.width, self.height, pixels)?,
            ColorType::GrayAlpha8 => Surface::from_gray_alpha8(self.width, self.height, pixels)?,
            ColorType::Rgb8 => Surface::from_rgb8(self.width, self.height, pixels)?,
            ColorType::Rgba8 => Surface::from_rgba8(self.width, self.height, pixels)?,
            ColorType::Gray16 => Surface::from_gray16(self.width, self.height, pixels)?,
            ColorType::GrayAlpha16 => Surface::from_gray_alpha16(self.width, self.height, pixels)?,
            ColorType::Rgb16 => Surface::from_rgb16(self.width, self.height, pixels)?,
            ColorType::Rgba16 => Surface::from_rgba16(self.width, self.height, pixels)?,
            ColorType::Cmyk8 => Surface::from_cmyk8(self.width, self.height, pixels)?
                .with_color_space(ColorSpace::Cmyk),
            other => {
                return Err(LossReport::single(format!(
                    "decoded Netpbm colour type {} is not a Netpbm layout",
                    other.label()
                )))
            }
        };
        if let Some(profile) = &self.icc_profile {
            surface = surface.with_icc_profile(profile.clone());
        }
        Ok(surface)
    }
}

impl ToSurface for Pnm {
    fn to_surface(&self) -> Result<Surface, LossReport> {
        self.build_surface()
    }
}

impl FromSurface for Pnm {
    fn from_surface(surface: &Surface) -> Result<Self, LossReport> {
        let (bytes, _loss) = crate::encode(surface, &crate::EncodeOptions::default())
            .map_err(|error| LossReport::single(format!("Netpbm encode failed: {error}")))?;
        Pnm::decode(&bytes)
            .map_err(|error| LossReport::single(format!("Netpbm decode failed: {error}")))
    }
}
