use crate::{
    artifacts::os::macos::fsevents2::{
        error::{FsEventsError, FsEventsResult},
        version::FsEventsVersion,
    },
    utils::nom_helper::nom_u32,
};
use tracing::debug;

/// Parsed `FsEvents` header
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FsEventsHeader {
    /// `FsEvents` version
    pub(super) version: FsEventsVersion,
    /// Size of the stream in bytes. Includes header size
    pub(super) stream_size: u32,
}

impl FsEventsHeader {
    /// Return the size of the `FsEvents` payload.
    /// Excludes the header size
    pub(super) fn payload_size(self) -> u32 {
        let header_size = 12;
        self.stream_size - header_size
    }
}

/// Parse the `FsEvents` header
pub(super) fn parse_header<'a>(
    input: &'a [u8],
    path: &str,
) -> FsEventsResult<(&'a [u8], FsEventsHeader)> {
    let (input, sig) =
        nom_u32(input, "signature").map_err(|_err| FsEventsError::truncated(path, "signature"))?;

    let version =
        FsEventsVersion::parse(sig).ok_or_else(|| FsEventsError::unknown_signature(path, sig))?;

    let (input, _padding) =
        nom_u32(input, "padding").map_err(|_err| FsEventsError::truncated(path, "padding"))?;
    let (input, stream_size) = nom_u32(input, "stream_size")
        .map_err(|_err| FsEventsError::truncated(path, "stream_size"))?;

    let header_size = 12;
    if stream_size < header_size {
        return Err(FsEventsError::invalid_stream(
            path,
            format!("stream_size {stream_size} is smaller than header size {header_size}"),
        ));
    }

    debug!("Parsed FsEvents ('{path}') header. Version: {version:?}. Stream size: {stream_size}");
    Ok((
        input,
        FsEventsHeader {
            version,
            stream_size,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::parse_header;
    use crate::artifacts::os::macos::fsevents2::{error::FsEventsError, version::FsEventsVersion};
    use std::{fs, path::PathBuf};

    #[test]
    fn test_parses_dls2_fixture_header() {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push("tests/test_data/macos/fsevents/Headers/dls2header");
        let buffer = fs::read(&path).unwrap();

        let (rest, header) = parse_header(&buffer, "dls2header").unwrap();
        assert_eq!(header.version, FsEventsVersion::Dls2);
        assert_eq!(header.stream_size, 78970);
        assert_eq!(header.payload_size(), 78970 - 12);
        assert_eq!(rest.len(), buffer.len() - 12 as usize);
    }

    #[test]
    fn test_rejects_unknown_signature() {
        let data = [0x39_u8, 0x53, 0x4c, 0x44, 0, 0, 0, 0, 12, 0, 0, 0];

        let err = parse_header(&data, "test").unwrap_err();
        match err {
            FsEventsError::UnknownSignature { path, sig } => {
                assert_eq!(path, "test");
                assert_eq!(sig, 0x444c_5339);
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn test_rejects_truncated_header() {
        let err = parse_header(&[0x31, 0x53, 0x4c], "test").unwrap_err();
        match err {
            FsEventsError::Truncated { field, .. } => assert_eq!(field, "signature"),
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn rejects_tiny_stream_size() {
        let data = [
            0x31_u8, 0x53, 0x4c, 0x44, // DLS1
            0, 0, 0, 0, // padding
            8, 0, 0, 0, // stream_size < 12
        ];

        let err = parse_header(&data, "test").unwrap_err();
        assert!(matches!(err, FsEventsError::InvalidStream { .. }));
    }
}
