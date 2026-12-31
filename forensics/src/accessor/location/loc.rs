use crate::accessor::{
    error::{AccessorError, AccessorResult},
    location::{
        path::{InnerPath, SourcePath, is_absolute_host_path, is_host_path, is_relative_host_path},
        scheme::{Scheme, location_scheme, split_scheme_prefix},
    },
};
use std::path::PathBuf;
use tracing::info;

/// Parsed accessor location string
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Location {
    /// `Scheme` used to access the data
    pub(crate) scheme: Scheme,
    /// Optional source of the path
    pub(crate) source: Option<SourcePath>,
    /// Path to the data
    pub(crate) inner_path: InnerPath,
}

impl Location {
    /// Parse the provided input string into a `Location` structure
    pub(crate) fn parse(input: &str) -> AccessorResult<Self> {
        if input.is_empty() {
            return Err(AccessorError::location(input, "location cannot be empty"));
        }

        if let Some(scheme) = location_scheme(input) {
            return match scheme {
                Scheme::Host | Scheme::Ntfs => parse_schemed_location(input, None),
                Scheme::Zip => {
                    if let Some((source_part, inner_part)) = input.split_once('!') {
                        parse_schemed_location(source_part, Some(inner_part))
                    } else {
                        parse_schemed_location(input, None)
                    }
                }
                Scheme::Ext4 => {
                    if let Some((source_part, inner_part)) = input.split_once('!') {
                        let inner = inner_part.trim_start_matches(['/', '\\']);
                        parse_schemed_location(source_part, Some(inner))
                    } else {
                        parse_schemed_location(input, None)
                    }
                }
                Scheme::Raw | Scheme::Qcow | Scheme::Vhdx | Scheme::Ewf => {
                    parse_disk_location(input)
                }
            };
        }

        // If we do not have a location scheme
        // We try to represent the input as data on a live system
        if is_host_path(input) {
            return Ok(Self {
                scheme: Scheme::Host,
                source: None,
                inner_path: InnerPath::new(PathBuf::from(input)),
            });
        }

        Err(AccessorError::location(
            input,
            "expected an absolute host path or a scheme prefix such as host:, ntfs:, or zip:",
        ))
    }

    /// Parse just the source of the data into a `Location` structure
    pub(crate) fn parse_source(input: &str) -> AccessorResult<Self> {
        if input.is_empty() {
            return Err(AccessorError::location(input, "source cannot be empty"));
        }

        // Determine the scheme of the data
        // Can be ntfs, host, zip, or others
        if let Some((scheme, remainder)) = split_scheme_prefix(input) {
            let scheme_value = Scheme::parse(scheme)?;
            if scheme_value == Scheme::Host && !remainder.is_empty() {
                return Err(AccessorError::location(
                    input,
                    "host source must be written as host: with no trailing path",
                ));
            }
            let source = parse_source_path(scheme_value, remainder)?;
            return Ok(Self {
                scheme: scheme_value,
                source,
                inner_path: InnerPath::empty(),
            });
        }

        Err(AccessorError::location(
            input,
            "expected a source spec such as host:, ntfs:C:, or zip:/path/archive.zip",
        ))
    }

