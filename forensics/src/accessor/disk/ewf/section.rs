use tracing::debug;

use crate::{
    accessor::{
        disk::{ewf::checksum::ewf_adler32, inspect::read_at},
        error::{AccessorError, AccessorResult},
    },
    utils::{
        nom_helper::{nom_take, nom_u32, nom_u64},
        strings::extract_utf8_string,
    },
};
use std::io::{Read, Seek, SeekFrom};

/// Known EWF Section types
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum EwfSectionKind {
    /// Imaging tool info
    Header,
    /// Additional imaging tool info
    Header2,
    /// Image geometry
    Volume,
    /// Backup of the `Volume` section
    Data,
    /// Guest data
    Sectors,
    /// Chunk offset table
    Table,
    /// Second chunk offset table
    Table2,
    /// MD5 hash
    Hash,
    /// MD5 and SHA1 hashes
    Digest,
    /// Read error ranges
    Error2,
    /// End of segment that continues in the next file
    Next,
    /// End of the final segment
    Done,
    /// Unknown section type
    Other(String),
}

impl EwfSectionKind {
    /// Check if parsed section is last section in segment
    pub(super) fn is_end(&self) -> bool {
        matches!(self, EwfSectionKind::Next | EwfSectionKind::Done)
    }
}

/// Section descriptor from a segment file
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct EwfSection {
    /// Section type
    pub(super) kind: EwfSectionKind,
    /// Offset of this section descriptor from start of segment file
    pub(super) offset: u64,
    /// Section size in bytes. Includes the parsed section descriptor
    pub(super) size: u64,
    /// Offset to the next section from the start of the segment file
    pub(super) next_offset: u64,
}

impl EwfSection {
    /// Return the offset to the section data that follows the descriptor
    pub(super) fn body_offset(&self) -> AccessorResult<u64> {
        let descriptor_length = 76;
        self.offset
            .checked_add(descriptor_length)
            .ok_or_else(|| AccessorError::volume("EWF section offset overflow"))
    }

    /// Return the size of the section data. Excludes the descriptor
    pub(super) fn body_length(&self) -> AccessorResult<u64> {
        let descriptor_length = 76;
        let body_length = if self.size == 0 {
            self.next_offset
                .checked_sub(self.offset)
                .and_then(|span| span.checked_sub(descriptor_length))
        } else {
            self.size.checked_sub(descriptor_length)
        };

        body_length.ok_or_else(|| {
            AccessorError::volume(format!("EWF {:?} section size is invalid", self.kind))
        })
    }
}

/// Read and walk all sections in a segment file
pub(super) fn read_sections<R: Read + Seek>(reader: &mut R) -> AccessorResult<Vec<EwfSection>> {
    let file_length = reader.seek(SeekFrom::End(0)).map_err(|err| {
        AccessorError::volume(format!("Failed to determine EWF segment length: {err}"))
    })?;

    let mut sections = Vec::new();
    let mut offset: u64 = 13;
    let descriptor_length = 76;

    // The larger the disk image the more sections there are
    // ~680 GB disk image is ~4096 sections
    // Max limit of 1 million should be plenty
    let max_sections = 1000000;
    loop {
        if sections.len() >= max_sections {
            return Err(AccessorError::volume(
                "EWF segment contains too many sections",
            ));
        }

        let descriptor_end = offset
            .checked_add(descriptor_length)
            .ok_or_else(|| AccessorError::volume("EWF section offset overflow"))?;

        if descriptor_end > file_length {
            return Err(AccessorError::volume(
                "EWF segment is missing a next or done section",
            ));
        }

        let data = read_at(reader, offset, descriptor_length as usize)?;
        let section = parse_section(&data, offset)?;
        debug!(
            "Got EWF section {:?} of offset {} with size {} and next offset {}",
            section.kind, section.offset, section.size, section.next_offset
        );

        check_section_bounds(&section, file_length)?;

        let end = section.kind.is_end();
        let next_offset = section.next_offset;
        sections.push(section);

        if end {
            break;
        }

        offset = next_offset;
    }

    Ok(sections)
}

