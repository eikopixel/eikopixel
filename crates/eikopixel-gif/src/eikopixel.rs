//! `eikopixel` projection for the decoded GIF model.

use crate::Gif;
use ::eikopixel::{FromSurface, LossReport, Surface, ToSurface};

impl Gif {
    /// Build the eikopixel surface described by this decoded image.
    pub(crate) fn build_surface(&self) -> Result<Surface, LossReport> {
        let surface = Surface::from_rgba8(self.width, self.height, self.pixels.clone())?;
        Ok(match &self.icc_profile {
            Some(profile) => surface.with_icc_profile(profile.clone()),
            None => surface,
        })
    }
}

impl ToSurface for Gif {
    fn to_surface(&self) -> Result<Surface, LossReport> {
        self.build_surface()
    }
}

impl FromSurface for Gif {
    fn from_surface(surface: &Surface) -> Result<Self, LossReport> {
        let (bytes, _loss) = crate::encode(surface, &crate::EncodeOptions::default())
            .map_err(|error| LossReport::single(format!("GIF encode failed: {error}")))?;
        Gif::decode(&bytes)
            .map_err(|error| LossReport::single(format!("GIF decode failed: {error}")))
    }
}
