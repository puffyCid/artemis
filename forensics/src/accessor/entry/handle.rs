use crate::accessor::{
    disk::format::{DiskFormat, disk_display_path},
    entry::locator::{DirLocator, FileLocator},
    io::reader::{directory_from_display, extension_from_filename, filename_from_display},
    location::scheme::{Scheme, strip_scheme},
};
use common::files::{Attributes, EntryKind};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Metadata returned from glob and directory listing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct EntryMeta {
    /// `EntryKind` type
    pub(crate) kind: EntryKind,
    /// Size of entry
    pub(crate) size: u64,
    /// Human readable path to the entry
    pub(crate) full_path: String,
    /// Filename of for the entry
    pub(crate) filename: String,
    /// Directory for the entry
    pub(crate) directory: String,
    /// Extension for the filename if any
    pub(crate) extension: String,
    /// Unique reference for the entry
    pub(crate) inode: u64,
    /// User ID for the entry
    pub(crate) uid: u32,
    /// Group ID for the entry
    pub(crate) gid: u32,
    /// Attributes for the entry
    pub(crate) attributes: Vec<Attributes>,
    /// Human readable path to the entry with `Scheme`
    pub(crate) display_path: String,
}

impl EntryMeta {
    /// Create a `EntryMeta` value
    pub(crate) fn new(kind: EntryKind, size: u64, display_path: impl Into<String>) -> Self {
        let path = display_path.into();
        let filename = filename_from_display(&path);
        let full_path = strip_scheme(&path).to_string();
        Self {
            kind,
            size,
            directory: directory_from_display(&path),
            full_path,
            extension: extension_from_filename(&filename),
            filename,
            display_path: path,
            uid: 0,
            gid: 0,
            inode: 0,
            attributes: Vec::new(),
        }
    }
}

/// Handle to a file
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct FileHandle {
    /// Location to the file entry
    pub(crate) locator: FileLocator,
}

impl FileHandle {
    /// Create a `FileHandle` value
    pub(crate) fn new(locator: FileLocator) -> Self {
        Self { locator }
    }

    /// Return a `FileHandle` on a live OS
    pub(crate) fn host(path: impl Into<PathBuf>) -> Self {
        Self::new(FileLocator::Host { path: path.into() })
    }

    /// Return a `FileHandle` as a string
    ///
    /// Use `display_path` if you want the current `Scheme` in the path prefix
    pub(crate) fn full_path(&self) -> String {
        match &self.locator {
            FileLocator::Host { path } => path.display().to_string(),
            FileLocator::Ntfs { display_path, .. } | FileLocator::Ext4 { display_path, .. } => {
                display_path.clone()
            }
            FileLocator::Zip { archive, entry, .. } => {
                format!("{}!{entry}", archive.display())
            }
            FileLocator::Disk {
                partition_id,
                filesystem_path,
                ..
            } => {
                if filesystem_path.is_empty() {
                    partition_id.clone()
                } else {
                    filesystem_path.clone()
                }
            }
        }
    }

    /// Return the filename from a `FileHandle` as a string
    ///
    /// Example: `zip:test.zip!./test.txt` returns `test.txt`. NTFS ADS will return the ADS name if provided
    pub(crate) fn filename(&self) -> String {
        filename_from_display(&self.display_path())
    }

    /// Return the extension from a `FileHandle` as a string
    ///
    /// Example: `zip:test.zip!./test.txt` returns `txt`
    pub(crate) fn extension(&self) -> String {
        extension_from_filename(&self.filename())
    }

    /// Return a `FileHandle` as a string
    ///
    /// Example: `zip:test.zip!./test.txt` or `ntfs:C:\\Users\\dev\\test.txt`
    pub(crate) fn display_path(&self) -> String {
        match &self.locator {
            FileLocator::Host { path } => format!("host:{}", path.display()),
            FileLocator::Ntfs { display_path, .. } => format!("ntfs:{}", display_path),
            FileLocator::Ext4 { display_path, .. } => format!("ext4:{}", display_path),
            FileLocator::Zip { archive, entry, .. } => {
                format!("zip:{}!{entry}", archive.display())
            }
            FileLocator::Disk {
                image,
                format,
                partition_id,
                filesystem_path,
                ..
            } => disk_display_path(image, *format, partition_id, filesystem_path),
        }
    }

