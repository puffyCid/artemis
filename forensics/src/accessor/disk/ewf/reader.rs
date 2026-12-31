use crate::accessor::{
    disk::ewf::{
        chunk::read_chunk,
        info::{EwfImageMetadata, read_info},
        map::{ChunkLocation, EwfChunkMap},
        segments::{EwfSegment, discover_segments},
        table::EwfTable,
        volume::{EwfVolume, read_volume},
    },
    error::{AccessorError, AccessorResult},
};
use std::{
    cmp::min,
    collections::VecDeque,
    fs::{self, File},
    io::{self, ErrorKind, Read, Seek, SeekFrom},
    path::Path,
};
use tracing::{debug, info, warn};

/// Reader for the guest disk inside an EWF disk image
#[derive(Debug)]
pub(crate) struct EwfReader {
    /// Segment files that make up the EWF image
    segments: Vec<EwfSegment>,
    /// Volume info for the guest disk
    volume: EwfVolume,
    /// Map guest chunks to segment files
    map: EwfChunkMap,
    /// Offset of the guest disk
    position: u64,
    /// Currently opened segment file
    segment: Option<(usize, File)>,
    /// Cached EWF table entries
    tables: TableCache,
    /// Last decoded chunk
    chunk: Option<DecodedChunk>,
    /// Combined size of all EWF files
    file_size: u64,
    /// Logical sector size from the EWF volume section
    sector_size: u64,
}

/// Decoded guest bytes for one chunk
#[derive(Debug)]
struct DecodedChunk {
    /// Guest chunk number
    chunk: u64,
    /// Decoded bytes
    bytes: Vec<u8>,
}

/// Cache of the loaded EWF tables
///
/// Oldest entries are evicted
#[derive(Debug)]
struct TableCache {
    /// Array of EWF table entries
    ///
    /// Oldest entry is evicted
    tables: VecDeque<(usize, EwfTable)>,
    /// Max number of tables to retain
    capacity: usize,
}

impl TableCache {
    /// Create a new `TableCache` instance
    fn new() -> Self {
        let capacity = 4;
        Self {
            tables: VecDeque::new(),
            capacity,
        }
    }

    /// Return a cached EWF table
    fn get(&mut self, run_index: usize) -> Option<&EwfTable> {
        let position = self
            .tables
            .iter()
            .position(|(index, _)| *index == run_index)?;

        let table = self.tables.remove(position)?;
        self.tables.push_back(table);

        self.tables.back().map(|(_, table)| table)
    }

    /// Cache an EWF table
    fn insert(&mut self, run_index: usize, table: EwfTable) {
        if self.tables.len() >= self.capacity {
            self.tables.pop_front();
        }

        self.tables.push_back((run_index, table));
    }
}

impl EwfReader {
    /// Return an `EwfReader` for an EWF disk image
    ///
    /// Can be used to read guest data inside the disk image
    pub(super) fn open(first_path: &Path) -> AccessorResult<Self> {
        let segments = discover_segments(first_path)?;
        let volume = read_volume(&segments)?;
        let map = EwfChunkMap::new(&segments, &volume)?;
        let file_size = segment_file_size(&segments)?;

        info!(
            "Opened image '{}' with {} segments. Guest size {}. File size: {file_size}. Chunk size: {}. Sector size: {}",
            first_path.display(),
            segments.len(),
            map.image_size(),
            map.chunk_size(),
            volume.bytes_per_sector
        );

        Ok(Self {
            segments,
            map,
            position: 0,
            segment: None,
            tables: TableCache::new(),
            chunk: None,
            file_size,
            sector_size: volume.bytes_per_sector as u64,
            volume,
        })
    }

    /// Size of the guest disk in bytes
    pub(super) fn image_size(&self) -> u64 {
        self.map.image_size()
    }

    /// Return metadata about the EWF disk image
    pub(super) fn image_metadata(&self) -> AccessorResult<EwfImageMetadata> {
        read_info(&self.segments, &self.volume)
    }

