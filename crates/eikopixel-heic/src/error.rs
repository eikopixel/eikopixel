//! Model-level failure modes for the HEIC codec.

use std::fmt;

/// Something that prevents a HEIC stream or surface from being projected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The bytes are not a well-formed HEIC stream (wrong signature,
    /// truncated or corrupt container/bitstream data, ...).
    Format(String),
    /// The stream is a valid HEIF/HEIC feature this crate does not support.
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
            Self::Format(message) => write!(f, "invalid HEIC stream: {message}"),
            Self::Unsupported(message) => write!(f, "unsupported HEIC feature: {message}"),
            Self::LimitsExceeded(message) => write!(f, "HEIC limits exceeded: {message}"),
            Self::InvalidSurface(message) => write!(f, "invalid surface for HEIC: {message}"),
            Self::Encode(message) => write!(f, "HEIC encode failed: {message}"),
        }
    }
}

impl std::error::Error for Error {}