/// Parse the section descriptor data
fn parse_section(data: &[u8], offset: u64) -> AccessorResult<EwfSection> {
    let (input, type_bytes) = nom_take(data, 16_u8, "EWF section type is truncated")?;
    let (input, next_offset) = nom_u64(input, "EWF section next offset is truncated")?;
    let (input, size) = nom_u64(input, "EWF section size is truncated")?;
    let (input, _padding) = nom_take(input, 40_u8, "EWF section padding is truncated")?;
    let (_, checksum) = nom_u32(input, "EWF section checksum is truncated")?;

    // Safe since we nom 76 bytes above
    ewf_adler32("EWF section descriptor", &data[..72], checksum);

    Ok(EwfSection {
        kind: section_kind(type_bytes)?,
        offset,
        size,
        next_offset,
    })
}

/// Validate the parsed section stays within the segment and points to the next section
fn check_section_bounds(section: &EwfSection, file_length: u64) -> AccessorResult<()> {
    let descriptor_size = 76;
    let descriptor_end = section
        .offset
        .checked_add(descriptor_size)
        .ok_or_else(|| AccessorError::volume("EWF section offset overflow"))?;

    if section.size != 0 {
        if section.size < descriptor_size {
            return Err(AccessorError::volume(format!(
                "EWF section size {} is smaller than the descriptor",
                section.size
            )));
        }

        let section_end = section
            .offset
            .checked_add(section.size)
            .ok_or_else(|| AccessorError::volume("EWF section size overflow"))?;

        if section_end > file_length {
            return Err(AccessorError::volume(
                "EWF section extends past the end of the segment",
            ));
        }
    }

    if section.kind.is_end() {
        if section.next_offset != section.offset {
            return Err(AccessorError::volume(
                "EWF next or done section must point to itself",
            ));
        }

        return Ok(());
    }

    // Make sure the next offset does not trigger a recursive loop
    if section.next_offset < descriptor_end {
        return Err(AccessorError::volume("EWF section chain does not advance"));
    }

    if section.size != 0 && section.next_offset != section.offset + section.size {
        return Err(AccessorError::volume(
            "EWF section size does not match the next section offset",
        ));
    }

    Ok(())
}

/// Determine the parsed section type
fn section_kind(bytes: &[u8]) -> AccessorResult<EwfSectionKind> {
    let name = extract_utf8_string(bytes);

    match name.as_str() {
        "header" => Ok(EwfSectionKind::Header),
        "header2" => Ok(EwfSectionKind::Header2),
        // https://github.com/libyal/libewf/blob/main/documentation/Expert%20Witness%20Compression%20Format%20(EWF).asciidoc#36-disk-section
        // disk and volume sections seem to be the same. Though disk section is not mentioned in the EWF spec
        "volume" | "disk" => Ok(EwfSectionKind::Volume),
        "data" => Ok(EwfSectionKind::Data),
        "sectors" => Ok(EwfSectionKind::Sectors),
        "table" => Ok(EwfSectionKind::Table),
        "table2" => Ok(EwfSectionKind::Table2),
        "hash" => Ok(EwfSectionKind::Hash),
        "digest" => Ok(EwfSectionKind::Digest),
        "error2" => Ok(EwfSectionKind::Error2),
        "next" => Ok(EwfSectionKind::Next),
        "done" => Ok(EwfSectionKind::Done),
        "incomplete" => Err(AccessorError::volume("EWF image is incomplete")),
        "ltree" | "ltypes" => Err(AccessorError::volume(
            "EWF-L01 logical images are not supported",
        )),
        _ => Ok(EwfSectionKind::Other(name)),
    }
}

#[cfg(test)]
mod tests {
    use super::{EwfSectionKind, parse_section, read_sections};
    use crate::{accessor::error::AccessorError, utils::checksum::adler32_check};
    use std::{fs::File, io::Cursor, path::PathBuf};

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

    fn segment(sections: &[Vec<u8>]) -> Cursor<Vec<u8>> {
        let mut data = b"EVF\x09\x0d\x0a\xff\x00".to_vec();
        data.extend_from_slice(&[0x01, 0x01, 0x00, 0x00, 0x00]);
        for section in sections {
            data.extend_from_slice(section);
        }

        Cursor::new(data)
    }

    fn kinds(sections: &[super::EwfSection]) -> Vec<EwfSectionKind> {
        sections
            .iter()
            .map(|section| section.kind.clone())
            .collect()
    }

    fn volume_reason<T>(result: Result<T, AccessorError>) -> String {
        match result {
            Err(AccessorError::Volume { reason }) => reason,
            Err(err) => panic!("expected a volume error, got {err}"),
            Ok(_) => panic!("expected a volume error"),
        }
    }