    /// Current position of the `EwfReader` for the guest data
    pub(super) fn position(&self) -> u64 {
        self.position
    }

    /// Combined size of all EWF files
    pub(super) fn file_size(&self) -> u64 {
        self.file_size
    }

    /// Logical sector size of the guest disk
    pub(crate) fn logical_sector_size(&self) -> u64 {
        self.sector_size
    }

    /// Read bytes from the EWF disk image guest
    fn read_guest(&mut self, buf: &mut [u8]) -> AccessorResult<usize> {
        let image_size = self.image_size();
        if buf.is_empty() || self.position >= image_size {
            return Ok(0);
        }

        let remaining = image_size - self.position;
        // Number of bytes to read from disk image guest
        let required = match usize::try_from(remaining) {
            Ok(result) => min(result, buf.len()),
            Err(_) => buf.len(),
        };

        let mut filled = 0;
        while filled < required {
            match self.read_chunk_part(&mut buf[filled..required]) {
                Ok(result) => filled += result,
                Err(_) if filled > 0 => break,
                Err(err) => return Err(err),
            }
        }

        Ok(filled)
    }

    /// Start reading chunks of the EWF guest data
    fn read_chunk_part(&mut self, buf: &mut [u8]) -> AccessorResult<usize> {
        let chunk_size = self.map.chunk_size();
        // Before reading data we have to figure out where the EWF disk image the data is located
        // If the EWF image is split. Then we need to determine which file(s) have our data
        let chunk = self.position / chunk_size;

        let offset_in_chunk = usize::try_from(self.position % chunk_size).map_err(|err| {
            AccessorError::volume(format!(
                "EWF offset inside the chunk does not fit in memory: {err}"
            ))
        })?;

        self.decode(chunk)?;
        let Some(decoded) = &self.chunk else {
            return Err(AccessorError::volume("EWF chunk was not decoded"));
        };

        let chunk_left = decoded
            .bytes
            .len()
            .checked_sub(offset_in_chunk)
            .ok_or_else(|| AccessorError::volume("EWF read starts past the decoded chunk"))?;

        let bytes = min(buf.len(), chunk_left);
        if bytes == 0 {
            return Err(AccessorError::volume(
                "EWF read returned no bytes inside the disk image",
            ));
        }

        // Copy bytes from the decoded chunk into the provided buffer
        buf[..bytes].copy_from_slice(&decoded.bytes[offset_in_chunk..offset_in_chunk + bytes]);

        self.position = self
            .position
            .checked_add(bytes as u64)
            .ok_or_else(|| AccessorError::volume("EWF position does not fit in a guest offset"))?;

        Ok(bytes)
    }

    /// Some EWF guest data (chunks) may be compressed with zlib
    fn decode(&mut self, chunk: u64) -> AccessorResult<()> {
        if self
            .chunk
            .as_ref()
            .is_some_and(|decoded| decoded.chunk == chunk)
        {
            return Ok(());
        }

        // Find where the guest data is located if we have split E01 files
        let location = self.locate(chunk)?;
        let file = self.segment_file(location.segment)?;
        let bytes = read_chunk(file, &location).inspect_err(|err| {
            warn!(
                "Failed to decode chunk {chunk} at guest offset {}. {location:?}: {err:?}",
                self.position()
            );
        })?;

        self.chunk = Some(DecodedChunk { chunk, bytes });

        Ok(())
    }

    /// Find the EWF file(s) that contain our data
    fn locate(&mut self, chunk: u64) -> AccessorResult<ChunkLocation> {
        let run_index = self.map.run_index(chunk)?;
        if self.tables.get(run_index).is_none() {
            let segment = self.map.run(run_index)?.segment;
            self.open_segment(segment)?;

            let Some((_, file)) = self.segment.as_mut() else {
                return Err(AccessorError::volume("EWF segment file was not opened"));
            };

            // EWF tables help us locate the guest data
            let table = self.map.load_table(file, run_index)?;
            debug!(
                "Loaded table {run_index} from segment {} with {} entries and base offset {}",
                segment + 1,
                table.entries.len(),
                table.base_offset
            );
            self.tables.insert(run_index, table);
        }

        let Some(table) = self.tables.get(run_index) else {
            return Err(AccessorError::volume("EWF table was not loaded"));
        };

        self.map.locate(chunk, run_index, table)
    }

