use crate::{
    accessor::{
        disk::{
            ewf::{
                checksum::ewf_adler32,
                section::{EwfSection, EwfSectionKind},
                segments::EwfSegment,
            },
            inspect::read_at,
        },
        error::{AccessorError, AccessorResult},
    },
    utils::nom_helper::{nom_take, nom_u32, nom_u64},
};
use std::{
    fs::File,
    io::{Read, Seek},
};
use tracing::warn;

/// Single entry from the EWF table
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct EwfTableEntry {
    /// Offset to the table entry value from start of the file
    pub(super) offset: u64,
    /// If the entry data is compressed
    pub(super) compressed: bool,
}

/// Parsed EWF table section
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct EwfTable {
    /// Adjustment for the `EwfTableEntry` offset
    pub(super) base_offset: u64,
    /// Array of parsed `EwfTableEntry`
    pub(super) entries: Vec<EwfTableEntry>,
}

/// Parsed EWF table header
struct TableHeader {
    /// Number of table entries
    entry_count: u32,
    /// Adjustment for the `EwfTableEntry` offset
    base_offset: u64,
}

/// Read the EWF table for the segment file
pub(super) fn read_segment_tables(segment: &EwfSegment) -> AccessorResult<Vec<EwfTable>> {
    let mut file =
        File::open(&segment.path).map_err(|err| AccessorError::io_path(&segment.path, err))?;

    read_tables(&mut file, &segment.sections)
}

/// Read the EWF table data
fn read_tables<R: Read + Seek>(
    reader: &mut R,
    sections: &[EwfSection],
) -> AccessorResult<Vec<EwfTable>> {
    let mut tables = Vec::new();
    for (index, section) in sections.iter().enumerate() {
        if section.kind != EwfSectionKind::Table {
            continue;
        }

        let table = match read_table(reader, section) {
            Ok(result) => result,
            Err(err) => {
                let backup_opt = sections
                    .get(index + 1)
                    .filter(|next| next.kind == EwfSectionKind::Table2);
                let Some(backup) = backup_opt else {
                    return Err(err);
                };
                warn!(
                    "Could not read EWF Table section at offset {}: {err}. Trying table2 backup",
                    section.offset
                );
                read_table(reader, backup)?
            }
        };

        tables.push(table)
    }

    Ok(tables)
}

/// Read and parse the EWF table (or table2) section
fn read_table<R: Read + Seek>(reader: &mut R, section: &EwfSection) -> AccessorResult<EwfTable> {
    let header_length = 24;
    let footer_length = 4;

    let body_offset = section.body_offset()?;
    let body_length = section.body_length()?;
    if body_length < header_length {
        return Err(AccessorError::volume("EWF table section is truncated"));
    }

    let header_data = read_at(reader, body_offset, header_length as usize)?;
    let header = parse_table_header(&header_data)?;
    if header.entry_count == 0 {
        return Err(AccessorError::volume(
            "EWF table section contains no entries",
        ));
    }

    let entries_length = header.entry_count as u64 * 4;
    if header_length + entries_length + footer_length > body_length {
        return Err(AccessorError::volume(format!(
            "EWF table entry count {} exceeds the section size",
            header.entry_count
        )));
    }

    let read_length = usize::try_from(entries_length + footer_length)
        .map_err(|_| AccessorError::volume("EWF table size does not fit in usize"))?;

    let data = read_at(reader, body_offset + header_length, read_length)?;
    // Safe to split since the read_length is always at least the size of the footer_length
    let (entries_data, footer) = data.split_at(read_length - footer_length as usize);
    let (_, checksum) = nom_u32(footer, "EWF table footer checksum is truncated")?;

    ewf_adler32("EWF table entries", entries_data, checksum);

    let entries = parse_table_entries(entries_data, header.base_offset)?;

    Ok(EwfTable {
        base_offset: header.base_offset,
        entries,
    })
}

/// Parse the EWF table header
///
/// Tells us how many table entries we have
fn parse_table_header(data: &[u8]) -> AccessorResult<TableHeader> {
    let (input, entry_count) = nom_u32(data, "EWF table entry count is truncated")?;
    let (input, _padding) = nom_take(input, 4_u8, "EWF table header padding is truncated")?;
    // Some imaging tools may include a base offset adjust
    let (input, base_offset) = nom_u64(input, "EWF table base offset is truncated")?;
    let (input, _padding) = nom_take(input, 4_u8, "EWF table header padding is truncated")?;
    let (_, checksum) = nom_u32(input, "EWF table header checksum is truncated")?;

    // Safe since we already nom 24 bytes above
    ewf_adler32("EWF table header", &data[..20], checksum);

    Ok(TableHeader {
        entry_count,
        base_offset,
    })
}

