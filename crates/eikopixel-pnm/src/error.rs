//! Model-level failure modes for the Netpbm codec.

use std::fmt;

/// Something that prevents a Netpbm stream or surface from being projected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The bytes are not a well-formed Netpbm stream (wrong signature, truncated
    /// headers or raster, invalid samples, ...).
    Format(String),
    /// The stream is a valid Netpbm variant this crate does not support.
    Unsupported(String),
    /// The image dimensions or buffer sizes exceed this crate's limits.
    LimitsExceeded(String),
    /// The surface cannot be encoded (wrong layout, malformed palette, ...).
    InvalidSurface(String),
    /// The encoder rejected the image.
    Encode(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Format(message) => write!(f, "invalid Netpbm stream: {message}"),
            Self::Unsupported(message) => write!(f, "unsupported Netpbm feature: {message}"),
            Self::LimitsExceeded(message) => write!(f, "Netpbm limits exceeded: {message}"),
            Self::InvalidSurface(message) => write!(f, "invalid surface for Netpbm: {message}"),
            Self::Encode(message) => write!(f, "Netpbm encode failed: {message}"),
        }
    }
}

impl std::error::Error for Error {}