    /// Identify the EWF disk image file that we need to open in order to read the guest data
    fn segment_file(&mut self, index: usize) -> AccessorResult<&mut File> {
        self.open_segment(index)?;

        self.segment
            .as_mut()
            .map(|(_, file)| file)
            .ok_or_else(|| AccessorError::volume("EWF segment file was not opened"))
    }

    /// Open the correct EWF disk image file
    fn open_segment(&mut self, index: usize) -> AccessorResult<()> {
        if self
            .segment
            .as_ref()
            .is_some_and(|(current, _)| *current == index)
        {
            return Ok(());
        }

        let segment = self
            .segments
            .get(index)
            .ok_or_else(|| AccessorError::volume(format!("EWF segment {index} is missing")))?;

        let file =
            File::open(&segment.path).map_err(|err| AccessorError::io_path(&segment.path, err))?;

        self.segment = Some((index, file));

        Ok(())
    }

    /// Seeker for the EWF guest data
    fn seek_guest(&mut self, pos: SeekFrom) -> AccessorResult<u64> {
        let next = match pos {
            SeekFrom::Start(offset) => offset,
            SeekFrom::Current(delta) => checked_seek(self.position, delta)?,
            SeekFrom::End(delta) => checked_seek(self.image_size(), delta)?,
        };

        self.position = next;
        Ok(self.position)
    }
}

/// Make sure our seeker operations do not overflow guest data
fn checked_seek(base: u64, delta: i64) -> AccessorResult<u64> {
    if delta >= 0 {
        let delta = u64::try_from(delta)
            .map_err(|err| AccessorError::volume(format!("EWF seek offset overflows: {err}")))?;
        return base
            .checked_add(delta)
            .ok_or_else(|| AccessorError::volume("EWF seek offset overflows"));
    }

    let backwards_check = delta
        .checked_neg()
        .ok_or_else(|| AccessorError::volume("EWF seek offset overflows"))?;

    let backwards = u64::try_from(backwards_check)
        .map_err(|err| AccessorError::volume(format!("EWF seek offset overflows: {err}")))?;

    base.checked_sub(backwards)
        .ok_or_else(|| AccessorError::volume("EWF seek offset is before the start of the disk"))
}

/// Combine the size of all EWF files
fn segment_file_size(segments: &[EwfSegment]) -> AccessorResult<u64> {
    let mut total: u64 = 0;

    for segment in segments {
        let size = fs::metadata(&segment.path)
            .map_err(|err| AccessorError::io_path(&segment.path, err))?
            .len();

        total = total
            .checked_add(size)
            .ok_or_else(|| AccessorError::volume("EWF segment file size overflow"))?;
    }

    Ok(total)
}

impl Read for EwfReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.read_guest(buf)
            .map_err(|err| io::Error::new(ErrorKind::InvalidData, err.to_string()))
    }
}

