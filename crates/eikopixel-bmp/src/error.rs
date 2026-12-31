//! Model-level failure modes for the BMP codec.

use std::fmt;

/// Something that prevents a BMP stream or surface from being projected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The bytes are not a well-formed BMP stream (wrong signature, truncated
    /// headers or pixel data, ...).
    Format(String),
    /// The stream is a valid BMP variant this crate does not support (for
    /// example 1/4/8/16-bit or RLE-compressed bitmaps).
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
            Self::Format(message) => write!(f, "invalid BMP stream: {message}"),
            Self::Unsupported(message) => write!(f, "unsupported BMP feature: {message}"),
            Self::LimitsExceeded(message) => write!(f, "BMP limits exceeded: {message}"),
            Self::InvalidSurface(message) => write!(f, "invalid surface for BMP: {message}"),
            Self::Encode(message) => write!(f, "BMP encode failed: {message}"),
        }
    }
}

impl std::error::Error for Error {}
