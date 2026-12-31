use crate::accessor::{
    disk::ewf::{
        section::{EwfSection, EwfSectionKind},
        segments::EwfSegment,
        table::{EwfTable, read_table, read_table_header},
        volume::EwfVolume,
    },
    error::{AccessorError, AccessorResult},
};
use std::{
    fs::File,
    io::{Read, Seek},
};
use tracing::{debug, warn};

/// Parsed EWF table section entry values. Points to guest data chunks
///
/// Each EWF table entry points to a data chunk
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ChunkRun {
    /// Index in the segment list
    pub(super) segment: usize,
    /// Guest chunk number for the first table entry
    pub(super) first_chunk: u64,
    /// Number of entries in the table
    pub(super) chunk_count: u32,
    /// Table section to load entries
    table: EwfSection,
    /// Optional table2 section to use if the primary table is corrupt
    backup: Option<EwfSection>,
    /// Start of the chunk data in the sectors section
    pub(super) data_start: u64,
    /// End of the chunk data in the sectors section
    pub(super) data_end: u64,
}

/// Location of one chunk
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ChunkLocation {
    /// Index in the segment list
    pub(super) segment: usize,
    /// Offset to the chunk data from the start of the file
    pub(super) offset: u64,
    /// Bytes stored in the segment file
    pub(super) stored_size: u64,
    /// Bytes of guest data after decompressing the data
    pub(super) guest_size: u64,
    /// Chunk size from the volume
    pub(super) chunk_size: u64,
    /// If the chunk is compressed with zlib
    pub(super) compressed: bool,
}

/// Map guest data to EWF table sections across all segment files
///
/// Currently we do not read all EWF tables into memory
#[derive(Debug)]
pub(super) struct EwfChunkMap {
    /// Array of `ChunkRun`
    runs: Vec<ChunkRun>,
    /// Total number of chunks
    chunk_count: u64,
    /// Total size of one chunk
    chunk_size: u64,
    /// Total size of the disk image
    image_size: u64,
}

impl EwfChunkMap {
    /// Return the `EwfChunkMap`
    pub(super) fn new(segments: &[EwfSegment], volume: &EwfVolume) -> AccessorResult<Self> {
        let mut runs = Vec::new();
        let mut next_chunk = 0;

        for (index, segment) in segments.iter().enumerate() {
            let mut file = File::open(&segment.path)
                .map_err(|err| AccessorError::io_path(&segment.path, err))?;

            let segment_runs = segment_runs(&mut file, index, &segment.sections, next_chunk)?;
            if let Some(last) = segment_runs.last() {
                next_chunk = last.first_chunk + last.chunk_count as u64;
            }

            runs.extend(segment_runs);
        }

        if runs.is_empty() {
            return Err(AccessorError::volume("EWF image has no chunk tables"));
        }

        let chunk_count = volume.chunk_count as u64;
        debug!(
            "Chunk map: {} segments, {} runs, {next_chunk} chunks in tables, {chunk_count} chunks in volume",
            segments.len(),
            runs.len()
        );

        if next_chunk != chunk_count {
            return Err(AccessorError::volume(format!(
                "EWF tables describe {next_chunk} chunks but the volume has {chunk_count}"
            )));
        }

        Ok(EwfChunkMap {
            runs,
            chunk_count,
            chunk_size: volume.chunk_size()?,
            image_size: volume.image_size()?,
        })
    }

    /// Return the size of one chunk
    pub(super) fn chunk_size(&self) -> u64 {
        self.chunk_size
    }

    /// Return the size of the disk image
    pub(super) fn image_size(&self) -> u64 {
        self.image_size
    }

    /// Return the chunk run index that contains the guest data (chunk)
    pub(super) fn run_index(&self, chunk: u64) -> AccessorResult<usize> {
        if chunk >= self.chunk_count {
            return Err(AccessorError::volume(format!(
                "EWF chunk {chunk} is past the end of the image"
            )));
        }

        Ok(self
            .runs
            .partition_point(|run| run.first_chunk + run.chunk_count as u64 <= chunk))
    }

    /// Return the `ChunkRun` from provided index entry
    pub(super) fn run(&self, run_index: usize) -> AccessorResult<&ChunkRun> {
        self.runs
            .get(run_index)
            .ok_or_else(|| AccessorError::volume(format!("EWF chunk run {run_index} is missing")))
    }

    /// Load the EWF table associated with the chunk run
    ///
    /// The reader needs to be associated with the correct segment file!
    pub(super) fn load_table<R: Read + Seek>(
        &self,
        reader: &mut R,
        run_index: usize,
    ) -> AccessorResult<EwfTable> {
        let run = self.run(run_index)?;
        let table = read_table(reader, &run.table, run.backup.as_ref())?;

        if table.entries.len() != run.chunk_count as usize {
            return Err(AccessorError::volume(format!(
                "EWF table has {} entries. Wanted {}",
                table.entries.len(),
                run.chunk_count
            )));
        }

        Ok(table)
    }

