use crate::accessor::{
    disk::{
        ewf::reader::EwfReader,
        format::{DiskFormat, DiskImage},
        metadata::{DiskImageDetails, DiskImageMetadata},
    },
    error::{AccessorError, AccessorResult},
    location::path::is_absolute_host_path,
};
use std::path::{Path, PathBuf};
use tracing::info;

/// EWF disk image accessor
///
/// Supports split E01 files
#[derive(Debug)]
pub(crate) struct EwfDisk {
    /// Path to the first EWF segment file
    path: PathBuf,
    /// Disk format type
    format: DiskFormat,
}

impl EwfDisk {
    /// Return an `EwfDisk` accessor for provided path
    ///
    /// Must be absolute path to the E01 file
    pub(crate) fn new(ewf_path: impl Into<PathBuf>) -> AccessorResult<Self> {
        let path = ewf_path.into();
        let display = path.display().to_string();

        if !is_absolute_host_path(&display) {
            return Err(AccessorError::location(
                display,
                "EWF image path must be absolute",
            ));
        }

        Ok(Self {
            path,
            format: DiskFormat::Ewf,
        })
    }

    /// Return path to the first EWF segment file
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Return the `DiskFormat` type
    pub(crate) fn format(&self) -> DiskFormat {
        self.format
    }

    /// Return metadata about the EWF disk image
    pub(crate) fn image(&self) -> AccessorResult<DiskImageMetadata> {
        let reader = self.open_reader()?;

        Ok(DiskImageMetadata {
            format: self.format(),
            file_size: reader.file_size(),
            virtual_size: reader.image_size(),
            details: DiskImageDetails::Ewf(Box::new(reader.image_metadata()?)),
        })
    }
}

impl DiskImage for EwfDisk {
    type Reader = EwfReader;

    fn open_reader(&self) -> AccessorResult<Self::Reader> {
        info!(
            "Opening EWF file '{}' as DiskFormat: 'ewf'",
            self.path().display()
        );

        EwfReader::open(&self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::EwfDisk;
    use crate::accessor::{
        disk::{
            format::{DiskFormat, DiskImage},
            metadata::DiskImageDetails,
        },
        error::AccessorError,
    };
    use std::{
        io::{Read, Seek, SeekFrom},
        path::PathBuf,
    };

    fn fixture(relative: &str) -> PathBuf {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push(relative);
        path
    }

    fn ftk_image() -> PathBuf {
        fixture("tests/test_data/disks/ewf/split/ntfs-ftk-split.E01")
    }

    #[test]
    fn test_ewf_image_logical_ntfs() {
        let path = ftk_image();
        let image = EwfDisk::new(&path).unwrap();
        assert_eq!(image.path(), path.as_path());

        let mut reader = image.open_reader().unwrap();
        let mut sector = [0_u8; 512];
        reader.read_exact(&mut sector).unwrap();
        assert_eq!(reader.position(), 512);

        assert_eq!(&sector[3..11], b"NTFS    ");
        let end = reader.seek(SeekFrom::End(0)).unwrap();

        assert_eq!(end, 8000000);
        assert_eq!(reader.image_size(), 8000000);
        assert_eq!(image.format(), DiskFormat::Ewf);
    }

    #[test]
    fn test_ewf_image_matches_raw() {
        let raw = std::fs::read(fixture("tests/test_data/filesystems/ntfs/test.raw")).unwrap();
        let mut reader = EwfDisk::new(ftk_image()).unwrap().open_reader().unwrap();
        let mut guest = Vec::new();
        reader.read_to_end(&mut guest).unwrap();

        assert_eq!(guest.len(), raw.len());
        assert!(guest == raw);
    }

    #[test]
    fn test_ewf_image_single_segment() {
        let image = EwfDisk::new(fixture("tests/test_data/disks/ewf/test.E01")).unwrap();
        let mut reader = image.open_reader().unwrap();

        assert_eq!(reader.image_size(), 1000000000);
        let mut sector = [0_u8; 512];
        reader.read_exact(&mut sector).unwrap();

        assert_eq!(sector[510..512], [0x55, 0xaa]);
    }

    #[test]
    fn test_ewf_image_relative_path() {
        let err = EwfDisk::new("test.E01").unwrap_err();
        assert!(matches!(err, AccessorError::Location { .. }));
    }

    #[test]
    fn test_ewf_image_missing_file() {
        let image = EwfDisk::new(fixture("tests/test_data/disks/ewf/missing.E01")).unwrap();
        let err = image.open_reader().unwrap_err();
        assert!(matches!(err, AccessorError::Io { .. }));
    }

    #[test]
    fn test_ewf_image_not_ewf() {
        let image = EwfDisk::new(fixture("tests/test_data/filesystems/ntfs/test.raw")).unwrap();
        let err = image.open_reader().unwrap_err();

        assert!(matches!(err, AccessorError::Volume { .. }));
    }

    #[test]
    fn test_ewf_image_not_first_segment() {
        let image = EwfDisk::new(fixture(
            "tests/test_data/disks/ewf/split/ntfs-ftk-split.E02",
        ))
        .unwrap();
        let err = image.open_reader().unwrap_err();

        assert!(matches!(err, AccessorError::Volume { .. }));
    }

    #[test]
    fn test_ewf_image_metadata() {
        let image = EwfDisk::new(ftk_image()).unwrap().image().unwrap();

        assert_eq!(image.format, DiskFormat::Ewf);
        assert_eq!(image.file_size, 8011279);
        assert_eq!(image.virtual_size, 8000000);

        let DiskImageDetails::Ewf(details) = image.details else {
            panic!("expected EWF metadata");
        };

        assert_eq!(details.segment_count, 5);
        assert_eq!(details.examiner.as_deref(), Some("PuffyCid"));

        assert_eq!(
            details.md5.as_deref(),
            Some("559bbb1cf89c971519e80aa5ab36758e")
        );
        assert_eq!(
            details.sha1.as_deref(),
            Some("e56604e1ab2f88b4bd3c4c23c0067740c245800d")
        );
    }

    #[test]
    fn test_ewf_single_segment_file_size() {
        let image = EwfDisk::new(fixture("tests/test_data/disks/ewf/test.E01"))
            .unwrap()
            .image()
            .unwrap();

        assert_eq!(image.file_size, 38113167);
        assert_eq!(image.virtual_size, 1000000000);

        let DiskImageDetails::Ewf(details) = image.details else {
            panic!("expected EWF metadata");
        };

        assert_eq!(details.segment_count, 1);
        assert_eq!(
            details.description.as_deref(),
            Some("ARTEMIS TEST EWF IMAGE")
        );

        assert_eq!(
            details.md5.as_deref(),
            Some("ea86ca4ed7762ba05527cd5375e794ab")
        );
        assert!(details.sha1.is_none());
    }
}
