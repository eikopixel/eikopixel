//! Model-level failure modes for the JPEG XL codec.

use std::fmt;

/// Something that prevents a JPEG XL stream or surface from being projected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The bytes are not a well-formed JPEG XL stream (wrong signature,
    /// truncated or corrupt bitstream data, ...).
    Format(String),
    /// The stream is a valid JPEG XL feature this crate does not support.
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
            Self::Format(message) => write!(f, "invalid JPEG XL stream: {message}"),
            Self::Unsupported(message) => write!(f, "unsupported JPEG XL feature: {message}"),
            Self::LimitsExceeded(message) => write!(f, "JPEG XL limits exceeded: {message}"),
            Self::InvalidSurface(message) => write!(f, "invalid surface for JPEG XL: {message}"),
            Self::Encode(message) => write!(f, "JPEG XL encode failed: {message}"),
        }
    }
}

impl std::error::Error for Error {}