    /// Locate guest data from provided EWF table
    pub(super) fn locate(
        &self,
        chunk: u64,
        run_index: usize,
        table: &EwfTable,
    ) -> AccessorResult<ChunkLocation> {
        let run = self.run(run_index)?;
        let index = chunk
            .checked_sub(run.first_chunk)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| AccessorError::volume(format!("EWF chunk {chunk} is not in run")))?;

        let entry = table
            .entries
            .get(index)
            .ok_or_else(|| AccessorError::volume(format!("EWF chunk {chunk} is not in table")))?;

        let end = table
            .entries
            .get(index + 1)
            .map_or(run.data_end, |next| next.offset);

        if entry.offset < run.data_start || end > run.data_end || end <= entry.offset {
            return Err(AccessorError::volume(format!(
                "EWF chunk {chunk} at offset {}..{end} is outside the sectors section {}..{}",
                entry.offset, run.data_start, run.data_end
            )));
        }

        // The last chunk may not hold the exact amount of `chunk_size`
        // Chunks start at 0
        // A 2 chunk count for a 40 byte guest OS
        // Each chunk is 32 bytes
        // The last chunk the guest data is only 8 bytes
        let guest_size = if chunk + 1 == self.chunk_count {
            self.image_size - chunk * self.chunk_size
        } else {
            self.chunk_size
        };

        Ok(ChunkLocation {
            segment: run.segment,
            offset: entry.offset,
            stored_size: end - entry.offset,
            guest_size,
            chunk_size: self.chunk_size,
            compressed: entry.compressed,
        })
    }
}

/// Read the EWF table headers in the sections from one segment file
fn segment_runs<R: Read + Seek>(
    reader: &mut R,
    segment: usize,
    sections: &[EwfSection],
    first_chunk: u64,
) -> AccessorResult<Vec<ChunkRun>> {
    let mut runs = Vec::new();
    let mut next_chunk = first_chunk;

    for (index, section) in sections.iter().enumerate() {
        if section.kind != EwfSectionKind::Table {
            continue;
        }

        // Find the sectors section from the segment file
        // Should appear prior to the table section
        // We search backwards looking for Table and Table2
        // The sector section should appear before the table sections
        let sectors = sections[..index]
            .iter()
            .rev()
            .take_while(|previous| {
                previous.kind != EwfSectionKind::Table && previous.kind != EwfSectionKind::Table2
            })
            .find(|previous| previous.kind == EwfSectionKind::Sectors)
            .ok_or_else(|| {
                AccessorError::volume("EWF table without a sectors section is not supported")
            })?;

        let backup = sections
            .get(index + 1)
            .filter(|next| next.kind == EwfSectionKind::Table2)
            .cloned();

        let header = match read_table_header(reader, section) {
            Ok(result) => result,
            Err(err) => {
                let Some(table2) = &backup else {
                    return Err(err);
                };
                warn!(
                    "Could not read EWF Table header at offset {}: {err}. Trying table2 backup",
                    section.offset
                );
                read_table_header(reader, table2)?
            }
        };

        let data_start = sectors.body_offset()?;
        let data_end = data_start
            .checked_add(sectors.body_length()?)
            .ok_or_else(|| AccessorError::volume("EWF sectors section size overflow"))?;

        debug!(
            "Run in segment {} starts at chunk {next_chunk} with {} chunks. Table offset: {}. Base offset: {}. Sectors range: {data_start}..{data_end}. Backup table: {}",
            segment + 1,
            header.entry_count,
            section.offset,
            header.base_offset,
            backup.is_some()
        );

        runs.push(ChunkRun {
            segment,
            first_chunk: next_chunk,
            chunk_count: header.entry_count,
            table: section.clone(),
            backup,
            data_start,
            data_end,
        });

        next_chunk = next_chunk
            .checked_add(u64::from(header.entry_count))
            .ok_or_else(|| AccessorError::volume("EWF chunk count overflow"))?;
    }

    Ok(runs)
}

