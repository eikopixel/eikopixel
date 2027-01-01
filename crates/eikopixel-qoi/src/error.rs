//! Model-level failure modes for the QOI codec.

use std::fmt;

/// Something that prevents a QOI stream or surface from being projected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The bytes are not a well-formed QOI stream (wrong signature, truncated
    /// header or chunks, run overrunning the image, ...).
    Format(String),
    /// The stream is a valid QOI variant this crate does not support.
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
            Self::Format(message) => write!(f, "invalid QOI stream: {message}"),
            Self::Unsupported(message) => write!(f, "unsupported QOI feature: {message}"),
            Self::LimitsExceeded(message) => write!(f, "QOI limits exceeded: {message}"),
            Self::InvalidSurface(message) => write!(f, "invalid surface for QOI: {message}"),
            Self::Encode(message) => write!(f, "QOI encode failed: {message}"),
        }
    }
}

impl std::error::Error for Error {}
