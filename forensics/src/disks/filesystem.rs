use crate::{
    accessor::{
        config::AccessorConfig,
        disk::{identify::FilesystemKind, source::DiskSource},
        error::AccessorError,
        filesystem::{ext4::volume::Ext4Details, ntfs::volume::NtfsDetails},
        location::loc::Location,
    },
    disks::{error::DiskResult, partition::disk_format},
    output::{
        manager::OutputManager,
        record::{VecRecordStream, serialize_to_record},
    },
};
use serde::Serialize;

/// NTFS volume details for one partition
#[derive(Serialize)]
struct NtfsFilesystem {
    /// Evidence path
    source: String,
    /// Partition ID name
    partition_id: String,
    fs: String,
    /// Volume label. Null when the volume has no label
    volume_name: Option<String>,
    /// Major NTFS version
    major_version: u8,
    /// Minor NTFS version
    minor_version: u8,
    /// Raw NTFS volume flags
    volume_flags: u16,
    /// Bytes per sector
    sector_size: u16,
    /// Bytes per cluster
    cluster_size: u32,
    /// Bytes per MFT record
    file_record_size: u32,
    /// NTFS volume length in bytes
    size: u64,
    /// Byte offset of the MFT from the start of the partition
    mft_byte_offset: u64,
    /// NTFS volume serial number, lowercase hex
    serial_number: String,
}

/// EXT4 volume details for one partition
#[derive(Serialize)]
struct Ext4Filesystem {
    /// Evidence path
    source: String,
    /// Partition ID name
    partition_id: String,
    fs: String,
    /// Total inode count
    inodes_count: u32,
    /// Last volume mount time
    mount_time: String,
    /// Last volume write time
    write_time: String,
    /// Filesystem state
    state: Vec<String>,
    /// OS that created ext4 filesystem
    creator: String,
    /// Size of inode structure in bytes
    inode_size: u16,
    /// UUID for the volume
    uuid: String,
    /// Name of the volume
    volume_name: String,
    /// Inode for the ext4 journal
    journal_inode: u32,
    journal_uuid: String,
    journal_device: u32,
    /// Timestamp for volume creation
    created: String,
    /// Inode number of the active snapshot
    snapshot_inode: u32,
    blocks_count: u64,
    free_blocks_count: u64,
    mount_count: u16,
    mount_path: String,
    max_mount_count: u16,
    first_inode: u32,
    block_size: u64,
    size: u64,
    free_space: u64,
}

/// Get NTFS volume details for each NTFS partition in the disk image
pub(crate) fn filesystem_info(source: &str, manager: &mut OutputManager) -> DiskResult<()> {
    let location = Location::parse_source(source)?;
    let format = disk_format(location.scheme)?;

    let image = location.source.ok_or_else(|| AccessorError::Location {
        input: source.to_string(),
        reason: String::from("Disk image paths must be absolute"),
    })?;

    let disk = DiskSource::open(&AccessorConfig::default(), format, image.as_path())?;
    let inspect = disk.inspect()?;
    let mut rows = Vec::new();

    for partition in inspect.partitions {
        let record = if partition.filesystem == FilesystemKind::Ntfs {
            let details = disk.ntfs_details(&partition.partition)?;
            let fs = ntfs_filesystem(source, &partition.partition.id, details);

            serialize_to_record(fs)?
        } else if partition.filesystem == FilesystemKind::Ext4 {
            let details = disk.ext4_details(&partition.partition)?;
            let fs = ext4_filesystem(source, &partition.partition.id, details);

            serialize_to_record(fs)?
        } else {
            continue;
        };

        rows.push(record);
    }

    manager.write_artifact("disk_filesystem", &"", &mut VecRecordStream::new(rows))?;

    Ok(())
}

/// Single NTFS output row
fn ntfs_filesystem(source: &str, partition_id: &str, details: NtfsDetails) -> NtfsFilesystem {
    NtfsFilesystem {
        source: source.to_string(),
        partition_id: partition_id.to_string(),
        fs: String::from("ntfs"),
        volume_name: details.volume_name,
        major_version: details.major_version,
        minor_version: details.minor_version,
        volume_flags: details.volume_flags,
        sector_size: details.sector_size,
        cluster_size: details.cluster_size,
        file_record_size: details.file_record_size,
        size: details.size,
        mft_byte_offset: details.mft_byte_offset,
        serial_number: format!("{:016x}", details.serial_number),
    }
}

