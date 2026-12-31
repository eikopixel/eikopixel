//! Model-level failure modes for the AVIF codec.

use std::fmt;

/// Something that prevents an AVIF stream or surface from being projected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The bytes are not a well-formed AVIF stream (wrong signature,
    /// truncated or corrupt container/bitstream data, ...).
    Format(String),
    /// The stream is a valid AVIF/HEIF feature this crate does not support.
    Unsupported(String),
    /// The image dimensions or buffer sizes exceed this crate's limits.
    LimitsExceeded(String),
    /// The surface cannot be encoded (wrong layout, malformed palette, ...).
    InvalidSurface(String),
    /// The underlying encoder rejected the image.
    Encode(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Format(message) => write!(f, "invalid AVIF stream: {message}"),
            Self::Unsupported(message) => write!(f, "unsupported AVIF feature: {message}"),
            Self::LimitsExceeded(message) => write!(f, "AVIF limits exceeded: {message}"),
            Self::InvalidSurface(message) => write!(f, "invalid surface for AVIF: {message}"),
            Self::Encode(message) => write!(f, "AVIF encode failed: {message}"),
        }
    }
}

impl std::error::Error for Error {}