impl Seek for EwfReader {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.seek_guest(pos)
            .map_err(|err| io::Error::new(ErrorKind::InvalidData, err.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::EwfReader;
    use std::{
        io::{Read, Seek, SeekFrom},
        path::PathBuf,
    };

    fn fixture(relative: &str) -> PathBuf {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push(relative);
        path
    }

    fn open_ewfacquire() -> EwfReader {
        EwfReader::open(&fixture("tests/test_data/disks/ewf/test.E01")).unwrap()
    }

    fn open_ftk() -> EwfReader {
        EwfReader::open(&fixture(
            "tests/test_data/disks/ewf/split/ntfs-ftk-split.E01",
        ))
        .unwrap()
    }

    fn read_at_guest(reader: &mut EwfReader, offset: u64, len: usize) -> Vec<u8> {
        reader.seek(SeekFrom::Start(offset)).unwrap();
        let mut buf = vec![0_u8; len];
        reader.read_exact(&mut buf).unwrap();
        buf
    }

    #[test]
    fn test_read_ewfacquire_mbr() {
        let mut reader = open_ewfacquire();
        assert_eq!(reader.image_size(), 1000000000);

        let mbr = read_at_guest(&mut reader, 0, 512);
        assert_eq!(mbr[510..512], [0x55, 0xaa]);
        assert_eq!(reader.position(), 512);
    }

    #[test]
    fn test_read_ftk_ntfs_boot() {
        let mut reader = open_ftk();
        assert_eq!(reader.image_size(), 8000000);

        let boot = read_at_guest(&mut reader, 0, 512);
        assert_eq!(boot[..7], [0xeb, 0x52, 0x90, b'N', b'T', b'F', b'S']);
        assert_eq!(boot[510..512], [0x55, 0xaa]);
    }

    #[test]
    fn test_read_across_chunk_boundary() {
        let mut reader = open_ewfacquire();
        let first = read_at_guest(&mut reader, 32718, 50);
        let second = read_at_guest(&mut reader, 32768, 50);
        let combined = read_at_guest(&mut reader, 32718, 100);

        assert_eq!(combined[..50], first[..]);
        assert_eq!(combined[50..], second[..]);
    }

    #[test]
    fn test_read_across_segment_boundary() {
        let mut reader = open_ftk();
        let boundary = 58 * 32768;

        let before = read_at_guest(&mut reader, boundary - 8, 8);
        let after = read_at_guest(&mut reader, boundary, 8);
        let combined = read_at_guest(&mut reader, boundary - 8, 16);

        assert_eq!(combined[..8], before[..]);
        assert_eq!(combined[8..], after[..]);
    }

    #[test]
    fn test_read_stops_at_image_end() {
        let mut reader = open_ftk();
        let image_size = reader.image_size();

        reader.seek(SeekFrom::Start(image_size - 10)).unwrap();
        let mut buf = [0_u8; 100];
        assert_eq!(reader.read(&mut buf).unwrap(), 10);

        reader.seek(SeekFrom::Start(image_size)).unwrap();
        assert_eq!(reader.read(&mut buf).unwrap(), 0);
    }

    #[test]
    fn test_seek_from_end() {
        let mut reader = open_ftk();
        let last = read_at_guest(&mut reader, 7999996, 4);

        assert_eq!(reader.seek(SeekFrom::End(-4)).unwrap(), 7999996);
        let mut buf = [0_u8; 4];
        reader.read_exact(&mut buf).unwrap();
        assert_eq!(buf, last[..]);

        assert!(reader.seek(SeekFrom::Start(0)).is_ok());
        assert!(reader.seek(SeekFrom::Current(-1)).is_err());
    }

    #[test]
    fn test_full_image_hash() {
        use md5::{Digest, Md5};

        for (mut reader, expected) in [
            (open_ewfacquire(), "ea86ca4ed7762ba05527cd5375e794ab"),
            (open_ftk(), "559bbb1cf89c971519e80aa5ab36758e"),
        ] {
            let mut hasher = Md5::new();
            let mut buf = vec![0_u8; 1024 * 1024];
            loop {
                let read = reader.read(&mut buf).unwrap();
                if read == 0 {
                    break;
                }
                hasher.update(&buf[..read]);
            }

            let digest: String = hasher
                .finalize()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            assert_eq!(digest, expected);
        }
    }

    #[test]
    fn test_open_rejects_missing_first_segment() {
        let err = EwfReader::open(&fixture("tests/test_data/disks/ewf/missing.E01")).unwrap_err();
        assert!(err.to_string().contains("missing.E01"));
    }

    #[test]
    fn test_reader_sizes() {
        let reader = open_ftk();

        assert_eq!(reader.file_size(), 8_011_279);
        assert_eq!(reader.image_size(), 8_000_000);
        assert_eq!(reader.logical_sector_size(), 512);
    }
}
