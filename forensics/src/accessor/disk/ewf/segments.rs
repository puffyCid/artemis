use crate::accessor::{
    disk::ewf::{
        header::read_header,
        section::{EwfSection, EwfSectionKind, read_sections},
    },
    error::{AccessorError, AccessorResult},
};
use std::{
    fs::File,
    path::{Path, PathBuf},
};

/// Single segment file associated with an EWF disk image
///
/// Ex: image.E01
#[derive(Debug)]
pub(super) struct EwfSegment {
    /// Path to the segment file
    pub(super) path: PathBuf,
    /// Segment from the parsed header
    pub(super) number: u16,
    /// Section descriptors in the segment
    pub(super) sections: Vec<EwfSection>,
}

pub(super) fn discover_segments(first_path: &Path) -> AccessorResult<Vec<EwfSegment>> {
    let first_extension = segment_extension(first_path)?;
    check_first_extension(&first_extension)?;

    let mut segments = Vec::new();
    let mut number: u16 = 1;
    let max_segments = 14971;
    loop {
        if number > max_segments {
            return Err(AccessorError::volume(
                "EWF segment set exceeds the supported filename range",
            ));
        }

        let path = if number == 1 {
            first_path.to_path_buf()
        } else {
            segment_path(first_path, &first_extension, number)?
        };

        let segment = read_segment(&path, number)?;
        let end_kind = segment.sections.last().map(|section| section.kind.clone());
        segments.push(segment);

        match end_kind {
            Some(EwfSectionKind::Done) => break,
            Some(EwfSectionKind::Next) => {
                number = number
                    .checked_add(1)
                    .ok_or_else(|| AccessorError::volume("EWF segment number overflow"))?;
            }
            _ => {
                return Err(AccessorError::volume(format!(
                    "EWF segment {} ended without a next or done section",
                    path.display()
                )));
            }
        }
    }

    Ok(segments)
}

/// Open and parse the provided segment file header and section descriptor
fn read_segment(path: &Path, expected_number: u16) -> AccessorResult<EwfSegment> {
    let mut file = File::open(path).map_err(|err| AccessorError::io_path(path, err))?;
    let header = read_header(&mut file)?;

    if expected_number == 1 {
        header.check_first_segment()?;
    }

    if header.segment_number != expected_number {
        return Err(AccessorError::volume(format!(
            "EWF segment {} has segment number {}. Wanted {expected_number}",
            path.display(),
            header.segment_number
        )));
    }

    let sections = read_sections(&mut file)?;
    if sections.is_empty() {
        return Err(AccessorError::volume(format!(
            "EWF segment {} contains no sections",
            path.display()
        )));
    }

    Ok(EwfSegment {
        path: path.to_path_buf(),
        number: header.segment_number,
        sections,
    })
}

/// Return the segment file extension
fn segment_extension(path: &Path) -> AccessorResult<String> {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_string)
        .ok_or_else(|| {
            AccessorError::volume(format!(
                "EWF path {} has no segment extension",
                path.display()
            ))
        })
}

/// Validate the extension is associated with the first segment
fn check_first_extension(extension: &str) -> AccessorResult<()> {
    if !extension.eq_ignore_ascii_case("E01") {
        return Err(AccessorError::volume(format!(
            "EWF source must be the first segment with extension .E01, found .{extension}"
        )));
    }

    Ok(())
}

/// Return the path for the next expected segment file
///
/// Ex: image.E01 will point to image.E02
fn segment_path(
    segment_path: &Path,
    segment_extension: &str,
    segment_number: u16,
) -> AccessorResult<PathBuf> {
    let extension = extension_for_segment(segment_extension, segment_number)?;
    Ok(segment_path.with_extension(extension))
}

/// Return the EWF extension for the provided segment number
///
/// Segments 1 to 99 are regular numbers.
/// Then letters are used. Ex: `.EAA`
fn extension_for_segment(extension: &str, segment_number: u16) -> AccessorResult<String> {
    let max_segments = 14971;
    if segment_number == 0 || segment_number > max_segments {
        return Err(AccessorError::volume(format!(
            "EWF segment number {segment_number} is outside the supported range"
        )));
    }

    let bytes = extension.as_bytes();
    if bytes.len() != 3 || (bytes[0] != b'E' && bytes[0] != b'e') {
        return Err(AccessorError::volume(format!(
            "Invalid EWF segment extension .{extension}"
        )));
    }

    // Usually its `E` but support lowercase too
    let lowercase = bytes[0] == b'e';
    // Everything below 99 is a regular number
    if segment_number <= 99 {
        let prefix = if lowercase { 'e' } else { 'E' };
        return Ok(format!("{prefix}{segment_number:02}"));
    }

    // Now we need to use letters
    let letter_base = if lowercase { b'a' } else { b'A' };
    let last_letter = if lowercase { b'z' } else { b'Z' };
    let mut remainder = u32::from(segment_number) - 100;

    let letters_per_first = 26 * 26;
    let first_offset = remainder / letters_per_first;
    remainder %= letters_per_first;

    // The first letter may not always be `E`
    // If the disk image is heavily split
    // The segments may reach .FAA, .FAB, ..., .ZZZ
    // https://github.com/libyal/libewf/blob/main/documentation/Expert%20Witness%20Compression%20Format%20(EWF).asciidoc#222-ewf-e01
    let first = bytes[0]
        .checked_add(first_offset as u8)
        .filter(|letter| *letter <= last_letter)
        .ok_or_else(|| {
            AccessorError::volume(format!(
                "EWF segment number {segment_number} is outside the supported range"
            ))
        })?;

    let second = letter_base + (remainder / 26) as u8;
    let third = letter_base + (remainder % 26) as u8;

    Ok(format!(
        "{}{}{}",
        first as char, second as char, third as char
    ))
}