/// Parse each EWF table entry
fn parse_table_entries(data: &[u8], base_offset: u64) -> AccessorResult<Vec<EwfTableEntry>> {
    let compressed_flag = 0x80000000;
    let offset_mask = 0x7fffffff;

    let mut entries = Vec::with_capacity(data.len() / 4);
    let mut previous = None;
    let mut input = data;

    while input.len() >= 4 {
        let (remaining, value) = nom_u32(input, "EWF table entry is truncated")?;
        input = remaining;

        let offset = base_offset
            .checked_add(u64::from(value & offset_mask))
            .ok_or_else(|| AccessorError::volume("EWF table entry offset overflow"))?;

        // Table entries should always be in ascending order.
        if previous.is_some_and(|last| offset <= last) {
            return Err(AccessorError::volume(format!(
                "EWF table entry offset {offset} is not after the previous entry"
            )));
        }

        previous = Some(offset);

        entries.push(EwfTableEntry {
            offset,
            compressed: value & compressed_flag != 0,
        });
    }

    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::{EwfTableEntry, parse_table_entries, read_segment_tables, read_table, read_tables};
    use crate::{
        accessor::{
            disk::ewf::{
                section::{EwfSection, EwfSectionKind},
                segments::discover_segments,
            },
            error::AccessorError,
        },
        utils::checksum::adler32_check,
    };
    use std::{fs::File, io::Cursor, path::PathBuf};

    fn fixture(relative: &str) -> PathBuf {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push(relative);
        path
    }

    fn volume_reason<T>(result: Result<T, AccessorError>) -> String {
        match result {
            Err(AccessorError::Volume { reason }) => reason,
            Err(err) => panic!("expected a volume error, got {err}"),
            Ok(_) => panic!("expected a volume error"),
        }
    }

    fn table_body(base_offset: u64, entries: &[u32]) -> Vec<u8> {
        let mut data = vec![0_u8; 24];
        data[..4].copy_from_slice(&(entries.len() as u32).to_le_bytes());
        data[8..16].copy_from_slice(&base_offset.to_le_bytes());
        let checksum = adler32_check(&data[..20]);
        data[20..24].copy_from_slice(&checksum.to_le_bytes());

        let mut entry_data = Vec::new();
        for entry in entries {
            entry_data.extend_from_slice(&entry.to_le_bytes());
        }
        let checksum = adler32_check(&entry_data);
        data.extend_from_slice(&entry_data);
        data.extend_from_slice(&checksum.to_le_bytes());
        data
    }

    fn table_section(kind: EwfSectionKind, offset: u64, body_length: u64) -> EwfSection {
        EwfSection {
            kind,
            offset,
            size: 76 + body_length,
            next_offset: offset + 76 + body_length,
        }
    }

    /// Lay out table bodies back to back, each with a blank 76 byte descriptor
    fn tables_reader(bodies: &[(EwfSectionKind, Vec<u8>)]) -> (Cursor<Vec<u8>>, Vec<EwfSection>) {
        let mut data = Vec::new();
        let mut sections = Vec::new();
        for (kind, body) in bodies {
            sections.push(table_section(
                kind.clone(),
                data.len() as u64,
                body.len() as u64,
            ));
            data.extend_from_slice(&[0_u8; 76]);
            data.extend_from_slice(body);
        }

        (Cursor::new(data), sections)
    }

    #[test]
    fn test_read_ewfacquire_tables() {
        let segments = discover_segments(&fixture("tests/test_data/disks/ewf/test.E01")).unwrap();
        let tables = read_segment_tables(&segments[0]).unwrap();

        assert_eq!(tables.len(), 1);
        let table = &tables[0];
        assert_eq!(table.base_offset, 2016);
        assert_eq!(table.entries.len(), 30518);
        assert_eq!(
            table.entries[0],
            EwfTableEntry {
                offset: 2092,
                compressed: true
            }
        );
        assert_eq!(table.entries.last().unwrap().offset, 37867308);
        assert_eq!(
            table
                .entries
                .iter()
                .filter(|entry| entry.compressed)
                .count(),
            30135
        );
    }

    #[test]
    fn test_read_ftk_split_tables() {
        let segments = discover_segments(&fixture(
            "tests/test_data/disks/ewf/split/ntfs-ftk-split.E01",
        ))
        .unwrap();

        let mut counts = Vec::new();
        for segment in &segments {
            let tables = read_segment_tables(segment).unwrap();
            assert_eq!(tables.len(), 1);

            assert_eq!(tables[0].base_offset, 0);
            assert!(tables[0].entries.iter().all(|entry| !entry.compressed));
            counts.push(tables[0].entries.len());
        }

        assert_eq!(counts, vec![58, 58, 58, 58, 13]);
        assert_eq!(counts.iter().sum::<usize>(), 245);

        let first = read_segment_tables(&segments[0]).unwrap();
        let second = read_segment_tables(&segments[1]).unwrap();
        assert_eq!(first[0].entries[0].offset, 1783);
        assert_eq!(second[0].entries[0].offset, 1217);
    }

    #[test]
    fn test_table2_matches_table() {
        let segments = discover_segments(&fixture("tests/test_data/disks/ewf/test.E01")).unwrap();
        let mut file = File::open(&segments[0].path).unwrap();

        let find = |kind: EwfSectionKind| {
            segments[0]
                .sections
                .iter()
                .find(|section| section.kind == kind)
                .unwrap()
        };

        let table = read_table(&mut file, find(EwfSectionKind::Table)).unwrap();
        let table2 = read_table(&mut file, find(EwfSectionKind::Table2)).unwrap();
        assert_eq!(table, table2);
    }

    #[test]
    fn test_read_table_checksum_mismatch_continues() {
        let mut body = table_body(0, &[100, 200]);
        body[20] ^= 0xff;
        let last = body.len() - 1;
        body[last] ^= 0xff;
        let (mut reader, sections) = tables_reader(&[(EwfSectionKind::Table, body)]);

        let table = read_table(&mut reader, &sections[0]).unwrap();
        assert_eq!(table.entries.len(), 2);
    }

    #[test]
    fn test_read_table_zero_entries() {
        let (mut reader, sections) = tables_reader(&[(EwfSectionKind::Table, table_body(0, &[]))]);

        let err = read_table(&mut reader, &sections[0]).unwrap_err();
        assert!(volume_reason::<super::EwfTable>(Err(err)).contains("no entries"));
    }

    #[test]
    fn test_read_table_entry_count_exceeds_section() {
        let mut body = table_body(0, &[100, 200]);
        body.truncate(24);
        let (mut reader, sections) = tables_reader(&[(EwfSectionKind::Table, body)]);

        let err = read_table(&mut reader, &sections[0]).unwrap_err();
        assert!(volume_reason::<super::EwfTable>(Err(err)).contains("exceeds"));
    }

    #[test]
    fn test_read_table_truncated() {
        let (mut reader, sections) = tables_reader(&[(EwfSectionKind::Table, vec![0_u8; 10])]);

        let err = read_table(&mut reader, &sections[0]).unwrap_err();
        assert!(volume_reason::<super::EwfTable>(Err(err)).contains("truncated"));
    }

    #[test]
    fn test_parse_table_entries_base_offset() {
        let mut data = Vec::new();
        data.extend_from_slice(&0x8000_004c_u32.to_le_bytes());
        data.extend_from_slice(&0x0000_0127_u32.to_le_bytes());

        let entries = parse_table_entries(&data, 2016).unwrap();
        assert_eq!(
            entries,
            vec![
                EwfTableEntry {
                    offset: 2092,
                    compressed: true
                },
                EwfTableEntry {
                    offset: 2311,
                    compressed: false
                },
            ]
        );
    }

    #[test]
    fn test_parse_table_entries_not_increasing() {
        let mut data = Vec::new();
        data.extend_from_slice(&200_u32.to_le_bytes());
        data.extend_from_slice(&100_u32.to_le_bytes());

        let err = parse_table_entries(&data, 0).unwrap_err();
        assert!(volume_reason::<Vec<EwfTableEntry>>(Err(err)).contains("not after"));
    }

    #[test]
    fn test_read_tables_falls_back_to_table2() {
        let (mut reader, sections) = tables_reader(&[
            (EwfSectionKind::Table, table_body(0, &[])),
            (EwfSectionKind::Table2, table_body(0, &[100, 200])),
        ]);

        let tables = read_tables(&mut reader, &sections).unwrap();
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].entries[1].offset, 200);
    }

    #[test]
    fn test_read_tables_without_table2_errors() {
        let (mut reader, sections) = tables_reader(&[(EwfSectionKind::Table, table_body(0, &[]))]);

        let err = read_tables(&mut reader, &sections).unwrap_err();
        assert!(volume_reason::<Vec<super::EwfTable>>(Err(err)).contains("no entries"));
    }
}