#[cfg(test)]
mod tests {
    use super::{ChunkLocation, EwfChunkMap, segment_runs};
    use crate::accessor::{
        disk::ewf::{
            section::{EwfSection, EwfSectionKind},
            segments::{EwfSegment, discover_segments},
            volume::read_volume,
        },
        error::AccessorError,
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

    fn open(relative: &str) -> (Vec<EwfSegment>, EwfChunkMap) {
        let segments = discover_segments(&fixture(relative)).unwrap();
        let volume = read_volume(&segments).unwrap();
        let map = EwfChunkMap::new(&segments, &volume).unwrap();
        (segments, map)
    }

    fn locate(segments: &[EwfSegment], map: &EwfChunkMap, chunk: u64) -> ChunkLocation {
        let run_index = map.run_index(chunk).unwrap();
        let run = map.run(run_index).unwrap();

        let mut file = File::open(&segments[run.segment].path).unwrap();
        let table = map.load_table(&mut file, run_index).unwrap();
        map.locate(chunk, run_index, &table).unwrap()
    }

    #[test]
    fn test_build_ewfacquire_map() {
        let (_, map) = open("tests/test_data/disks/ewf/test.E01");

        assert_eq!(map.runs.len(), 1);
        let run = map.run(0).unwrap();

        assert_eq!(run.segment, 0);
        assert_eq!(run.first_chunk, 0);
        assert_eq!(run.chunk_count, 30518);
        assert_eq!(run.data_start, 2092);
        assert_eq!(run.data_end, 37867499);
    }

    #[test]
    fn test_locate_ewfacquire_chunks() {
        let (segments, map) = open("tests/test_data/disks/ewf/test.E01");

        assert_eq!(
            locate(&segments, &map, 0),
            ChunkLocation {
                segment: 0,
                offset: 2092,
                stored_size: 219,
                guest_size: 32768,
                chunk_size: 32768,
                compressed: true,
            }
        );

        let raw = locate(&segments, &map, 4391);
        assert!(!raw.compressed);
        assert_eq!(raw.stored_size, 32772);

        assert_eq!(
            locate(&segments, &map, 30517),
            ChunkLocation {
                segment: 0,
                offset: 37867308,
                stored_size: 191,
                guest_size: 18944,
                chunk_size: 32768,
                compressed: true,
            }
        );
    }

    #[test]
    fn test_build_ftk_split_map() {
        let (_, map) = open("tests/test_data/disks/ewf/split/ntfs-ftk-split.E01");

        let first_chunks: Vec<u64> = map.runs.iter().map(|run| run.first_chunk).collect();
        assert_eq!(first_chunks, vec![0, 58, 116, 174, 232]);
        assert_eq!(map.run_index(57).unwrap(), 0);
        assert_eq!(map.run_index(58).unwrap(), 1);
        assert_eq!(map.run_index(244).unwrap(), 4);
    }

    #[test]
    fn test_locate_ftk_split_chunks() {
        let (segments, map) = open("tests/test_data/disks/ewf/split/ntfs-ftk-split.E01");

        assert_eq!(
            locate(&segments, &map, 58),
            ChunkLocation {
                segment: 1,
                offset: 1217,
                stored_size: 32772,
                guest_size: 32768,
                chunk_size: 32768,
                compressed: false,
            }
        );

        assert_eq!(
            locate(&segments, &map, 244),
            ChunkLocation {
                segment: 4,
                offset: 1217 + 12 * 32772,
                stored_size: 4612,
                guest_size: 4608,
                chunk_size: 32768,
                compressed: false,
            }
        );
    }

    #[test]
    fn test_run_index_past_end() {
        let (_, map) = open("tests/test_data/disks/ewf/split/ntfs-ftk-split.E01");

        let err = map.run_index(245).unwrap_err();
        assert!(volume_reason::<usize>(Err(err)).contains("past the end"));
    }

    #[test]
    fn test_build_rejects_chunk_count_mismatch() {
        let segments = discover_segments(&fixture("tests/test_data/disks/ewf/test.E01")).unwrap();
        let mut volume = read_volume(&segments).unwrap();
        volume.chunk_count += 1;

        let err = EwfChunkMap::new(&segments, &volume).unwrap_err();
        assert!(volume_reason::<EwfChunkMap>(Err(err)).contains("volume has 30519"));
    }

    #[test]
    fn test_locate_rejects_entry_outside_sectors() {
        let (segments, map) = open("tests/test_data/disks/ewf/split/ntfs-ftk-split.E01");
        let mut file = File::open(&segments[0].path).unwrap();
        let mut table = map.load_table(&mut file, 0).unwrap();
        table.entries[57].offset = map.run(0).unwrap().data_end + 10;

        let err = map.locate(57, 0, &table).unwrap_err();
        assert!(volume_reason::<ChunkLocation>(Err(err)).contains("outside the sectors"));
    }

    #[test]
    fn test_segment_runs_rejects_table_without_sectors() {
        let table = EwfSection {
            kind: EwfSectionKind::Table,
            offset: 13,
            size: 176,
            next_offset: 189,
        };
        let mut reader = Cursor::new(vec![0_u8; 189]);

        let err = segment_runs(&mut reader, 0, &[table], 0).unwrap_err();
        assert!(volume_reason::<Vec<super::ChunkRun>>(Err(err)).contains("sectors"));
    }
}
