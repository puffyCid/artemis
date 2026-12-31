use crate::accessor::{
    cache::SourceCache,
    config::AccessorConfig,
    disk::{format::DiskFormat, source::DiskSource},
    entry::{
        handle::{DirEntry, DirHandle, EntryStat, FileHandle, GlobMatch},
        locator::{DirLocator, FileLocator, SourceId},
    },
    error::{AccessorError, AccessorResult},
    io::reader::AccessorReader,
    location::{loc::Location, path::InnerPath, scheme::Scheme},
    source::{
        dispatch::Source, ext4::Ext4Source, host::HostSource, ntfs::NtfsSource, zip::ZipSource,
    },
};
use std::path::{Path, PathBuf};

/// Resolve a parsed location to a [`SourceId`] and ensure the backend is cached
///
/// Used by one-shot APIs (`read_file`, `read_dir`, `globfs`, `open_reader`)
/// Returns the `SourceId` so callers can read `location.inner_path` against it
pub(crate) fn build_source(
    location: &Location,
    config: &AccessorConfig,
    cache: &mut SourceCache,
) -> AccessorResult<SourceId> {
    let source_id = source_id_from_location(location)?;
    ensure_source(&source_id, config, cache)?;

    Ok(source_id)
}

/// Open a backend for `source_id` if it is not already in the cache
pub(crate) fn ensure_source(
    source_id: &SourceId,
    config: &AccessorConfig,
    cache: &mut SourceCache,
) -> AccessorResult<()> {
    if cache.get(source_id).is_some() {
        return Ok(());
    }

    let source = match source_id {
        SourceId::Host => Source::Host(HostSource::new(config)),
        SourceId::Ntfs(drive) => Source::Ntfs(NtfsSource::new(config, *drive)?),
        SourceId::Ext4(path) => Source::Ext4(Ext4Source::new(config, path.clone())?),
        SourceId::Zip(path) => Source::Zip(ZipSource::new(config, path.clone())?),
        SourceId::Disk { format, path } => {
            Source::Disk(DiskSource::open(config, *format, path.clone())?)
        }
    };

    cache.insert(source_id.clone(), source);

    Ok(())
}

/// Derive the cache key from a parsed `Location` scheme and source fields
///
/// - `Host` → `SourceId::Host`
/// - `Zip` → `SourceId::Zip`
/// - `Ntfs` → `SourceId::Ntfs`
pub(crate) fn source_id_from_location(location: &Location) -> AccessorResult<SourceId> {
    match location.scheme {
        Scheme::Host => Ok(SourceId::Host),
        Scheme::Ntfs => {
            let source = location
                .source
                .as_ref()
                .ok_or_else(|| AccessorError::location("", "ntfs location missing drive source"))?;
            let drive =
                source.display().chars().next().ok_or_else(|| {
                    AccessorError::location("", "ntfs source missing drive letter")
                })?;
            Ok(SourceId::Ntfs(drive))
        }
        Scheme::Ext4 => {
            let source = location
                .source
                .as_ref()
                .ok_or_else(|| AccessorError::location("", "ext4 location missing device path"))?;
            Ok(SourceId::Ext4(source.as_path().to_path_buf()))
        }
        Scheme::Zip => {
            let source = location
                .source
                .as_ref()
                .ok_or_else(|| AccessorError::location("", "zip location missing archive path"))?;
            Ok(SourceId::Zip(source.as_path().to_path_buf()))
        }
        Scheme::Raw => disk_source_id(location, DiskFormat::Raw),
        Scheme::Qcow => disk_source_id(location, DiskFormat::Qcow),
        Scheme::Vhdx => disk_source_id(location, DiskFormat::Vhdx),
        Scheme::Ewf => disk_source_id(location, DiskFormat::Ewf),
    }
}

/// Return the `SourceId` from a disk image location
fn disk_source_id(location: &Location, format: DiskFormat) -> AccessorResult<SourceId> {
    let source = location.source.as_ref().ok_or_else(|| {
        AccessorError::location(
            "",
            format!("{} location missing image path", format.as_str()),
        )
    })?;

    Ok(SourceId::Disk {
        format,
        path: source.as_path().to_path_buf(),
    })
}