    /// Split a glob or read call input into location prefix and trailing pattern
    ///
    /// Example: `/var/log/*.log` -> (`/var/log/`, `*.log`)
    pub(crate) fn split_glob_pattern(input: &str) -> AccessorResult<(Self, String)> {
        // Check for disk images or container files
        // 'zip:test.zip!*' or in future 'raw:image.raw!/users/*/*.txt'
        if matches!(
            location_scheme(input),
            Some(
                Scheme::Zip
                    | Scheme::Raw
                    | Scheme::Qcow
                    | Scheme::Ext4
                    | Scheme::Vhdx
                    | Scheme::Ewf
            )
        ) && let Some((source_path, inner_glob)) = input.split_once('!')
        {
            let (directory, pattern) = Self::parse_glob_pattern(inner_glob)?;

            // If the user provides a glob path of "zip:test.zip!/"
            // Trim forward or backslash and just glob the root directory
            let directory = directory.trim_start_matches(['/', '\\']);
            let location_str = if directory.is_empty() {
                source_path.to_string()
            } else {
                format!("{source_path}!{directory}")
            };
            let location = Self::parse(&location_str)?;

            return Ok((location, pattern));
        }

        let (directory, pattern) = Self::parse_glob_pattern(input)?;
        let location = if directory.is_empty() {
            Self {
                scheme: Scheme::Host,
                source: None,
                inner_path: InnerPath::empty(),
            }
        } else if matches!(directory.as_str(), "\\" | "/") {
            Self {
                scheme: Scheme::Host,
                source: None,
                inner_path: InnerPath::new(PathBuf::from(&directory)),
            }
        } else {
            Self::parse(directory.trim_end_matches('/').trim_end_matches('\\'))?
        };

        Ok((location, pattern))
    }

    /// Parse the provided glob pattern
    pub(crate) fn parse_glob_pattern(input: &str) -> AccessorResult<(String, String)> {
        if input.is_empty() {
            return Err(AccessorError::location(input, "glob input cannot be empty"));
        }

        let glob_at = input
            .char_indices()
            .find(|(_, ch)| matches!(ch, '*' | '?' | '['))
            .map_or(input.len(), |(index, _)| index);

        let (location_part, pattern) = match input[..glob_at].rfind(['/', '\\']) {
            Some(0) if matches!(input.as_bytes().first(), Some(b'/' | b'\\')) => {
                (input[..1].to_string(), input[1..].to_string())
            }
            Some(sep) => (input[..sep].to_string(), input[sep + 1..].to_string()),
            None => (String::new(), input.to_string()),
        };

        info!("Parsed glob pattern is '{pattern}'. Path start is: {location_part}");
        // If the user provide a directory path but no pattern. Treat as a single glob
        if input.ends_with(['/', '\\']) && pattern.is_empty() {
            return Ok((location_part, String::from("*")));
        }

        if pattern.is_empty() {
            return Err(AccessorError::location(
                input,
                "empty glob pattern must contain a wildcard",
            ));
        }

        Ok((location_part, pattern))
    }
}

/// Parse `Scheme` prefix into a `Location` structure
fn parse_schemed_location(source_part: &str, inner_part: Option<&str>) -> AccessorResult<Location> {
    let (scheme, remainder) = split_scheme_prefix(source_part).ok_or_else(|| {
        AccessorError::location(
            source_part,
            "expected a scheme prefix such as host:, ntfs:, or zip:",
        )
    })?;

    let scheme = Scheme::parse(scheme)?;
    let source = parse_source_path(scheme, remainder)?;
    let inner_path = match inner_part {
        Some(value) => InnerPath::normalize_container_path(value)?,
        None => parse_inner_path(scheme, remainder)?,
    };

    Ok(Location {
        scheme,
        source,
        inner_path,
    })
}

/// Parse support disk image `Scheme` into a `Location` structure
///
/// The input `raw:/path/to/evidence.raw!Partition0:/Windows/System32/test.txt`
///
/// Returns `Scheme::Raw`, source path of `/path/to/evidence.raw`, and inner
/// path `Partition0:/Windows/System32/test.txt`
fn parse_disk_location(input: &str) -> AccessorResult<Location> {
    let (source_part, inner_part) = match input.split_once('!') {
        Some((source_part, inner_part)) => (source_part, Some(inner_part)),
        None => (input, None),
    };

    let mut location = parse_schemed_location(source_part, None)?;
    if let Some(inner_part) = inner_part {
        location.inner_path = disk_inner_path(inner_part)?;
    }

    Ok(location)
}

/// Return inner path of the disk image
fn disk_inner_path(value: &str) -> AccessorResult<InnerPath> {
    let trimmed = value.trim_start_matches(['/', '\\']);

    if trimmed.is_empty() {
        return Ok(InnerPath::empty());
    }

    Ok(InnerPath::new(PathBuf::from(trimmed)))
}

