use crate::{
    accessor::{
        disk::{
            ewf::{checksum::ewf_adler32, map::ChunkLocation},
            inspect::read_at,
        },
        error::{AccessorError, AccessorResult},
    },
    utils::nom_helper::nom_u32,
};
use miniz_oxide::inflate::{
    TINFLStatus,
    core::{
        DecompressorOxide, decompress,
        inflate_flags::{TINFL_FLAG_PARSE_ZLIB_HEADER, TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF},
    },
};
use std::io::{Read, Seek};
use tracing::{trace, warn};

/// Read one chunk and extract the guest data
///
/// Make sure the provided reader is associated with the correct segment file!
pub(super) fn read_chunk<R: Read + Seek>(
    reader: &mut R,
    location: &ChunkLocation,
) -> AccessorResult<Vec<u8>> {
    let checksum_length = 4;
    let read_length = if location.compressed {
        location
            .stored_size
            .min(max_compressed_size(location.chunk_size))
    } else {
        let raw_length = location.guest_size + checksum_length;
        if location.stored_size < raw_length {
            return Err(AccessorError::volume(format!(
                "EWF uncompressed chunk at offset {} is {} bytes. Wanted {raw_length}",
                location.offset, location.stored_size
            )));
        }
        raw_length
    };

    let data_length = usize::try_from(read_length).map_err(|err| {
        AccessorError::volume(format!("EWF chunk size does not fit in usize: {err}"))
    })?;

    let data = read_at(reader, location.offset, data_length)?;

    decode_chunk(&data, location)
}

/// Extract the guest data. May be compressed with zlib
fn decode_chunk(data: &[u8], location: &ChunkLocation) -> AccessorResult<Vec<u8>> {
    let guest_size = usize::try_from(location.guest_size).map_err(|err| {
        AccessorError::volume(format!("EWF chunk size does not fit in usize: {err}"))
    })?;

    let chunk_size = usize::try_from(location.chunk_size).map_err(|err| {
        AccessorError::volume(format!("EWF chunk size does not fit in usize: {err}"))
    })?;

    trace!(
        "Decoding chunk in segment {} at offset {}. Compressed {}. Read size {}. Guest size {guest_size}. Chunk size: {chunk_size}",
        location.segment + 1,
        location.offset,
        location.compressed,
        data.len()
    );

    if location.compressed {
        return inflate_chunk(data, guest_size, chunk_size);
    }

    raw_chunk(data, guest_size)
}

/// Decompress zlib compressed guest data
fn inflate_chunk(data: &[u8], guest_size: usize, chunk_size: usize) -> AccessorResult<Vec<u8>> {
    if guest_size > chunk_size {
        return Err(AccessorError::volume(format!(
            "EWF chunk guest size {guest_size} is larger than the chunk size {chunk_size}"
        )));
    }

    let mut output = vec![0_u8; chunk_size];
    let flags = TINFL_FLAG_PARSE_ZLIB_HEADER | TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
    let mut decompressor = DecompressorOxide::new();
    let (status, _read, written) = decompress(&mut decompressor, data, &mut output, 0, flags);

    match status {
        TINFLStatus::Done | TINFLStatus::Adler32Mismatch if written >= guest_size => {
            if status == TINFLStatus::Adler32Mismatch {
                warn!("EWF checksum mismatch for compressed chunk. Using the decompressed data");
            }

            output.truncate(guest_size);
            Ok(output)
        }
        TINFLStatus::HasMoreOutput => Err(AccessorError::volume(format!(
            "EWF chunk decompresses to more than {chunk_size} bytes"
        ))),
        TINFLStatus::NeedsMoreInput | TINFLStatus::FailedCannotMakeProgress => {
            Err(AccessorError::volume("EWF compressed chunk is truncated"))
        }
        _ => Err(AccessorError::volume(format!(
            "EWF chunk decompressed to {written} bytes instead of {guest_size}: {status:?}"
        ))),
    }
}

/// Return the uncompressed guest data without the Adler-32 checksum
fn raw_chunk(data: &[u8], guest_size: usize) -> AccessorResult<Vec<u8>> {
    if data.len() < guest_size + 4 {
        return Err(AccessorError::volume("EWF uncompressed chunk is truncated"));
    }

    let (guest, remaining) = data.split_at(guest_size);
    let (_, checksum) = nom_u32(remaining, "EWF uncompressed chunk checksum is truncated")?;
    ewf_adler32("EWF uncompressed chunk", guest, checksum);

    Ok(guest.to_vec())
}

/// Largest compressed chunk we can read
///
/// Should help prevent corrupted large compression sizes
fn max_compressed_size(guest_size: u64) -> u64 {
    guest_size + guest_size / 1024 + 64
}

#[cfg(test)]
mod tests {
    use super::read_chunk;
    use crate::accessor::{
        disk::{
            ewf::{
                map::{ChunkLocation, EwfChunkMap},
                segments::{EwfSegment, discover_segments},
                volume::read_volume,
            },
            inspect::read_at,
        },
        error::AccessorError,
    };
    use miniz_oxide::deflate::compress_to_vec_zlib;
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

    fn read(segments: &[EwfSegment], location: &ChunkLocation) -> Vec<u8> {
        let mut file = File::open(&segments[location.segment].path).unwrap();
        read_chunk(&mut file, location).unwrap()
    }