    /// Return the `Scheme` associated with the `FileHandle`
    pub(crate) fn scheme(&self) -> Scheme {
        match &self.locator {
            FileLocator::Host { .. } => Scheme::Host,
            FileLocator::Ntfs { .. } => Scheme::Ntfs,
            FileLocator::Ext4 { .. } => Scheme::Ext4,
            FileLocator::Zip { .. } => Scheme::Zip,
            FileLocator::Disk { format, .. } => match format {
                DiskFormat::Raw => Scheme::Raw,
                DiskFormat::Qcow => Scheme::Qcow,
                DiskFormat::Vhdx => Scheme::Vhdx,
                DiskFormat::Ewf => Scheme::Ewf,
            },
        }
    }
}

/// Handle to a directory
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct DirHandle {
    /// Location to the directory entry
    pub(crate) locator: DirLocator,
}

impl DirHandle {
    /// Create a `DirHandle` value
    pub(crate) fn new(locator: DirLocator) -> Self {
        Self { locator }
    }

    /// Return a `DirHandle` on a live OS
    pub(crate) fn host(path: impl Into<PathBuf>) -> Self {
        Self::new(DirLocator::Host { path: path.into() })
    }

    /// Return a `DirHandle` as a string
    pub(crate) fn display_path(&self) -> String {
        match &self.locator {
            DirLocator::Host { path } => format!("host:{}", path.display()),
            DirLocator::Ntfs { display_path, .. } => format!("ntfs:{}", display_path),
            DirLocator::Ext4 { display_path, .. } => format!("ext4:{}", display_path),
            DirLocator::Zip {
                archive, prefix, ..
            } => {
                if prefix.is_empty() {
                    format!("zip:{}", archive.display())
                } else {
                    format!("zip:{}!{prefix}", archive.display())
                }
            }
            DirLocator::Disk {
                image,
                format,
                partition_id,
                filesystem_path,
                ..
            } => disk_display_path(image, *format, partition_id, filesystem_path),
        }
    }

    /// Return a `DirHandle` as a string
    ///
    /// Use `display_path` if you want the current `Scheme` in the path prefix
    pub(crate) fn full_path(&self) -> String {
        match &self.locator {
            DirLocator::Host { path } => path.display().to_string(),
            DirLocator::Ntfs { display_path, .. } | DirLocator::Ext4 { display_path, .. } => {
                display_path.clone()
            }
            DirLocator::Zip {
                archive, prefix, ..
            } => {
                if prefix.is_empty() {
                    archive.display().to_string()
                } else {
                    format!("{}!{prefix}", archive.display())
                }
            }
            DirLocator::Disk {
                partition_id,
                filesystem_path,
                ..
            } => {
                if filesystem_path.is_empty() {
                    partition_id.clone()
                } else {
                    filesystem_path.clone()
                }
            }
        }
    }

    /// Return the filename from a `DirHandle` as a string
    ///
    /// Example: `zip:test.zip!./test` returns `test`
    pub(crate) fn filename(&self) -> String {
        filename_from_display(&self.display_path())
    }

    /// Return the extension from a `DirHandle` as a string
    ///
    /// Example: `zip:test.zip!./test` returns empty string
    pub(crate) fn extension(&self) -> String {
        extension_from_filename(&self.filename())
    }