/// Derive `SourceId` from a handle produced by listing or glob
///
/// Allows `read_file_handle` or `read_dir_handle` to open the correct cached source
/// without walking the filesystem again
pub(crate) fn source_id_from_file_locator(locator: &FileLocator) -> AccessorResult<SourceId> {
    match locator {
        FileLocator::Host { .. } => Ok(SourceId::Host),
        FileLocator::Ntfs { drive, .. } => Ok(SourceId::Ntfs(*drive)),
        FileLocator::Ext4 { label, .. } => Ok(SourceId::Ext4(PathBuf::from(label))),
        FileLocator::Zip { archive, .. } => Ok(SourceId::Zip(archive.clone())),
        FileLocator::Disk { image, format, .. } => Ok(SourceId::Disk {
            format: *format,
            path: image.clone(),
        }),
    }
}

/// Look up an opened source or return `AccessorError::SourceNotOpen`
///
/// Two-step callers must call `open` first
fn source_from_cache<'a>(
    cache: &'a SourceCache,
    source_id: &SourceId,
) -> AccessorResult<&'a Source> {
    cache
        .get(source_id)
        .ok_or_else(|| AccessorError::SourceNotOpen {
            source_id: source_id.display(),
        })
}

/// Read a file relative to an already-open source using an inner path
pub(crate) fn read_file_on_source(
    cache: &SourceCache,
    source_id: &SourceId,
    inner: &InnerPath,
) -> AccessorResult<Vec<u8>> {
    source_from_cache(cache, source_id)?.read_file(inner)
}

/// List a directory relative to an already-open source
pub(crate) fn read_dir_on_source(
    cache: &SourceCache,
    source_id: &SourceId,
    inner: &InnerPath,
) -> AccessorResult<Vec<DirEntry>> {
    source_from_cache(cache, source_id)?.read_dir(inner)
}

/// Glob immediate children under `directory` within an already-open source
pub(crate) fn glob_on_source(
    cache: &SourceCache,
    source_id: &SourceId,
    directory: &InnerPath,
    pattern: &str,
) -> AccessorResult<Vec<GlobMatch>> {
    source_from_cache(cache, source_id)?.globfs(directory, pattern)
}

/// Read a file using a `FileHandle`, without reparsing a location string
pub(crate) fn read_file_handle_on_source(
    cache: &SourceCache,
    source_id: &SourceId,
    handle: &FileHandle,
) -> AccessorResult<Vec<u8>> {
    source_from_cache(cache, source_id)?.read_file_handle(handle)
}

/// Read a directory using a handle, without reparsing a location string
pub(crate) fn read_dir_handle_on_source(
    cache: &SourceCache,
    source_id: &SourceId,
    handle: &DirHandle,
) -> AccessorResult<Vec<DirEntry>> {
    source_from_cache(cache, source_id)?.read_dir_handle(handle)
}

/// Open a seekable reader using a handle, without reparsing a location string
pub(crate) fn open_reader_handle_on_source(
    cache: &SourceCache,
    source_id: &SourceId,
    handle: &FileHandle,
) -> AccessorResult<AccessorReader> {
    source_from_cache(cache, source_id)?.open_reader_handle(handle)
}

/// Open a seekable reader for an inner path on an already-open source
pub(crate) fn open_reader_on_source(
    cache: &SourceCache,
    source_id: &SourceId,
    inner: &InnerPath,
) -> AccessorResult<AccessorReader> {
    source_from_cache(cache, source_id)?.open_reader(inner)
}

/// Stat a path relative to an already-open source using an inner path
pub(crate) fn stat_on_source(
    cache: &SourceCache,
    source_id: &SourceId,
    inner: &InnerPath,
) -> AccessorResult<EntryStat> {
    source_from_cache(cache, source_id)?.stat(inner)
}

/// Stat a file using a `FileHandle`, without reparsing the location
pub(crate) fn stat_handle_on_source(
    cache: &SourceCache,
    source_id: &SourceId,
    handle: &FileHandle,
) -> AccessorResult<EntryStat> {
    source_from_cache(cache, source_id)?.stat_handle(handle)
}

