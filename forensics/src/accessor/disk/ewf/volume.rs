use crate::{
    accessor::{
        disk::{
            ewf::{checksum::ewf_adler32, section::EwfSectionKind, segments::EwfSegment},
            inspect::read_at,
        },
        error::{AccessorError, AccessorResult},
    },
    utils::nom_helper::{nom_take, nom_u8, nom_u32, nom_u64},
};
use serde::Serialize;
use std::fs::File;
use tracing::{debug, warn};
use uuid::Uuid;

/// Parsed EWF volume
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct EwfVolume {
    /// EWF media type
    pub(super) media_type: u8,
    /// Number of chunks in the whole disk image
    pub(super) chunk_count: u32,
    /// Sectors in one chunk
    pub(super) sectors_per_chunk: u32,
    /// Bytes in one sector
    pub(super) bytes_per_sector: u32,
    /// Sectors in the whole disk image
    pub(super) sector_count: u64,
    /// EWF media flags
    pub(super) media_flags: u8,
    /// Compression level used by the imaging tool
    pub(super) compression: u8,
    /// Shared segment ID. Should be a UUID
    ///
    /// All split EWF files should have the same UUID value
    pub(super) set_id: [u8; 16],
}

/// EWF media flags
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize)]
pub(crate) enum MediaFlags {
    /// EWF is an image file
    ImageFile,
    /// EWF is a physical device
    PhysicalDevice,
    /// Fastblock write blocker was used
    FastblocWriteBlocker,
    /// Tableau write blocker was used
    TableauWriteBlocker,
}

/// EWF media type
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize)]
pub(crate) enum MediaType {
    /// Removable storage. Ex: USB
    Removable,
    /// Fixed storage. Ex: SSD
    Fixed,
    /// Optical storage. Ex: DVD
    Optical,
    /// Logical evidence file
    Logical,
    /// Physical memory
    Memory,
    /// Unknown media type
    Unknown,
}

/// EWF compression level used
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize)]
pub(crate) enum CompressionLevel {
    None,
    Good,
    Best,
    Unknown,
}

impl EwfVolume {
    /// Return the chunk size in bytes
    pub(super) fn chunk_size(&self) -> AccessorResult<u64> {
        u64::from(self.sectors_per_chunk)
            .checked_mul(self.bytes_per_sector as u64)
            .ok_or_else(|| AccessorError::volume("EWF chunk size overflow"))
    }

    /// Return the disk image size in bytes
    pub(super) fn image_size(&self) -> AccessorResult<u64> {
        self.sector_count
            .checked_mul(self.bytes_per_sector as u64)
            .ok_or_else(|| AccessorError::volume("EWF media size overflow"))
    }

    /// Return the shared UUID for the segments
    pub(super) fn set_uuid(&self) -> Uuid {
        Uuid::from_bytes_le(self.set_id)
    }

    /// Return the EWF media type
    pub(super) fn media_type(&self) -> MediaType {
        match self.media_type {
            0x0 => MediaType::Removable,
            0x1 => MediaType::Fixed,
            0x3 => MediaType::Optical,
            0xe => MediaType::Logical,
            0x10 => MediaType::Memory,
            _ => MediaType::Unknown,
        }
    }

    /// Return the EWF compression level
    pub(super) fn compression_level(&self) -> CompressionLevel {
        match self.compression {
            0x0 => CompressionLevel::None,
            0x1 => CompressionLevel::Good,
            0x2 => CompressionLevel::Best,
            _ => CompressionLevel::Unknown,
        }
    }

    /// Return the EWF media flags
    pub(super) fn media_flags(&self) -> Vec<MediaFlags> {
        let mut flags = Vec::new();
        if (self.media_flags & 0x1) != 0 {
            flags.push(MediaFlags::ImageFile);
        }
        if (self.media_flags & 0x2) != 0 {
            flags.push(MediaFlags::PhysicalDevice);
        }
        if (self.media_flags & 0x4) != 0 {
            flags.push(MediaFlags::FastblocWriteBlocker);
        }
        if (self.media_flags & 0x8) != 0 {
            flags.push(MediaFlags::TableauWriteBlocker);
        }

        flags
    }
}

