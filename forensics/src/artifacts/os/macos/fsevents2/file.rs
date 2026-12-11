use crate::{
    artifacts::os::macos::fsevents2::{
        error::{FsEventsError, FsEventsResult},
        header::parse_header,
        record::{RawFsEvent, parse_record},
    },
    utils::compression::decompress::decompress_gzip_data,
};
use tracing::{debug, error};

/// Decompress and parse `FsEvents` data
pub(super) fn parse_fsevents_bytes(
    compressed: Vec<u8>,
    path: &str,
) -> FsEventsResult<Vec<RawFsEvent>> {
    let bytes =
        decompress_gzip_data(compressed).map_err(|err| FsEventsError::decompress(path, err))?;

    parse_fsevents_data(&bytes, path)
}

/// Parse decompressed `FsEvents` data
fn parse_fsevents_data(data: &[u8], path: &str) -> FsEventsResult<Vec<RawFsEvent>> {
    let mut records = Vec::new();
    let mut input = data;

    while !input.is_empty() {
        let (remaining, header) = parse_header(input, path)?;
        let payload_size = header.payload_size() as usize;

        let remaining_bytes = remaining.len();
        if remaining_bytes < payload_size {
            error!("Payload size ({payload_size}) larger than remaining bytes ({remaining_bytes})");
            break;
        }

        let (stream, after) = remaining.split_at(payload_size);
        let mut stream = stream;

        while !stream.is_empty() {
            let (next, record) = parse_record(stream, header.version, path)?;
            records.push(record);
            stream = next;
        }

        input = after;
    }

    debug!("Parsed Fsvents ('{path}'). Got {} records", records.len());

    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::{parse_fsevents_bytes, parse_fsevents_data};
    use crate::artifacts::os::macos::fsevents2::error::FsEventsError;
    use std::{fs, path::PathBuf};

    fn fixture(relative: &str) -> PathBuf {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push(relative);
        path
    }

    #[test]
    fn test_parses_dls2_gzip_fixture() {
        let path = fixture("tests/test_data/macos/fsevents/DLS2/0000000000027d79");
        let bytes = fs::read(&path).unwrap();
        let records = parse_fsevents_bytes(bytes, path.to_str().unwrap()).unwrap();

        assert_eq!(records.len(), 736);
        assert_eq!(records[0].path, "/Volumes/Preboot");
        assert_eq!(records[0].event_id, 163140);
    }

    #[test]
    fn test_parses_dls2_uncompressed_fixture() {
        let path = fixture("tests/test_data/macos/fsevents/Uncompressed/0000000000027d79");
        let bytes = fs::read(&path).unwrap();
        let records = parse_fsevents_data(&bytes, path.to_str().unwrap()).unwrap();
        assert_eq!(records.len(), 736);
    }

    #[test]
    fn parses_dls1_gzip_fixture() {
        let path = fixture("tests/test_data/macos/fsevents/DLS1/0000000000027d7a");
        let bytes = fs::read(&path).unwrap();
        let records = parse_fsevents_bytes(bytes, path.to_str().unwrap()).unwrap();

        assert_eq!(records.len(), 2);
        assert_eq!(records[0].path, "/.fseventsd/sl-compat");
        assert_eq!(records[0].event_id, 163194);
        assert_eq!(records[0].node, 0);
    }

    #[test]
    fn test_parses_larger_dls2_fixture() {
        let path = fixture("tests/test_data/macos/fsevents/DLS2/000000000002469c");
        let bytes = fs::read(&path).unwrap();
        let records = parse_fsevents_bytes(bytes, path.to_str().unwrap()).unwrap();
        assert_eq!(records.len(), 5000);
    }

    #[test]
    fn test_rejects_malformed_gzip_payload() {
        let path = fixture("tests/test_data/macos/fsevents/Malformed/malformed");
        let bytes = fs::read(&path).unwrap();
        let err = parse_fsevents_bytes(bytes, "malformed").unwrap_err();

        assert!(matches!(
            err,
            FsEventsError::Decompress { .. }
                | FsEventsError::Truncated { .. }
                | FsEventsError::UnknownSignature { .. }
                | FsEventsError::InvalidStream { .. }
        ));
    }
}
