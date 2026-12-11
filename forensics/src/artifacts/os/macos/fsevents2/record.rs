use crate::{
    artifacts::os::macos::fsevents2::{
        error::{FsEventsError, FsEventsResult},
        flags::decode_flags,
        version::FsEventsVersion,
    },
    utils::{
        nom_helper::{nom_take, nom_take_while, nom_u32, nom_u64},
        strings::extract_utf8_string,
    },
};
use common::macos::FsEventsFlag;

/// A single `FsEvent` prior to evidence metadata getting attached
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RawFsEvent {
    /// Path to the record
    pub(super) path: String,
    /// Node for the file
    pub(super) node: u64,
    /// Event ID associated with the record
    pub(super) event_id: u64,
    /// Flags associated with the record
    pub(super) flags: Vec<FsEventsFlag>,
}

/// Ensure the `FsEvent` record has root slash
pub(super) fn normalize_root_path(path: String) -> String {
    if path.starts_with('/') {
        path
    } else {
        format!("/{path}")
    }
}

/// Parse a single `FsEvent` record value from a stream payload
pub(super) fn parse_record<'a>(
    input: &'a [u8],
    version: FsEventsVersion,
    path: &str,
) -> FsEventsResult<(&'a [u8], RawFsEvent)> {
    let (input, path_bytes) =
        nom_take_while(input, 0, "path").map_err(|_err| FsEventsError::truncated(path, "path"))?;
    let (input, _) = nom_take(input, 1u8, "path empty")
        .map_err(|_err| FsEventsError::truncated(path, "path empty"))?;

    let (input, event_id) =
        nom_u64(input, "event_id").map_err(|_err| FsEventsError::truncated(path, "event_id"))?;
    let (input, flag_bits) =
        nom_u32(input, "flags").map_err(|_err| FsEventsError::truncated(path, "flags"))?;

    let mut node = 0;
    let input = if version.has_node() {
        let (input, value) =
            nom_u64(input, "node").map_err(|_err| FsEventsError::truncated(path, "node"))?;
        node = value;

        if version.has_trailer() {
            let (input, _) = nom_u32(input, "trailer")
                .map_err(|_err| FsEventsError::truncated(path, "trailer"))?;
            input
        } else {
            input
        }
    } else {
        input
    };

    Ok((
        input,
        RawFsEvent {
            path: normalize_root_path(extract_utf8_string(path_bytes)),
            node,
            event_id,
            flags: decode_flags(flag_bits),
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::{normalize_root_path, parse_record};
    use crate::artifacts::os::macos::fsevents2::{
        error::FsEventsError, header::parse_header, version::FsEventsVersion,
    };
    use common::macos::FsEventsFlag;
    use std::{fs, path::PathBuf};

    #[test]
    fn test_normalize_root_path_handles_slash() {
        assert_eq!(normalize_root_path(String::from("Users")), "/Users");
        assert_eq!(normalize_root_path(String::from("/Users")), "/Users");
        assert_eq!(normalize_root_path(String::from("//Users")), "//Users");
    }

    #[test]
    fn test_parses_first_uncompressed_dls2_record() {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push("tests/test_data/macos/fsevents/Uncompressed/0000000000027d79");
        let buffer = fs::read(path).unwrap();

        let (payload, header) = parse_header(&buffer, "uncompressed").unwrap();
        assert_eq!(header.version, FsEventsVersion::Dls2);

        let (_rest, record) = parse_record(payload, header.version, "uncompressed").unwrap();
        assert_eq!(record.path, "/Volumes/Preboot");
        assert_eq!(record.event_id, 163140);

        assert_eq!(record.node, 0);
        assert_eq!(
            record.flags,
            [
                FsEventsFlag::Removed,
                FsEventsFlag::IsDirectory,
                FsEventsFlag::Mount,
                FsEventsFlag::Unmount,
            ]
        );
    }

    #[test]
    fn test_parses_dls3_record() {
        let data = [
            46, 68, 111, 99, 117, 109, 101, 110, 116, 82, 101, 118, 105, 115, 105, 111, 110, 115,
            45, 86, 49, 48, 48, 47, 46, 99, 115, 0, 95, 2, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 234, 121,
            17, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ];

        let (rest, record) = parse_record(&data, FsEventsVersion::Dls3, "dls3").unwrap();
        assert!(rest.is_empty());
        assert_eq!(record.path, "/.DocumentRevisions-V100/.cs");
        assert_eq!(record.event_id, 607);

        assert_eq!(record.node, 1145322);
        assert_eq!(
            record.flags,
            vec![FsEventsFlag::PermissionChanged, FsEventsFlag::IsDirectory]
        );
    }

    #[test]
    fn test_rejects_missing_nul() {
        let err = parse_record(b"no-nul", FsEventsVersion::Dls1, "test").unwrap_err();
        match err {
            FsEventsError::Truncated { field, .. } => assert_eq!(field, "path empty"),
            other => panic!("unexpected error: {other:?}"),
        }
    }
}
