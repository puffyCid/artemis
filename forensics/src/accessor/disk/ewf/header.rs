use crate::{
    accessor::{
        disk::inspect::read_at,
        error::{AccessorError, AccessorResult},
    },
    utils::nom_helper::{nom_u8, nom_u16, nom_u64},
};
use std::io::{Read, Seek};

/// Parsed EWF header data
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct EwfHeader {
    /// Segment number for the header. Should start at 1
    pub(super) segment_number: u16,
}

impl EwfHeader {
    /// Check if the provided EWF header is the first segment
    pub(super) fn check_first_segment(self) -> AccessorResult<()> {
        if self.segment_number != 1 {
            return Err(AccessorError::volume(format!(
                "EWF source must be the first segment, found segment {}",
                self.segment_number
            )));
        }

        Ok(())
    }
}

/// Read the 13 byte EWF header
pub(super) fn read_header<R: Read + Seek>(reader: &mut R) -> AccessorResult<EwfHeader> {
    let header_length = 13;
    let data = read_at(reader, 0, header_length)?;

    parse_header(&data)
}

/// Parse the EWF header to determine the segment number
fn parse_header(data: &[u8]) -> AccessorResult<EwfHeader> {
    let (input, sig) = nom_u64(data, "EWF header signature is truncated")?;
    is_unsupported(sig)?;

    // Last validation to reject anything that is not EWF version 1
    let ewf_sig = 0xff0a0d09465645;
    if sig != ewf_sig {
        return Err(AccessorError::volume(format!(
            "Invalid EWF signature {:x?}. Wanted EVF",
            sig,
        )));
    }

    let (input, start_fields) = nom_u8(input, "EWF header start of fields is truncated")?;
    let (input, segment_number) = nom_u16(input, "EWF header segment is truncated")?;
    let (_, end_fields) = nom_u16(input, "EWF header end of fields is truncated")?;

    if start_fields != 1 {
        return Err(AccessorError::volume(format!(
            "Invalid EWF start of fields {start_fields}. Wanted 1"
        )));
    }

    if end_fields != 0 {
        return Err(AccessorError::volume(format!(
            "Invalid EWF end of fields {end_fields}. Wanted 0"
        )));
    }

    if segment_number == 0 {
        return Err(AccessorError::volume(
            "EWF segment number must be 1 or higher",
        ));
    }

    Ok(EwfHeader { segment_number })
}

/// We only support EWF version 1 currently
fn is_unsupported(sig: u64) -> AccessorResult<()> {
    let lvf_sig = 0xff0a0d0946564c;
    let evf2_sig = 0x810a0d32465645;
    let lef2_sig = 0x810a0d3246454c;
    let adcrypt_sig = 0x054505952434441;

    if sig == adcrypt_sig {
        return Err(AccessorError::volume(
            "Encrypted EWF files are not supported",
        ));
    }

    if sig == lvf_sig {
        return Err(AccessorError::volume(
            "EWF-L01 logical images are not supported",
        ));
    }

    if sig == evf2_sig || sig == lef2_sig {
        return Err(AccessorError::volume(
            "EWF version 2 files are not supported",
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{EwfHeader, parse_header, read_header};
    use crate::accessor::error::AccessorError;
    use std::{fs::File, path::PathBuf};

    fn fixture(relative: &str) -> PathBuf {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push(relative);
        path
    }

    fn ewf_header(segment_number: u16) -> Vec<u8> {
        let mut data = b"EVF\x09\x0d\x0a\xff\x00".to_vec();
        data.push(0x01);

        data.extend_from_slice(&segment_number.to_le_bytes());
        data.extend_from_slice(&0_u16.to_le_bytes());
        data
    }

    fn volume_reason<T>(result: Result<T, AccessorError>) -> String {
        match result {
            Err(AccessorError::Volume { reason }) => reason,
            Err(err) => panic!("expected a volume error, got {err}"),
            Ok(_) => panic!("expected a volume error"),
        }
    }

    #[test]
    fn test_parse_header_segment_one() {
        let header = parse_header(&ewf_header(1)).unwrap();
        assert_eq!(header, EwfHeader { segment_number: 1 });
        header.check_first_segment().unwrap();
    }

    #[test]
    fn test_parse_header_later_segment() {
        let header = parse_header(&ewf_header(2)).unwrap();
        assert_eq!(header.segment_number, 2);

        let err = header.check_first_segment().unwrap_err();
        assert!(volume_reason::<()>(Err(err)).contains("first segment"));
    }

    #[test]
    fn test_read_ewfacquire_header() {
        let mut file = File::open(fixture("tests/test_data/disks/ewf/test.E01")).unwrap();
        let header = read_header(&mut file).unwrap();
        assert_eq!(header.segment_number, 1);
    }

    #[test]
    fn test_read_ftk_split_headers() {
        let mut first = File::open(fixture(
            "tests/test_data/disks/ewf/split/ntfs-ftk-split.E01",
        ))
        .unwrap();

        let mut second = File::open(fixture(
            "tests/test_data/disks/ewf/split/ntfs-ftk-split.E02",
        ))
        .unwrap();

        assert_eq!(read_header(&mut first).unwrap().segment_number, 1);
        assert_eq!(read_header(&mut second).unwrap().segment_number, 2);
    }

    #[test]
    fn test_parse_header_truncated() {
        let err = parse_header(b"EVF").unwrap_err();
        assert!(volume_reason::<EwfHeader>(Err(err)).contains("truncated"));
    }

    #[test]
    fn test_parse_header_rejects_raw_ntfs() {
        let mut data = vec![0_u8; 13];
        data[3..11].copy_from_slice(b"NTFS    ");
        let err = parse_header(&data).unwrap_err();
        assert!(volume_reason::<EwfHeader>(Err(err)).contains("signature"));
    }

    #[test]
    fn test_parse_header_rejects_encrypted() {
        let mut data = b"ADCRYPT\x00".to_vec();
        data.resize(13, 0);

        let err = parse_header(&data).unwrap_err();
        assert!(volume_reason::<EwfHeader>(Err(err)).contains("Encrypted"));
    }

    #[test]
    fn test_parse_header_rejects_l01() {
        let mut data = b"LVF\x09\x0d\x0a\xff\x00".to_vec();
        data.extend_from_slice(&[0x01, 0x01, 0x00, 0x00, 0x00]);

        let err = parse_header(&data).unwrap_err();
        assert!(volume_reason::<EwfHeader>(Err(err)).contains("L01"));
    }

    #[test]
    fn test_parse_header_rejects_ewf2() {
        let mut data = b"EVF2\x0d\x0a\x81\x00".to_vec();
        data.resize(13, 0);
        let err = parse_header(&data).unwrap_err();
        assert!(volume_reason::<EwfHeader>(Err(err)).contains("version 2"));
    }

    #[test]
    fn test_parse_header_rejects_segment_zero() {
        let err = parse_header(&ewf_header(0)).unwrap_err();
        assert!(volume_reason::<EwfHeader>(Err(err)).contains("segment number"));
    }
}