    #[test]
    fn test_read_ewfacquire_sections() {
        let mut file = File::open(fixture("tests/test_data/disks/ewf/test.E01")).unwrap();
        let sections = read_sections(&mut file).unwrap();

        assert_eq!(
            kinds(&sections),
            vec![
                EwfSectionKind::Header2,
                EwfSectionKind::Header2,
                EwfSectionKind::Header,
                EwfSectionKind::Volume,
                EwfSectionKind::Sectors,
                EwfSectionKind::Table,
                EwfSectionKind::Table2,
                EwfSectionKind::Data,
                EwfSectionKind::Hash,
                EwfSectionKind::Done,
            ]
        );

        assert_eq!(sections[0].offset, 13);
        assert_eq!(sections[0].next_offset, 342);
        assert_eq!(sections.last().unwrap().size, 0);
        assert_eq!(sections.last().unwrap().next_offset, 38113091);
    }

    #[test]
    fn test_read_ftk_split_sections() {
        let mut first = File::open(fixture(
            "tests/test_data/disks/ewf/split/ntfs-ftk-split.E01",
        ))
        .unwrap();

        let mut second = File::open(fixture(
            "tests/test_data/disks/ewf/split/ntfs-ftk-split.E02",
        ))
        .unwrap();

        let mut last = File::open(fixture(
            "tests/test_data/disks/ewf/split/ntfs-ftk-split.E05",
        ))
        .unwrap();

        let first_sections = read_sections(&mut first).unwrap();
        let second_sections = read_sections(&mut second).unwrap();
        let last_sections = read_sections(&mut last).unwrap();

        assert_eq!(first_sections.last().unwrap().kind, EwfSectionKind::Next);
        assert_eq!(first_sections.last().unwrap().size, 76);
        assert_eq!(second_sections[0].kind, EwfSectionKind::Data);

        assert_eq!(second_sections.last().unwrap().kind, EwfSectionKind::Next);
        assert_eq!(
            kinds(&last_sections),
            vec![
                EwfSectionKind::Data,
                EwfSectionKind::Sectors,
                EwfSectionKind::Table,
                EwfSectionKind::Table2,
                EwfSectionKind::Digest,
                EwfSectionKind::Hash,
                EwfSectionKind::Done,
            ]
        );

        assert_eq!(last_sections.last().unwrap().size, 76);
        assert!(second_sections.last().unwrap().kind.is_end());
    }

    #[test]
    fn test_parse_section_truncated() {
        let err = parse_section(b"header", 13).unwrap_err();
        assert!(volume_reason::<super::EwfSection>(Err(err)).contains("truncated"));
    }

    #[test]
    fn test_read_sections_checksum_mismatch_continues() {
        let mut header = descriptor("header", 89, 76);
        header[72] ^= 0xff;
        let done = descriptor("done", 89, 0);
        let mut reader = segment(&[header, done]);

        let sections = read_sections(&mut reader).unwrap();
        assert_eq!(
            kinds(&sections),
            vec![EwfSectionKind::Header, EwfSectionKind::Done]
        );
    }

    #[test]
    fn test_read_sections_rejects_loop() {
        let header = descriptor("header", 13, 76);
        let mut reader = segment(&[header]);

        let err = read_sections(&mut reader).unwrap_err();
        assert!(volume_reason::<Vec<super::EwfSection>>(Err(err)).contains("advance"));
    }

    #[test]
    fn test_read_sections_rejects_missing_end() {
        let header = descriptor("header", 89, 76);
        let mut reader = segment(&[header]);

        let err = read_sections(&mut reader).unwrap_err();
        assert!(volume_reason::<Vec<super::EwfSection>>(Err(err)).contains("next or done"));
    }

    #[test]
    fn test_read_sections_allows_long_chain() {
        let count = 5000_u64;
        let mut offset = 13;
        let mut descriptors = Vec::new();

        for _ in 0..count {
            descriptors.push(descriptor("sectors", offset + 76, 76));
            offset += 76;
        }
        descriptors.push(descriptor("done", offset, 0));

        let sections = read_sections(&mut segment(&descriptors)).unwrap();
        assert_eq!(sections.len(), 5001);
        assert_eq!(sections.last().unwrap().kind, EwfSectionKind::Done);
    }
}
