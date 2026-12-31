//! `eikopixel` projection for the decoded JPEG XL model.

use crate::Jxl;
use ::eikopixel::{FromSurface, LossReport, Surface, ToSurface};

impl Jxl {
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
            ::eikopixel::ColorType::Rgb16 => {
                Surface::from_rgb16(self.width, self.height, self.pixels.clone())?
            }
            ::eikopixel::ColorType::Rgba16 => {
                Surface::from_rgba16(self.width, self.height, self.pixels.clone())?
            }
            ::eikopixel::ColorType::Gray16 => {
                Surface::from_gray16(self.width, self.height, self.pixels.clone())?
            }
            ::eikopixel::ColorType::GrayAlpha16 => {
                Surface::from_gray_alpha16(self.width, self.height, self.pixels.clone())?
            }
            ::eikopixel::ColorType::Cmyk8 => {
                Surface::from_cmyk8(self.width, self.height, self.pixels.clone())?
            }
            other => {
                return Err(LossReport::single(format!(
                    "decoded JPEG XL colour type {} is not a JPEG XL layout",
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

impl ToSurface for Jxl {
    fn to_surface(&self) -> Result<Surface, LossReport> {
        self.build_surface()
    }
}

impl FromSurface for Jxl {
    fn from_surface(surface: &Surface) -> Result<Self, LossReport> {
        let (bytes, _loss) = crate::encode(surface, &crate::EncodeOptions::default())
            .map_err(|error| LossReport::single(format!("JPEG XL encode failed: {error}")))?;
        Jxl::decode(&bytes)
            .map_err(|error| LossReport::single(format!("JPEG XL decode failed: {error}")))
    }
}