/// Read the EWF volume section for each segment
pub(super) fn read_volume(segments: &[EwfSegment]) -> AccessorResult<EwfVolume> {
    let first = segments
        .first()
        .ok_or_else(|| AccessorError::volume("EWF segment set is empty"))?;

    let volume = read_section_volume(first, EwfSectionKind::Volume)?;

    // Check each segment belongs in the volume
    for segment in segments.iter().skip(1) {
        let data = read_section_volume(segment, EwfSectionKind::Data)?;
        check_same_volume(&volume, &data, segment.number)?;
    }

    Ok(volume)
}

/// Read and parse the EWF volume section
fn read_section_volume(segment: &EwfSegment, kind: EwfSectionKind) -> AccessorResult<EwfVolume> {
    let section = segment
        .sections
        .iter()
        .find(|section| section.kind == kind)
        .ok_or_else(|| {
            let mut found = Vec::new();
            for section in &segment.sections {
                if !found.contains(&&section.kind) {
                    found.push(&section.kind);
                }
            }
            AccessorError::volume(format!(
                "EWF segment {} is missing the {:?} section. Found {found:?}",
                segment.path.display(),
                kind
            ))
        })?;

    let body_length = section.body_length()?;
    // Interestingly it looks like the "official" spec states the volume section length is 94 bytes?
    // Per: https://github.com/libyal/libewf/blob/main/documentation/Expert%20Witness%20Compression%20Format%20(EWF).asciidoc#351-ewf-specification

    // But its actually 1052 bytes
    // Per: https://github.com/libyal/libewf/blob/main/documentation/Expert%20Witness%20Compression%20Format%20(EWF).asciidoc#353-ftk-imager-encase-1-to-7-and-linen-5-to-7-ewf-e01
    let volume_length = 1052;
    if body_length != volume_length as u64 {
        return Err(AccessorError::volume(format!(
            "EWF volume section in {} is {body_length} bytes. Wanted {volume_length}",
            segment.path.display()
        )));
    }

    let mut file =
        File::open(&segment.path).map_err(|err| AccessorError::io_path(&segment.path, err))?;

    let body = read_at(&mut file, section.body_offset()?, volume_length)?;

    parse_volume(&body)
}

/// Parse the EWF volume section data
fn parse_volume(data: &[u8]) -> AccessorResult<EwfVolume> {
    let volume_length = 1052;
    if data.len() < volume_length {
        return Err(AccessorError::volume("EWF volume section is truncated"));
    }
    let (input, media_type) = nom_u8(data, "EWF volume media type is truncated")?;
    let (input, _reserved) = nom_take(input, 3_u8, "EWF volume reserved bytes are truncated")?;
    let (input, chunk_count) = nom_u32(input, "EWF volume chunk count is truncated")?;
    let (input, sectors_per_chunk) = nom_u32(input, "EWF volume sectors per chunk is truncated")?;

    let (input, bytes_per_sector) = nom_u32(input, "EWF volume bytes per sector is truncated")?;
    let (input, sector_count) = nom_u64(input, "EWF volume sector count is truncated")?;
    // Typically C:H:S values
    let (input, _media_fields) = nom_take(input, 12_u8, "EWF volume media fields are truncated")?;
    let (input, media_flags) = nom_u8(input, "EWF volume media flags is truncated")?;
    let (input, _palm_smart_sectors) = nom_take(input, 15_u8, "EWF PALM and SMART is truncated")?;
    let (input, compression) = nom_u8(input, "EWF volume compression level is truncated")?;
    let (input, _padding) = nom_take(
        input,
        11_u8,
        "EWF volume set identifier padding is truncated",
    )?;

    let (_, set_id_bytes) = nom_take(input, 16_u8, "EWF volume set identifier is truncated")?;
    // Safe since we validate the data is at least 1052 bytes
    let (_, checksum) = nom_u32(&data[1048..], "EWF volume checksum is truncated")?;

    ewf_adler32("EWF volume section", &data[..1048], checksum);

    let mut set_id = [0_u8; 16];
    set_id.copy_from_slice(set_id_bytes);

    let volume = EwfVolume {
        media_type,
        chunk_count,
        sectors_per_chunk,
        bytes_per_sector,
        sector_count,
        media_flags,
        compression,
        set_id,
    };

    debug!(
        "Parsed EWF volume. Media type: {:#x}. Media flags: {:#x}. Compression: {}. Chunks: {chunk_count}. Sectors per chunk: {sectors_per_chunk}. Bytes per sector: {bytes_per_sector}. Sectors: {sector_count}. Set ID: {}",
        volume.media_type,
        volume.media_flags,
        volume.compression,
        volume.set_uuid()
    );
    check_volume(&volume)?;

    Ok(volume)
}