    fn guest_data() -> Vec<u8> {
        (0..4096_u32).map(|value| (value % 251) as u8).collect()
    }

    fn memory_location(compressed: bool, stored_size: u64, guest_size: u64) -> ChunkLocation {
        ChunkLocation {
            segment: 0,
            offset: 0,
            stored_size,
            guest_size,
            chunk_size: guest_size,
            compressed,
        }
    }

    #[test]
    fn test_read_ewfacquire_compressed_chunk() {
        let (segments, map) = open("tests/test_data/disks/ewf/test.E01");
        let location = locate(&segments, &map, 0);
        assert!(location.compressed);

        let data = read(&segments, &location);
        assert_eq!(data.len(), 32768);
        assert_eq!(data[510..512], [0x55, 0xaa]);
    }

    #[test]
    fn test_read_ewfacquire_uncompressed_chunk() {
        let (segments, map) = open("tests/test_data/disks/ewf/test.E01");
        let location = locate(&segments, &map, 4391);
        assert!(!location.compressed);

        let data = read(&segments, &location);
        let mut file = File::open(&segments[0].path).unwrap();
        let stored = read_at(&mut file, location.offset, 32768).unwrap();
        assert_eq!(data, stored);
    }

    #[test]
    fn test_read_ewfacquire_last_chunk() {
        let (segments, map) = open("tests/test_data/disks/ewf/test.E01");
        let location = locate(&segments, &map, 30517);

        assert_eq!(read(&segments, &location).len(), 18944);
    }

    #[test]
    fn test_read_ftk_chunks() {
        let (segments, map) = open("tests/test_data/disks/ewf/split/ntfs-ftk-split.E01");

        let first = read(&segments, &locate(&segments, &map, 0));
        assert_eq!(first[..7], [0xeb, 0x52, 0x90, b'N', b'T', b'F', b'S']);
        assert_eq!(first[510..512], [0x55, 0xaa]);

        let last = read(&segments, &locate(&segments, &map, 244));
        assert_eq!(last.len(), 4608);
    }

    #[test]
    fn test_inflate_ignores_trailing_padding() {
        let plain = guest_data();
        let mut stored = compress_to_vec_zlib(&plain, 6);
        stored.extend_from_slice(&[0xa5; 100]);
        let location = memory_location(true, stored.len() as u64, plain.len() as u64);

        let data = read_chunk(&mut Cursor::new(stored), &location).unwrap();
        assert_eq!(data, plain);
    }

    #[test]
    fn test_inflate_adler_mismatch_continues() {
        let plain = guest_data();
        let mut stored = compress_to_vec_zlib(&plain, 6);
        let last = stored.len() - 1;
        stored[last] ^= 0xff;
        let location = memory_location(true, stored.len() as u64, plain.len() as u64);

        let data = read_chunk(&mut Cursor::new(stored), &location).unwrap();
        assert_eq!(data, plain);
    }

    #[test]
    fn test_inflate_rejects_truncated() {
        let plain = guest_data();
        let mut stored = compress_to_vec_zlib(&plain, 6);
        stored.truncate(stored.len() / 2);
        let location = memory_location(true, stored.len() as u64, plain.len() as u64);

        let err = read_chunk(&mut Cursor::new(stored), &location).unwrap_err();
        assert!(volume_reason::<Vec<u8>>(Err(err)).contains("truncated"));
    }

    #[test]
    fn test_inflate_rejects_wrong_size() {
        let plain = guest_data();
        let stored = compress_to_vec_zlib(&plain, 6);

        let smaller = memory_location(true, stored.len() as u64, plain.len() as u64 - 1);
        let err = read_chunk(&mut Cursor::new(stored.clone()), &smaller).unwrap_err();
        assert!(volume_reason::<Vec<u8>>(Err(err)).contains("more than"));

        let larger = memory_location(true, stored.len() as u64, plain.len() as u64 + 1);
        let err = read_chunk(&mut Cursor::new(stored), &larger).unwrap_err();
        assert!(volume_reason::<Vec<u8>>(Err(err)).contains("instead of"));
    }

    #[test]
    fn test_raw_chunk_adler_mismatch_continues() {
        let plain = guest_data();
        let mut stored = plain.clone();
        stored.extend_from_slice(&0_u32.to_le_bytes());
        let location = memory_location(false, stored.len() as u64, plain.len() as u64);

        let data = read_chunk(&mut Cursor::new(stored), &location).unwrap();
        assert_eq!(data, plain);
    }

    #[test]
    fn test_read_chunk_rejects_short_uncompressed() {
        let plain = guest_data();
        let location = memory_location(false, plain.len() as u64 + 3, plain.len() as u64);

        let err = read_chunk(&mut Cursor::new(plain), &location).unwrap_err();
        assert!(volume_reason::<Vec<u8>>(Err(err)).contains("Wanted"));
    }

    #[test]
    fn test_inflate_last_chunk_padding() {
        let mut plain = guest_data();
        plain.extend_from_slice(&[0_u8; 128]);
        let stored = compress_to_vec_zlib(&plain, 6);
        let mut location = memory_location(true, stored.len() as u64, 4096);
        location.chunk_size = plain.len() as u64;

        let data = read_chunk(&mut Cursor::new(stored), &location).unwrap();
        assert_eq!(data, plain[..4096]);
    }
}
