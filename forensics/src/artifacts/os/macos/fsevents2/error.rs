use std::fmt::{self, Debug};

pub(crate) type FsEventsResult<T> = Result<T, FsEventsError>;

#[derive(Debug)]
pub(crate) enum FsEventsError {
    /// Gzip decompression failure
    Decompress {
        /// Path to `FsEvents` file
        path: String,
        /// Error source
        source: String,
    },
    /// Byte input was truncated
    Truncated {
        /// Path to `FsEvents` file
        path: String,
        /// `FseEvent` value
        field: &'static str,
    },
    /// Bad header signature
    UnknownSignature {
        /// Path to `FsEvents` file
        path: String,
        /// Signature found
        sig: u32,
    },
    /// Stream size corrupt or too small
    InvalidStream {
        /// Path to `FsEvents` file
        path: String,
        /// Reason for the invalid stream
        reason: String,
    },
    /// Accessor I/O errors
    Io {
        /// Path to `FsEvents` file
        path: String,
        /// Error source
        source: String,
    },
    /// Serde errors
    Serialize {
        /// Path to `FsEvents` file
        path: String,
        /// Error source
        source: String,
    },
    /// Failed to output results
    Output {
        /// Path to `FsEvents` file
        path: String,
        /// Error source
        source: String,
    },
}

impl FsEventsError {
    /// Failed to gzip decompress `FsEvents` bytes
    pub(super) fn decompress(path: impl Into<String>, source: impl Debug) -> Self {
        Self::Decompress {
            path: path.into(),
            source: format!("{source:?}"),
        }
    }

    /// Could not parse `FsEvents` bytes
    pub(super) fn truncated(path: impl Into<String>, field: &'static str) -> Self {
        Self::Truncated {
            path: path.into(),
            field,
        }
    }

    /// Bad header signature
    pub(super) fn unknown_signature(path: impl Into<String>, sig: u32) -> Self {
        Self::UnknownSignature {
            path: path.into(),
            sig,
        }
    }

    /// `FsEvents` stream was too small or corrupt
    pub(super) fn invalid_stream(path: impl Into<String>, reason: impl Into<String>) -> Self {
        Self::InvalidStream {
            path: path.into(),
            reason: reason.into(),
        }
    }

    /// Could not read `FsEvents` data
    pub(super) fn io(path: impl Into<String>, source: impl fmt::Debug) -> Self {
        Self::Io {
            path: path.into(),
            source: format!("{source:?}"),
        }
    }

    /// Could not serialize `FsEvents` data
    pub(super) fn serialize(path: impl Into<String>, source: impl fmt::Debug) -> Self {
        Self::Serialize {
            path: path.into(),
            source: format!("{source:?}"),
        }
    }

    /// Could not output `FsEvents` data
    pub(super) fn output(path: impl Into<String>, source: impl fmt::Debug) -> Self {
        Self::Output {
            path: path.into(),
            source: format!("{source:?}"),
        }
    }
}

impl std::error::Error for FsEventsError {}

impl fmt::Display for FsEventsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Decompress { path, source } => {
                write!(f, "Coudl not decompress FsEvents file '{path}': {source}")
            }
            Self::Truncated { path, field } => {
                write!(f, "FsEvents file '{path}' truncated while reading {field}")
            }
            Self::UnknownSignature { path, sig } => {
                write!(f, "Unknown FSEvents signature {sig:#010x} in '{path}'")
            }
            Self::InvalidStream { path, reason } => {
                write!(f, "Invalid FSEvents stream in '{path}': {reason}")
            }
            Self::Io { path, source } => {
                write!(f, "FSEvents I/O failed for '{path}': {source}")
            }
            Self::Serialize { path, source } => {
                write!(f, "Could not serialize FSEvents from '{path}': {source}")
            }
            Self::Output { path, source } => {
                write!(f, "Could not output FSEvents from '{path}': {source}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::FsEventsError;

    #[test]
    fn display_includes_path_and_field() {
        let err = FsEventsError::truncated("host:/tmp/fsevents", "stream_size");
        let msg = err.to_string();
        assert!(msg.contains("host:/tmp/fsevents"));
        assert!(msg.contains("stream_size"));
    }

    #[test]
    fn unknown_signature_is_hex() {
        let err = FsEventsError::unknown_signature("test", 0x444c5339);
        assert!(err.to_string().contains("0x444c5339"));
    }
}