/// Check volume values required to read the disk
fn check_volume(volume: &EwfVolume) -> AccessorResult<()> {
    let logical = 0xe;
    if volume.media_type == logical {
        return Err(AccessorError::volume(
            "EWF-L01 logical images are not supported",
        ));
    }

    if volume.sectors_per_chunk == 0 {
        return Err(AccessorError::volume(
            "EWF sectors per chunk must be greater than 0",
        ));
    }

    if volume.bytes_per_sector == 0 {
        return Err(AccessorError::volume(
            "EWF bytes per sector must be greater than 0",
        ));
    }

    if volume.sector_count == 0 {
        return Err(AccessorError::volume(
            "EWF sector count must be greater than 0",
        ));
    }

    if volume.chunk_count == 0 {
        return Err(AccessorError::volume(
            "EWF chunk count must be greater than 0",
        ));
    }

    let expected_chunks = volume
        .sector_count
        .div_ceil(volume.sectors_per_chunk as u64);

    if volume.chunk_count as u64 != expected_chunks {
        return Err(AccessorError::volume(format!(
            "EWF chunk count {} does not match sector count {}",
            volume.chunk_count, volume.sector_count
        )));
    }

    // Max chunk size allocation we support is 128 MB
    // 32 KB is the typical chunk size
    let max_chunk_size = 128 * 1024 * 1024;
    let chunk_size = volume.chunk_size()?;
    if chunk_size > max_chunk_size {
        return Err(AccessorError::volume(format!(
            "EWF chunk size {chunk_size} is larger than the supported maximum {max_chunk_size}"
        )));
    }
    volume.image_size()?;

    Ok(())
}