#[cfg(test)]
mod tests {
    use super::{discover_segments, extension_for_segment};
    use crate::{
        accessor::{disk::ewf::section::EwfSectionKind, error::AccessorError},
        utils::checksum::adler32_check,
    };
    use std::{
        fs::{File, create_dir, create_dir_all, remove_dir_all},
        io::Write,
        path::{Path, PathBuf},
        time::{SystemTime, UNIX_EPOCH},
    };

    fn fixture(relative: &str) -> PathBuf {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push(relative);
        path
    }

    fn descriptor(kind: &str, next_offset: u64, size: u64) -> Vec<u8> {
        let mut data = vec![0_u8; 76];
        data[..kind.len()].copy_from_slice(kind.as_bytes());
        data[16..24].copy_from_slice(&next_offset.to_le_bytes());
        data[24..32].copy_from_slice(&size.to_le_bytes());

        let checksum = adler32_check(&data[..72]);
        data[72..76].copy_from_slice(&checksum.to_le_bytes());
        data
    }

    fn segment_bytes(number: u16, end: &str) -> Vec<u8> {
        let mut data = b"EVF\x09\x0d\x0a\xff\x00".to_vec();
        data.push(0x01);
        data.extend_from_slice(&number.to_le_bytes());
        data.extend_from_slice(&0_u16.to_le_bytes());
        data.extend_from_slice(&descriptor("header", 89, 76));
        data.extend_from_slice(&descriptor(end, 89, 76));
        data
    }

    fn temp_dir(label: &str) -> PathBuf {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push("tmp");
        path.push(label);
        create_dir_all(&path).unwrap();
        path
    }

    fn write_segment(dir: &Path, name: &str, number: u16, end: &str) -> PathBuf {
        let path = dir.join(name);
        let mut file = File::create(&path).unwrap();
        file.write_all(&segment_bytes(number, end)).unwrap();
        path
    }

    fn volume_reason<T>(result: Result<T, AccessorError>) -> String {
        match result {
            Err(AccessorError::Volume { reason }) => reason,
            Err(err) => panic!("expected a volume error, got {err}"),
            Ok(_) => panic!("expected a volume error"),
        }
    }

    #[test]
    fn test_extension_for_segment() {
        assert_eq!(extension_for_segment("E01", 1).unwrap(), "E01");
        assert_eq!(extension_for_segment("E01", 2).unwrap(), "E02");
        assert_eq!(extension_for_segment("E01", 99).unwrap(), "E99");
        assert_eq!(extension_for_segment("E01", 100).unwrap(), "EAA");

        assert_eq!(extension_for_segment("E01", 101).unwrap(), "EAB");
        assert_eq!(extension_for_segment("E01", 775).unwrap(), "EZZ");
        assert_eq!(extension_for_segment("E01", 776).unwrap(), "FAA");
        assert_eq!(extension_for_segment("e01", 100).unwrap(), "eaa");
    }

    #[test]
    fn test_discover_single_segment() {
        let path = fixture("tests/test_data/disks/ewf/test.E01");
        let segments = discover_segments(&path).unwrap();

        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].number, 1);
        assert_eq!(
            segments[0].sections.last().unwrap().kind,
            EwfSectionKind::Done
        );
    }

    #[test]
    fn test_discover_ftk_split_segments() {
        let path = fixture("tests/test_data/disks/ewf/split/ntfs-ftk-split.E01");
        let segments = discover_segments(&path).unwrap();

        assert_eq!(segments.len(), 5);
        for (index, segment) in segments.iter().enumerate() {
            assert_eq!(segment.number, (index + 1) as u16);
        }

        assert_eq!(
            segments[0].sections.last().unwrap().kind,
            EwfSectionKind::Next
        );

        assert_eq!(
            segments[3].sections.last().unwrap().kind,
            EwfSectionKind::Next
        );
        assert_eq!(
            segments[4].sections.last().unwrap().kind,
            EwfSectionKind::Done
        );
    }

    #[test]
    fn test_discover_rejects_later_segment_path() {
        let path = fixture("tests/test_data/disks/ewf/split/ntfs-ftk-split.E02");
        let err = discover_segments(&path).unwrap_err();
        assert!(volume_reason::<Vec<super::EwfSegment>>(Err(err)).contains("E01"));
    }

    #[test]
    fn test_discover_rejects_missing_segment() {
        let dir = temp_dir("missing");
        let first = write_segment(&dir, "image.E01", 1, "next");

        let err = discover_segments(&first).unwrap_err();

        assert!(
            matches!(err, AccessorError::Io { path, ..} if path.clone().is_some_and(|v| v.display().to_string().contains("image.E02")))
        );
    }

    #[test]
    fn test_discover_rejects_segment_number_mismatch() {
        let dir = temp_dir("mismatch");
        let first = write_segment(&dir, "image.E01", 1, "next");
        write_segment(&dir, "image.E02", 4, "done");

        let err = discover_segments(&first).unwrap_err();

        assert!(volume_reason::<Vec<super::EwfSegment>>(Err(err)).contains("segment number"));
    }
}