/// Determine the `SourcePath` based on `Scheme` and remaining path
fn parse_source_path(scheme: Scheme, remainder: &str) -> AccessorResult<Option<SourcePath>> {
    match scheme {
        Scheme::Host => Ok(None),
        Scheme::Ntfs => parse_raw_source(remainder, RawFileSystem::Ntfs),
        Scheme::Ext4 => {
            if remainder.is_empty() {
                return Err(AccessorError::location(
                    remainder,
                    "ext4 source requires an device path",
                ));
            }
            if !is_absolute_host_path(remainder) {
                return Err(AccessorError::location(
                    remainder,
                    "ext4 device must be absolute host paths",
                ));
            }
            Ok(Some(SourcePath::new(PathBuf::from(remainder))))
        }
        Scheme::Zip => {
            if remainder.is_empty() {
                return Err(AccessorError::location(
                    remainder,
                    "zip source requires an archive path",
                ));
            }
            if !is_absolute_host_path(remainder) {
                return Err(AccessorError::location(
                    remainder,
                    "zip archive paths must be absolute host paths",
                ));
            }
            Ok(Some(SourcePath::new(PathBuf::from(remainder))))
        }
        Scheme::Raw | Scheme::Qcow | Scheme::Vhdx | Scheme::Ewf => {
            if remainder.is_empty() || !is_absolute_host_path(remainder) {
                return Err(AccessorError::location(
                    remainder,
                    "Raw image paths must be absolute",
                ));
            }

            Ok(Some(SourcePath::new(PathBuf::from(remainder))))
        }
    }
}

/// Supported raw filesystem access
#[derive(Debug, PartialEq)]
enum RawFileSystem {
    /// Windows NTFS
    Ntfs,
}

/// Parse `SourcePath` if using raw access
fn parse_raw_source(remainder: &str, raw: RawFileSystem) -> AccessorResult<Option<SourcePath>> {
    if raw != RawFileSystem::Ntfs {
        return Err(AccessorError::RawAccessNotSupported {
            reason: format!("Unsupported raw filesystem: {raw:?}"),
        });
    }

    if remainder.is_empty() {
        return Err(AccessorError::location(
            remainder,
            "raw source requires a source such as ntfs:C:",
        ));
    }

    if is_absolute_host_path(remainder) {
        let drive = remainder
            .chars()
            .next()
            .ok_or_else(|| AccessorError::location(remainder, "ntfs path missing drive letter"))?;
        return Ok(Some(SourcePath::new(PathBuf::from(format!("{drive}:")))));
    }

    let drive = remainder
        .trim_end_matches(':')
        .chars()
        .next()
        .ok_or_else(|| AccessorError::location(remainder, "ntfs source requires a drive letter"))?;

    if !drive.is_ascii_alphabetic() {
        return Err(AccessorError::location(
            remainder,
            "ntfs source drive letter must be alphabetic",
        ));
    }

    Ok(Some(SourcePath::new(PathBuf::from(format!("{drive}:")))))
}