/// Validate that a later data section matches volume values
fn check_same_volume(
    volume: &EwfVolume,
    data: &EwfVolume,
    segment_number: u16,
) -> AccessorResult<()> {
    if volume.chunk_count != data.chunk_count
        || volume.sectors_per_chunk != data.sectors_per_chunk
        || volume.bytes_per_sector != data.bytes_per_sector
        || volume.sector_count != data.sector_count
    {
        warn!("Segment {segment_number} geometry mismatch. Volume: {volume:?}. Data: {data:?}");
        return Err(AccessorError::volume(format!(
            "EWF data section in segment {segment_number} does not match the volume values"
        )));
    }

    if volume.set_id != data.set_id {
        return Err(AccessorError::volume(format!(
            "EWF data set ID {} in segment {segment_number} does not match the volume set ID {}",
            data.set_uuid(),
            volume.set_uuid()
        )));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{check_same_volume, parse_volume, read_volume};
    use crate::accessor::{
        disk::{
            ewf::{
                segments::discover_segments,
                volume::{CompressionLevel, MediaFlags, MediaType, check_volume},
            },
            inspect::read_at,
        },
        error::AccessorError,
    };
    use std::{fs::File, path::PathBuf};

    fn fixture(relative: &str) -> PathBuf {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push(relative);
        path
    }

    fn volume_body(relative: &str, offset: u64) -> Vec<u8> {
        let mut file = File::open(fixture(relative)).unwrap();
        read_at(&mut file, offset, 1052).unwrap()
    }

    fn volume_reason<T>(result: Result<T, AccessorError>) -> String {
        match result {
            Err(AccessorError::Volume { reason }) => reason,
            Err(err) => panic!("expected a volume error, got {err}"),
            Ok(_) => panic!("expected a volume error"),
        }
    }

    #[test]
    fn test_read_ewfacquire_volume() {
        let segments = discover_segments(&fixture("tests/test_data/disks/ewf/test.E01")).unwrap();
        let volume = read_volume(&segments).unwrap();

        assert_eq!(volume.chunk_count, 30518);
        assert_eq!(volume.sectors_per_chunk, 64);
        assert_eq!(volume.bytes_per_sector, 512);
        assert_eq!(volume.sector_count, 1953125);

        assert_eq!(volume.chunk_size().unwrap(), 32768);
        assert_eq!(volume.image_size().unwrap(), 1000000000);
        assert_eq!(volume.compression, 2);
        assert_eq!(volume.compression_level(), CompressionLevel::Best);
        assert_eq!(
            volume.set_uuid().to_string(),
            "e8d174e0-a913-6448-9902-a8c00a39569e"
        );
    }

    #[test]
    fn test_read_ftk_split_volume() {
        let segments = discover_segments(&fixture(
            "tests/test_data/disks/ewf/split/ntfs-ftk-split.E01",
        ))
        .unwrap();
        let volume = read_volume(&segments).unwrap();

        assert_eq!(volume.chunk_count, 245);
        assert_eq!(volume.sectors_per_chunk, 64);
        assert_eq!(volume.bytes_per_sector, 512);
        assert_eq!(volume.sector_count, 15625);
        assert_eq!(volume.image_size().unwrap(), 8000000);

        assert_eq!(volume.compression, 0);
        assert_eq!(volume.set_id, [0_u8; 16]);
        assert_eq!(
            volume.set_uuid().to_string(),
            "00000000-0000-0000-0000-000000000000"
        );
        assert_eq!(volume.media_type(), MediaType::Fixed);
    }

    #[test]
    fn test_parse_volume_checksum_mismatch_continues() {
        let mut body = volume_body("tests/test_data/disks/ewf/test.E01", 964);
        body[1048] ^= 0xff;

        let volume = parse_volume(&body).unwrap();
        assert_eq!(volume.sector_count, 1953125);
        assert_eq!(
            volume.media_flags(),
            vec![MediaFlags::ImageFile, MediaFlags::PhysicalDevice]
        );
    }

    #[test]
    fn test_parse_volume_truncated() {
        let err = parse_volume(&[0_u8; 16]).unwrap_err();
        assert!(volume_reason::<super::EwfVolume>(Err(err)).contains("truncated"));
    }

    #[test]
    fn test_parse_volume_rejects_logical_media() {
        let mut body = volume_body("tests/test_data/disks/ewf/test.E01", 964);
        body[0] = 0x0e;

        let err = parse_volume(&body).unwrap_err();
        assert!(volume_reason::<super::EwfVolume>(Err(err)).contains("L01"));
    }

    #[test]
    fn test_parse_volume_rejects_zero_sector_size() {
        let mut body = volume_body("tests/test_data/disks/ewf/test.E01", 964);
        body[12..16].copy_from_slice(&0_u32.to_le_bytes());

        let err = parse_volume(&body).unwrap_err();
        assert!(volume_reason::<super::EwfVolume>(Err(err)).contains("bytes per sector"));
    }

    #[test]
    fn test_check_same_volume_rejects_mismatch() {
        let volume = parse_volume(&volume_body(
            "tests/test_data/disks/ewf/split/ntfs-ftk-split.E01",
            655,
        ))
        .unwrap();
        let mut data = volume.clone();
        data.sector_count = 1;

        let err = check_same_volume(&volume, &data, 2).unwrap_err();
        assert!(volume_reason::<()>(Err(err)).contains("does not match"));
    }

    #[test]
    fn test_check_same_volume_rejects_set_id_mismatch() {
        let volume = parse_volume(&volume_body("tests/test_data/disks/ewf/test.E01", 964)).unwrap();
        let mut data = volume.clone();
        data.set_id[0] ^= 0xff;

        let err = check_same_volume(&volume, &data, 2).unwrap_err();
        assert!(volume_reason::<()>(Err(err)).contains("set ID"));
    }

    #[test]
    fn test_check_volume_rejects_huge_chunk() {
        let mut volume =
            parse_volume(&volume_body("tests/test_data/disks/ewf/test.E01", 964)).unwrap();
        volume.sectors_per_chunk = 524288;
        volume.sector_count = 524288;
        volume.chunk_count = 1;

        let err = check_volume(&volume).unwrap_err();
        assert!(volume_reason::<()>(Err(err)).contains("supported maximum"));
    }
}
