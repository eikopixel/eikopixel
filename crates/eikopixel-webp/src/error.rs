//! Model-level failure modes for the WebP codec.

use std::fmt;

/// Something that prevents a WebP stream or surface from being projected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The bytes are not a well-formed WebP stream (wrong RIFF/WEBP
    /// signature, truncated or corrupt chunk data, ...).
    Format(String),
    /// The stream is a valid WebP feature this crate does not support.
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
            Self::Format(message) => write!(f, "invalid WebP stream: {message}"),
            Self::Unsupported(message) => write!(f, "unsupported WebP feature: {message}"),
            Self::LimitsExceeded(message) => write!(f, "WebP limits exceeded: {message}"),
            Self::InvalidSurface(message) => write!(f, "invalid surface for WebP: {message}"),
            Self::Encode(message) => write!(f, "WebP encode failed: {message}"),
        }
    }
}

impl std::error::Error for Error {}