/// Attempt to extract the inner path of filesystem `Scheme`
fn parse_inner_path(scheme: Scheme, remainder: &str) -> AccessorResult<InnerPath> {
    match scheme {
        Scheme::Host => {
            if remainder.is_empty() {
                return Err(AccessorError::location(
                    remainder,
                    "host location requires a path",
                ));
            }
            Ok(InnerPath::new(PathBuf::from(remainder)))
        }
        Scheme::Ntfs => {
            if remainder.is_empty() {
                return Err(AccessorError::location(
                    remainder,
                    "ntfs location requires a path",
                ));
            }

            if is_relative_host_path(remainder) {
                return Err(AccessorError::location(
                    remainder,
                    "ntfs locations require an absolute path",
                ));
            }
            Ok(InnerPath::new(PathBuf::from(remainder)))
        }
        Scheme::Zip | Scheme::Raw | Scheme::Qcow | Scheme::Ext4 | Scheme::Vhdx | Scheme::Ewf => {
            Ok(InnerPath::empty())
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::accessor::{
        error::AccessorError,
        location::{
            loc::Location,
            path::{InnerPath, SourcePath},
            scheme::Scheme,
        },
    };
    use std::path::PathBuf;

    #[test]
    fn test_location() {
        let test = "zip:/data.zip!./home/test.txt";
        let result = Location::parse(test).unwrap();
        assert_eq!(result.scheme, Scheme::Zip);
        assert_eq!(
            result.inner_path.display().replace('\\', "/"),
            "home/test.txt"
        );
        assert_eq!(result.source.unwrap().display(), "/data.zip");
    }

    #[test]
    fn test_location_ntfs() {
        let test = "ntfs:C:\\home\\test.txt";
        let result = Location::parse(test).unwrap();
        assert_eq!(result.scheme, Scheme::Ntfs);
        assert_eq!(result.inner_path.display(), "C:\\home\\test.txt");
        assert_eq!(result.source.unwrap().display(), "C:");
    }

    #[test]
    fn test_location_tricky() {
        let test = "C:\\home\\ntfs:file!text.txt";
        let result = Location::parse(test).unwrap();
        assert_eq!(result.scheme, Scheme::Host);
        assert_eq!(result.inner_path.display(), "C:\\home\\ntfs:file!text.txt");
        assert!(result.source.is_none());
    }

    #[test]
    fn test_location_colon_in_path() {
        let test =
            "/home/dev/.local/share/gvfs-metadata/sftp:host=192.168.1.147,port=1739-9ea94643.log";
        let result = Location::parse(test).unwrap();
        assert_eq!(result.scheme, Scheme::Host);
        assert_eq!(
            result.inner_path.display(),
            "/home/dev/.local/share/gvfs-metadata/sftp:host=192.168.1.147,port=1739-9ea94643.log"
        );
        assert!(result.source.is_none());
    }

    #[test]
    fn test_location_exclamation_in_path() {
        let test = "/home/dev/.cache/vlc/art/artistalbum/singer/I like Music! /art";
        let result = Location::parse(test).unwrap();
        assert_eq!(result.scheme, Scheme::Host);
        assert_eq!(
            result.inner_path.display(),
            "/home/dev/.cache/vlc/art/artistalbum/singer/I like Music! /art"
        );
        assert!(result.source.is_none());
    }

    #[test]
    fn test_location_zip_exclamation_in_path() {
        let test = "zip:/file.zip!./home/dev/.cache/vlc/art/artistalbum/singer/I like Music! /art";
        let result = Location::parse(test).unwrap();
        assert_eq!(result.scheme, Scheme::Zip);
        assert_eq!(
            result.inner_path.as_path(),
            "home/dev/.cache/vlc/art/artistalbum/singer/I like Music! /art"
        );
        assert_eq!(result.source.unwrap().display(), "/file.zip");
    }

    #[test]
    fn test_location_exclamation_in_windows_mixed_path() {
        let test = "file.zip!\\home\\dev\\.cache/vlc/art/artistalbum/singer/I like Music! /art";
        let result = Location::parse(test).unwrap();
        assert_eq!(result.scheme, Scheme::Host);
        assert_eq!(
            result.inner_path.as_path(),
            "file.zip!\\home\\dev\\.cache/vlc/art/artistalbum/singer/I like Music! /art"
        );
        assert!(result.source.is_none());
    }

    #[test]
    fn test_location_neither_scheme_or_zip() {
        let test = "host:zip:/file.zip/Amcache.hve";
        let result = Location::parse(test).unwrap();
        assert_eq!(result.scheme, Scheme::Host);
        assert_eq!(
            result.inner_path.display(),
            "host:zip:/file.zip/Amcache.hve"
        );
        assert!(result.source.is_none());
    }

    #[test]
    fn test_location_not_a_zip() {
        let test = "host:/zip:file.zip/Amcache.hve";
        let result = Location::parse(test).unwrap();
        assert_eq!(result.scheme, Scheme::Host);
        assert_eq!(result.inner_path.display(), "/zip:file.zip/Amcache.hve");
        assert!(result.source.is_none());
    }

    #[test]
    fn test_location_host() {
        let test = "/etc/host";
        let result = Location::parse(test).unwrap();
        assert_eq!(result.scheme, Scheme::Host);
        assert_eq!(result.inner_path.display(), "/etc/host");
        assert!(result.source.is_none());
    }

    #[test]
    fn test_location_source() {
        let test = "zip:/home/test.zip";
        let result = Location::parse_source(test).unwrap();
        assert_eq!(result.source.unwrap().display(), "/home/test.zip");
        assert_eq!(result.scheme, Scheme::Zip);
    }

    #[test]
    fn test_location_glob() {
        let test = "/var/logs/*.log";
        let (result, pattern) = Location::split_glob_pattern(test).unwrap();
        assert!(result.source.is_none());
        assert_eq!(result.scheme, Scheme::Host);
        assert_eq!(pattern, "*.log");
    }

    #[test]
    fn test_location_empty() {
        let err = Location::parse("").unwrap_err();
        assert!(
            matches!(err, AccessorError::Location { reason,.. } if reason.contains("location cannot be empty"))
        );
    }

    #[test]
    fn test_location_glob_windows_nested() {
        let (loc, pattern) = Location::split_glob_pattern(r"C:\Users\*\NTUSER*").unwrap();
        assert_eq!(loc.scheme, Scheme::Host);
        assert_eq!(loc.inner_path.display(), r"C:\Users");
        assert_eq!(pattern, r"*\NTUSER*");
    }

    #[test]
    fn test_location_glob_exact_path() {
        let (loc, pattern) = Location::split_glob_pattern("zip:/test.zip!var/log/wtmp").unwrap();
        assert_eq!(
            loc.source.unwrap(),
            SourcePath::new(PathBuf::from("/test.zip"))
        );
        assert_eq!(loc.scheme, Scheme::Zip);
        assert!(loc.inner_path.display().contains("var"));
        assert_eq!(pattern, "wtmp");
    }

    #[test]
    fn test_location_glob_exact_root_child() {
        let (loc, pattern) = Location::split_glob_pattern("/wtmp").unwrap();
        assert_eq!(loc.scheme, Scheme::Host);
        assert_eq!(loc.inner_path.display(), "/");
        assert_eq!(pattern, "wtmp");
    }

    #[test]
    fn test_location_glob_exact_backslash_root_child() {
        let (loc, pattern) = Location::split_glob_pattern(r"\wtmp").unwrap();
        assert_eq!(loc.scheme, Scheme::Host);
        assert_eq!(loc.inner_path.display(), r"\");
        assert_eq!(pattern, "wtmp");
    }

    #[test]
    fn test_parse_glob_pattern_exact_relative() {
        let (directory, pattern) = Location::parse_glob_pattern("wtmp").unwrap();
        assert!(directory.is_empty());
        assert_eq!(pattern, "wtmp");
    }

    #[test]
    fn test_location_glob_exact_windows_path() {
        let (loc, pattern) =
            Location::split_glob_pattern(r"C:\Windows\System32\config\SAM").unwrap();
        assert_eq!(loc.scheme, Scheme::Host);
        assert_eq!(loc.inner_path.display(), r"C:\Windows\System32\config");
        assert_eq!(pattern, "SAM");
    }

    #[test]
    fn test_glob_root() {
        let (loc, pattern) = Location::split_glob_pattern("/").unwrap();
        assert_eq!(pattern, "*");
        assert_eq!(loc.inner_path.display(), "/");
    }

    #[test]
    fn test_glob_zip_root() {
        let err = Location::split_glob_pattern("zip:/test.zip!").unwrap_err();
        assert!(
            matches!(err, AccessorError::Location { input, reason } if input == "" && reason == "glob input cannot be empty")
        );
    }

    #[test]
    fn test_glob_zip_root_path() {
        let (loc, pattern) = Location::split_glob_pattern("zip:/test.zip!/").unwrap();
        assert_eq!(pattern, "*");
        assert_eq!(loc.scheme, Scheme::Zip);
        assert_eq!(loc.inner_path, InnerPath::new(PathBuf::from("")));
    }

    #[test]
    fn test_glob_zip_folder() {
        let (loc, pattern) = Location::split_glob_pattern("zip:/test.zip!var/log/").unwrap();
        assert_eq!(pattern, "*");
        assert!(loc.inner_path.display().contains("var"));
        assert_eq!(loc.scheme, Scheme::Zip);
    }

    #[test]
    fn test_glob_folder() {
        let (loc, pattern) = Location::split_glob_pattern("C:\\Windows\\System32\\").unwrap();
        assert_eq!(pattern, "*");
        assert_eq!(loc.inner_path.display(), "C:\\Windows\\System32");
    }

    #[test]
    fn test_ntfs_glob_exclamation() {
        let test = "ntfs:C:\\Users\\file!name*";
        let (loc, pattern) = Location::split_glob_pattern(test).unwrap();
        assert_eq!(loc.inner_path.display(), "C:\\Users");
        assert_eq!(pattern, "file!name*");
        assert_eq!(loc.scheme, Scheme::Ntfs);
        assert_eq!(loc.source.unwrap().display(), "C:");
    }

    #[test]
    fn test_location_host_escape_with_exclamation() {
        let test = "host:/home/dev/.cache/vlc/art/artistalbum/singer/I like Music! /art";
        let result = Location::parse(test).unwrap();
        assert_eq!(result.scheme, Scheme::Host);
        assert_eq!(
            result.inner_path.display(),
            "/home/dev/.cache/vlc/art/artistalbum/singer/I like Music! /art"
        );
        assert!(result.source.is_none());
    }

    #[test]
    fn test_location_relative_zipfile_bang_is_host() {
        let test = "zipfile!foo.txt";
        let result = Location::parse(test).unwrap();
        assert_eq!(result.scheme, Scheme::Host);
        assert_eq!(result.inner_path.display(), "zipfile!foo.txt");
    }

    #[test]
    fn test_location_hostsomething_is_host() {
        let test = "hostsomething:foo";
        let result = Location::parse(test).unwrap();
        assert_eq!(result.scheme, Scheme::Host);
        assert_eq!(result.inner_path.display(), "hostsomething:foo");
    }

    #[test]
    fn test_glob_windows_bang_is_host() {
        let (loc, pattern) = Location::split_glob_pattern("C:\\home\\ntfs:file!text*").unwrap();
        assert_eq!(loc.scheme, Scheme::Host);
        assert_eq!(loc.inner_path.display(), "C:\\home");
        assert_eq!(pattern, "ntfs:file!text*");
    }

    #[test]
    fn test_ntfs_exclamation() {
        let test = "ntfs:C:\\Users\\file!name.txt";
        let result = Location::parse(test).unwrap();
        assert_eq!(result.scheme, Scheme::Ntfs);
        assert_eq!(result.inner_path.display(), "C:\\Users\\file!name.txt");
        assert_eq!(result.source.unwrap().display(), "C:");
    }

    #[test]
    fn test_parse_source_zip_exclamation_in_name() {
        let result = Location::parse_source("zip:/tmp/weird!name.zip").unwrap();
        assert_eq!(result.scheme, Scheme::Zip);
        assert_eq!(result.source.unwrap().display(), "/tmp/weird!name.zip");
        assert!(result.inner_path.is_empty());
    }

    #[test]
    fn test_parse_source_zip_location_is_literal_name() {
        let result = Location::parse_source("zip:/file.zip!inner").unwrap();
        assert_eq!(result.source.unwrap().display(), "/file.zip!inner");
        assert!(result.inner_path.is_empty());
    }

    #[test]
    fn test_zip_space() {
        let result = Location::parse("zip:/file.zip!./inner.txt ").unwrap();
        assert_eq!(result.scheme, Scheme::Zip);
        assert_eq!(result.inner_path.display(), "inner.txt ");
        assert_eq!(result.source.unwrap().display(), "/file.zip");
    }

    #[test]
    fn test_relative_scheme_lookalike_is_host() {
        for test in [
            "host:foo",
            "ntfs:foo",
            "zip:data.zip",
            "zip:data.zip!entry.txt",
            "raw:image.raw",
        ] {
            let result = Location::parse(test).unwrap();

            assert_eq!(result.scheme, Scheme::Host, "{test}");
            assert_eq!(result.inner_path.display(), test, "{test}");
            assert!(result.source.is_none(), "{test}");
        }
    }

    #[test]
    fn test_host_and_zip_require_absolute_remainder() {
        let host = Location::parse("host:/etc/passwd").unwrap();
        assert_eq!(host.scheme, Scheme::Host);
        assert_eq!(host.inner_path.display(), "/etc/passwd");

        let zip = Location::parse("zip:/tmp/data.zip!./home/test.txt").unwrap();
        assert_eq!(zip.scheme, Scheme::Zip);
        assert_eq!(zip.source.unwrap().display(), "/tmp/data.zip");

        let unc = Location::parse(r"host:\\server\share\file.txt").unwrap();
        assert_eq!(unc.scheme, Scheme::Host);
        assert_eq!(unc.inner_path.display(), r"\\server\share\file.txt");
    }

    #[test]
    fn test_parse_source_zip_relative_archive_is_error() {
        let err = Location::parse_source("zip:file.zip").unwrap_err();

        assert!(matches!(
            err,
            AccessorError::Location { reason, .. } if reason.contains("absolute")
        ));
    }

    #[test]
    fn test_location_raw_image_only() {
        let result = Location::parse("raw:/tmp/image.raw").unwrap();
        assert_eq!(result.scheme, Scheme::Raw);
        assert_eq!(result.source.unwrap().display(), "/tmp/image.raw");
        assert!(result.inner_path.is_empty());
    }

    #[test]
    fn test_location_raw_partition_path() {
        let result = Location::parse("raw:/tmp/image.raw!Partition0:hello\\file.txt").unwrap();
        assert_eq!(result.scheme, Scheme::Raw);
        assert_eq!(result.source.unwrap().display(), "/tmp/image.raw");
        assert_eq!(result.inner_path.display(), "Partition0:hello\\file.txt");
    }

    #[test]
    fn test_glob_raw_partition_directory() {
        let (loc, pattern) =
            Location::split_glob_pattern("raw:/tmp/image.raw!hello/*.txt").unwrap();
        assert_eq!(pattern, "*.txt");
        assert_eq!(loc.scheme, Scheme::Raw);
        assert_eq!(loc.source.unwrap().display(), "/tmp/image.raw");
        assert_eq!(loc.inner_path.display(), "hello");
    }

    #[test]
    fn test_parse_source_raw_absolute() {
        let result = Location::parse_source("raw:/tmp/image.raw").unwrap();
        assert_eq!(result.scheme, Scheme::Raw);
        assert_eq!(result.source.unwrap().display(), "/tmp/image.raw");
        assert!(result.inner_path.is_empty());
    }

    #[test]
    fn test_parse_source_raw_relative_is_error() {
        let err = Location::parse_source("raw:image.raw").unwrap_err();
        assert!(matches!(
            err,
            AccessorError::Location { reason, .. } if reason.contains("absolute")
        ));
    }

    #[test]
    fn test_location_qcow_partition_path() {
        let result = Location::parse("qcow:/tmp/image.qcow!Partition0:hello\\file.txt").unwrap();

        assert_eq!(result.scheme, Scheme::Qcow);
        assert_eq!(result.source.unwrap().display(), "/tmp/image.qcow");
        assert_eq!(result.inner_path.display(), "Partition0:hello\\file.txt");
    }

    #[test]
    fn test_location_qcow2_alias() {
        let result = Location::parse("qcow2:/tmp/image.qcow2").unwrap();

        assert_eq!(result.scheme, Scheme::Qcow);
        assert_eq!(result.source.unwrap().display(), "/tmp/image.qcow2");
        assert!(result.inner_path.is_empty());
    }

    #[test]
    fn test_glob_qcow_partition_directory() {
        let (loc, pattern) =
            Location::split_glob_pattern("qcow:/tmp/image.qcow!hello/*.txt").unwrap();

        assert_eq!(pattern, "*.txt");
        assert_eq!(loc.scheme, Scheme::Qcow);
        assert_eq!(loc.source.unwrap().display(), "/tmp/image.qcow");
        assert_eq!(loc.inner_path.display(), "hello");
    }

    #[test]
    fn test_glob_vhdx_partition_directory() {
        let (loc, pattern) =
            Location::split_glob_pattern("vhdx:/tmp/ntfs.vhdx!hello/*.txt").unwrap();

        assert_eq!(pattern, "*.txt");
        assert_eq!(loc.scheme, Scheme::Vhdx);
        assert_eq!(loc.source.unwrap().display(), "/tmp/ntfs.vhdx");
        assert_eq!(loc.inner_path.display(), "hello");
    }

    #[test]
    fn test_parse_source_qcow_relative_is_error() {
        let err = Location::parse_source("qcow:image.qcow").unwrap_err();

        assert!(matches!(
            err,
            AccessorError::Location { reason, .. } if reason.contains("absolute")
        ));
    }

    #[test]
    fn test_location_ext4() {
        let test = "ext4:/data/test.raw!/test/hello.txt";
        let result = Location::parse(test).unwrap();
        assert_eq!(result.scheme, Scheme::Ext4);
        assert_eq!(
            result.inner_path.display().to_string().replace("\\", "/"),
            "test/hello.txt"
        );
        assert_eq!(result.source.unwrap().display(), "/data/test.raw");

        let root = Location::parse("ext4:/data/test.raw").unwrap();
        assert!(root.inner_path.is_empty());

        let source = Location::parse_source("ext4:/data/test.raw").unwrap();
        assert_eq!(source.scheme, Scheme::Ext4);
        assert!(source.inner_path.is_empty());
        assert_eq!(source.source.unwrap().display(), "/data/test.raw");
    }

    #[test]
    fn test_location_ext4_relative_rejected() {
        assert!(Location::parse_source("ext4:test.raw").is_err());
    }

    #[test]
    fn test_ext4_glob_splits_at_the_bang() {
        let (location, pattern) =
            Location::split_glob_pattern("ext4:/data/test.raw!/test/*").unwrap();

        assert_eq!(location.scheme, Scheme::Ext4);
        assert_eq!(location.inner_path.display(), "test");
        assert_eq!(pattern, "*");

        let (root, pattern) = Location::split_glob_pattern("ext4:/data/test.raw!/*").unwrap();
        assert!(root.inner_path.is_empty());
        assert_eq!(pattern, "*");
    }

    #[test]
    fn test_location_ewf_partition_path() {
        let result = Location::parse("ewf:/tmp/image.E01!Partition0:hello\\file.txt").unwrap();

        assert_eq!(result.scheme, Scheme::Ewf);
        assert_eq!(result.source.unwrap().display(), "/tmp/image.E01");
        assert_eq!(result.inner_path.display(), "Partition0:hello\\file.txt");
    }

    #[test]
    fn test_glob_ewf_partition_directory() {
        let (loc, pattern) =
            Location::split_glob_pattern("ewf:/tmp/image.E01!hello/*.txt").unwrap();

        assert_eq!(pattern, "*.txt");
        assert_eq!(loc.scheme, Scheme::Ewf);

        assert_eq!(loc.source.unwrap().display(), "/tmp/image.E01");
        assert_eq!(loc.inner_path.display(), "hello");
    }

    #[test]
    fn test_parse_source_ewf_relative_is_error() {
        let err = Location::parse_source("ewf:image.E01").unwrap_err();

        assert!(matches!(
            err,
            AccessorError::Location { reason, .. } if reason.contains("absolute")
        ));
    }
}
