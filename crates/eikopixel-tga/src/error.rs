//! Model-level failure modes for the TGA codec.

use std::fmt;

/// Something that prevents a TGA stream or surface from being projected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The bytes are not a well-formed TGA stream (wrong header, truncated
    /// or overrunning RLE packets, bad palette index, ...).
    Format(String),
    /// The stream is a valid TGA variant this crate does not support.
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
            Self::Format(message) => write!(f, "invalid TGA stream: {message}"),
            Self::Unsupported(message) => write!(f, "unsupported TGA feature: {message}"),
            Self::LimitsExceeded(message) => write!(f, "TGA limits exceeded: {message}"),
            Self::InvalidSurface(message) => write!(f, "invalid surface for TGA: {message}"),
            Self::Encode(message) => write!(f, "TGA encode failed: {message}"),
        }
    }
}

impl std::error::Error for Error {}