    /// Return the `Scheme` associated with the `DirHandle`
    pub(crate) fn scheme(&self) -> Scheme {
        match &self.locator {
            DirLocator::Host { .. } => Scheme::Host,
            DirLocator::Ntfs { .. } => Scheme::Ntfs,
            DirLocator::Ext4 { .. } => Scheme::Ext4,
            DirLocator::Zip { .. } => Scheme::Zip,
            DirLocator::Disk { format, .. } => match format {
                DiskFormat::Raw => Scheme::Raw,
                DiskFormat::Qcow => Scheme::Qcow,
                DiskFormat::Vhdx => Scheme::Vhdx,
                DiskFormat::Ewf => Scheme::Ewf,
            },
        }
    }
}

/// Result of a glob operation
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct GlobMatch {
    /// Glob match to a file
    pub(crate) handle: ItemHandle,
    /// Metadata associated with our file match
    pub(crate) meta: EntryMeta,
}

impl GlobMatch {
    /// Create a `GlobMatch` value
    pub(crate) fn new(handle: ItemHandle, meta: EntryMeta) -> Self {
        Self { handle, meta }
    }
}

/// Handle returned for one child of a directory listing
///
/// Files use `FileHandle`. Directories use `DirHandle`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) enum ItemHandle {
    /// A file handle to read data
    File(FileHandle),
    /// A directory handle to list additional files or directories
    Directory(DirHandle),
    /// Unsupported handle
    Unsupported(FileHandle),
}

impl ItemHandle {
    /// Return the path for the `ItemHandle`
    ///
    /// Includes the `Scheme` prefix
    pub(crate) fn display_path(&self) -> String {
        match self {
            Self::File(handle) | Self::Unsupported(handle) => handle.display_path(),
            Self::Directory(handle) => handle.display_path(),
        }
    }

    /// Return the `FileHandle` for the `ItemHandle`
    pub(crate) fn as_file(&self) -> Option<&FileHandle> {
        match self {
            Self::File(handle) => Some(handle),
            _ => None,
        }
    }

    /// Return the `DirHandle` for the `ItemHandle`
    pub(crate) fn as_directory(&self) -> Option<&DirHandle> {
        match self {
            Self::Directory(handle) => Some(handle),
            _ => None,
        }
    }
}

/// Directory value from a directory listing
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct DirEntry {
    /// Name of entry
    pub(crate) name: String,
    /// Handle to the file
    pub(crate) handle: ItemHandle,
    /// Metadata associated with our entry
    pub(crate) meta: EntryMeta,
    /// Timestamps associated with our entry
    pub(crate) times: Timestamp,
}

impl DirEntry {
    /// Create a `DirEntry` value
    pub(crate) fn new(
        name: impl Into<String>,
        handle: ItemHandle,
        meta: EntryMeta,
        times: Timestamp,
    ) -> Self {
        Self {
            name: name.into(),
            handle,
            meta,
            times,
        }
    }

    /// Determine if `ItemHandle` is a directory
    pub(crate) fn is_directory(&self) -> bool {
        matches!(self.handle, ItemHandle::Directory(_))
    }

    /// Determine if `ItemHandle` is a file
    pub(crate) fn is_file(&self) -> bool {
        matches!(self.handle, ItemHandle::File(_))
    }
}

/// Data return when we stat a file
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct EntryStat {
    /// Metadata associated with file
    pub(crate) meta: EntryMeta,
    /// Four timestamps associated with the file
    pub(crate) times: Timestamp,
}

/// Timestamps returned from the `Accessor`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Timestamp {
    /// Entry created timestamp
    pub(crate) created: String,
    /// Entry modified timestamp
    pub(crate) modified: String,
    /// Entry accessed timestamp
    pub(crate) accessed: String,
    /// Entry changed timestamp
    pub(crate) changed: String,
}

impl Default for Timestamp {
    fn default() -> Self {
        Self {
            created: String::from("1970-01-01T00:00:00.000Z"),
            modified: String::from("1970-01-01T00:00:00.000Z"),
            accessed: String::from("1970-01-01T00:00:00.000Z"),
            changed: String::from("1970-01-01T00:00:00.000Z"),
        }
    }
}