/// Stat a directory using a `DirHandle`, without reparsing the location
pub(crate) fn stat_dir_handle_on_source(
    cache: &SourceCache,
    source_id: &SourceId,
    handle: &DirHandle,
) -> AccessorResult<EntryStat> {
    source_from_cache(cache, source_id)?.stat_dir_handle(handle)
}
/// Parse a relative inner path
///
/// Used after `open("host:")` or `open("zip:/path/archive.zip")`
/// Empty string means the source root (archive root for zip, `.` semantics for host)
///
/// Does not accept scheme prefixes or `!` container syntax — only paths within the source
pub(crate) fn parse_inner_path(inner: &str) -> AccessorResult<InnerPath> {
    // Empty string means we return the archive root
    if inner.is_empty() {
        return Ok(InnerPath::empty());
    }
    Ok(InnerPath::new(PathBuf::from(inner)))
}

/// Ensure a handle's locator matches the currently open source
///
/// Prevents reading a zip handle while `host:` is open, or a handle from one
/// archive while another zip source is open.
pub(crate) fn validate_file_handle_for_source(
    source_id: &SourceId,
    locator: &FileLocator,
) -> AccessorResult<()> {
    match (source_id, locator) {
        (SourceId::Host, FileLocator::Host { .. }) => Ok(()),
        (
            SourceId::Ntfs(drive),
            FileLocator::Ntfs {
                drive: handle_drive,
                ..
            },
        ) if drive == handle_drive => Ok(()),
        (
            SourceId::Zip(archive),
            FileLocator::Zip {
                archive: handle_archive,
                ..
            },
        ) if archive == handle_archive => Ok(()),
        (
            SourceId::Disk { format, path },
            FileLocator::Disk {
                format: handle_format,
                image,
                ..
            },
        ) if format == handle_format && path == image => Ok(()),
        (SourceId::Ext4(path), FileLocator::Ext4 { label, .. })
            if path.as_path() == Path::new(label) =>
        {
            Ok(())
        }
        _ => Err(AccessorError::invalid_handle(format!(
            "file handle does not belong to open source {}",
            source_id.display()
        ))),
    }
}

/// Return the `SourceId` from a `DirLocator`
pub(crate) fn source_id_from_dir_locator(locator: &DirLocator) -> AccessorResult<SourceId> {
    match locator {
        DirLocator::Host { .. } => Ok(SourceId::Host),
        DirLocator::Ntfs { drive, .. } => Ok(SourceId::Ntfs(*drive)),
        DirLocator::Ext4 { label, .. } => Ok(SourceId::Ext4(PathBuf::from(label))),
        DirLocator::Zip { archive, .. } => Ok(SourceId::Zip(archive.clone())),
        DirLocator::Disk { image, format, .. } => Ok(SourceId::Disk {
            format: *format,
            path: image.clone(),
        }),
    }
}

/// Ensure a handle's locator matches the currently open source
///
/// Prevents reading a zip handle while `host:` is open, or a handle from one
/// archive while another zip source is open.
pub(crate) fn validate_dir_handle_for_source(
    source_id: &SourceId,
    locator: &DirLocator,
) -> AccessorResult<()> {
    match (source_id, locator) {
        (SourceId::Host, DirLocator::Host { .. }) => Ok(()),
        (
            SourceId::Ntfs(drive),
            DirLocator::Ntfs {
                drive: handle_drive,
                ..
            },
        ) if drive == handle_drive => Ok(()),
        (
            SourceId::Zip(archive),
            DirLocator::Zip {
                archive: handle_archive,
                ..
            },
        ) if archive == handle_archive => Ok(()),
        (
            SourceId::Disk { format, path },
            DirLocator::Disk {
                format: handle_format,
                image,
                ..
            },
        ) if format == handle_format && path == image => Ok(()),
        (SourceId::Ext4(path), DirLocator::Ext4 { label, .. })
            if path.as_path() == Path::new(label) =>
        {
            Ok(())
        }
        _ => Err(AccessorError::invalid_handle(format!(
            "directory handle does not belong to open source {}",
            source_id.display()
        ))),
    }
}
