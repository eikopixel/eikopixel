//! Model-level failure modes for the DDS codec.

use std::fmt;

/// Something that prevents a DDS stream or surface from being projected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The bytes are not a well-formed DDS stream (wrong signature, truncated
    /// header or pixel data, bad channel masks, ...).
    Format(String),
    /// The stream is a valid DDS variant this crate does not support
    /// (cubemaps, volumes, arrays, signed BC4/BC5, other compressions, ...).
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
            Self::Format(message) => write!(f, "invalid DDS stream: {message}"),
            Self::Unsupported(message) => write!(f, "unsupported DDS feature: {message}"),
            Self::LimitsExceeded(message) => write!(f, "DDS limits exceeded: {message}"),
            Self::InvalidSurface(message) => write!(f, "invalid surface for DDS: {message}"),
            Self::Encode(message) => write!(f, "DDS encode failed: {message}"),
        }
    }
}

impl std::error::Error for Error {}
