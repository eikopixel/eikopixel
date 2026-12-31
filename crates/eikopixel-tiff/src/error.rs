//! Model-level failure modes for the TIFF codec.

use std::fmt;

/// Something that prevents a TIFF stream or surface from being projected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The bytes are not a well-formed TIFF stream (wrong byte-order marker
    /// or magic number, truncated or corrupt data, ...).
    Format(String),
    /// The stream is a valid TIFF feature this crate does not support.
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
            Self::Format(message) => write!(f, "invalid TIFF stream: {message}"),
            Self::Unsupported(message) => write!(f, "unsupported TIFF feature: {message}"),
            Self::LimitsExceeded(message) => write!(f, "TIFF limits exceeded: {message}"),
            Self::InvalidSurface(message) => write!(f, "invalid surface for TIFF: {message}"),
            Self::Encode(message) => write!(f, "TIFF encode failed: {message}"),
        }
    }
}

impl std::error::Error for Error {}