/// Single EXT4 output row
fn ext4_filesystem(source: &str, partition_id: &str, details: Ext4Details) -> Ext4Filesystem {
    Ext4Filesystem {
        source: source.to_string(),
        partition_id: partition_id.to_string(),
        fs: String::from("ext4"),
        inodes_count: details.inodes_count,
        mount_time: details.mount_time,
        write_time: details.write_time,
        state: details.state,
        creator: details.creator,
        inode_size: details.inode_size,
        uuid: details.uuid.to_string(),
        volume_name: details.volume_name,
        journal_inode: details.journal_inode,
        created: details.created,
        snapshot_inode: details.snapshot_inode,
        journal_device: details.journal_device,
        journal_uuid: details.journal_uuid.to_string(),
        blocks_count: details.blocks_count,
        free_blocks_count: details.free_blocks_count,
        mount_count: details.mount_count,
        mount_path: details.mount_path,
        max_mount_count: details.max_mount_count,
        first_inode: details.first_inode,
        size: details.size,
        free_space: details.free_space,
        block_size: details.block_size,
    }
}

#[cfg(test)]
mod tests {
    use super::filesystem_info;
    use crate::{
        accessor::error::AccessorError,
        disks::error::DiskError,
        output::manager::OutputManager,
        structs::toml::{OutputConfig, OutputDestination, OutputFormat},
    };
    use std::{fs, path::PathBuf};

    fn ntfs_test_image() -> PathBuf {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push("tests/test_data/filesystems/ntfs/test.raw");
        path
    }

    fn ext4_test_image() -> PathBuf {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push("tests/test_data/filesystems/ext4/debian/bookworm/test.raw");
        path
    }

    fn manager(name: &str) -> OutputManager {
        let output_dir = PathBuf::from("./tmp").join(name);
        let _ = fs::remove_dir_all(&output_dir);

        OutputManager::new(OutputConfig {
            name: name.to_string(),
            endpoint_id: String::from("test"),
            directory: PathBuf::from("./tmp"),
            destination: OutputDestination::Local,
            format: OutputFormat::Jsonl,
            ..Default::default()
        })
        .unwrap()
    }

    fn output_record(name: &str) -> serde_json::Value {
        let output_dir = PathBuf::from("./tmp").join(name);
        let mut jsonl = String::new();

        for entry in fs::read_dir(&output_dir).unwrap() {
            let file = entry.unwrap().path();
            let filename = file.file_name().unwrap().to_string_lossy();
            if filename.starts_with("disk_filesystem_") && filename.ends_with(".jsonl") {
                jsonl.push_str(&fs::read_to_string(&file).unwrap());
            }
        }

        assert_eq!(jsonl.lines().count(), 1);
        serde_json::from_str(jsonl.lines().next().unwrap()).unwrap()
    }

    #[test]
    fn test_filesystem_info_ntfs() {
        let image = ntfs_test_image();
        let source = format!("raw:{}", image.display());
        let mut manager = manager("disk_filesystem_ntfs");

        filesystem_info(&source, &mut manager).unwrap();
        manager.finalize().unwrap();

        let record = output_record("disk_filesystem_ntfs");

        assert_eq!(record["source"], source);
        assert_eq!(record["partition_id"], "Partition0");
        assert_eq!(record["volume_name"], "test");

        assert_eq!(record["major_version"], 3);
        assert_eq!(record["minor_version"], 1);
        assert_eq!(record["volume_flags"], 0);

        assert_eq!(record["sector_size"], 512);
        assert_eq!(record["cluster_size"], 4096);
        assert_eq!(record["file_record_size"], 1024);
        assert_eq!(record["size"].as_u64(), Some(7999488));

        assert_eq!(record["mft_byte_offset"].as_u64(), Some(16_384));
        assert_eq!(record["serial_number"], "5ac04005779ca2bf");
        assert_eq!(
            record["collection_metadata"]["artifact_name"],
            "disk_filesystem"
        );
    }

    #[test]
    fn test_filesystem_info_ext4() {
        let image = ext4_test_image();
        let source = format!("raw:{}", image.display());
        let mut manager = manager("disk_filesystem_ext4");

        filesystem_info(&source, &mut manager).unwrap();
        manager.finalize().unwrap();

        let record = output_record("disk_filesystem_ext4");

        assert_eq!(record["source"], source);
        assert_eq!(record["partition_id"], "Partition0");
        assert_eq!(record["volume_name"], "");

        assert_eq!(record["inode_size"], 256);
        assert_eq!(record["mount_time"], "2025-11-13T01:49:15.000Z");
        assert_eq!(record["creator"], "Linux");

        assert_eq!(record["journal_inode"], 8);
        assert_eq!(record["uuid"], "d32162ac-f1a7-487a-88ef-10c9ad4e5fff");
        assert_eq!(record["write_time"], "2025-11-13T01:52:44.000Z");
        assert_eq!(
            record["collection_metadata"]["artifact_name"],
            "disk_filesystem"
        );
    }

    #[test]
    fn test_filesystem_info_relative_source_is_error() {
        let mut manager = manager("disk_filesystem_relative");
        let err = filesystem_info("raw:image.raw", &mut manager).unwrap_err();
        assert!(matches!(
            err,
            DiskError::Source(AccessorError::Location { reason, .. }) if reason.contains("absolute")
        ));
    }
}
