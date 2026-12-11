/**
 * macOS `FsEvent` data track changes to files on a system (similar to `UsnJrnl`)
 * Resides at `/System/Volumes/Data/.fseventsd/` or `/.fseventsd` on older systems
 *
 * References:
 *   `https://github.com/libyal/dtformats/blob/main/documentation/MacOS%20File%20System%20Events%20Disk%20Log%20Stream%20format.asciidoc`
 *   `http://www.osdfcon.org/presentations/2017/Ibrahim-Understanding-MacOS-File-Ststem-Events-with-FSEvents-Parser.pdf`
 *
 * Other Parsers:
 *   `https://github.com/Velocidex/velociraptor`
 */
use crate::{
    accessor::{
        access::Accessor,
        entry::handle::{FileHandle, Timestamp},
    },
    artifacts::os::macos::fsevents::{
        error::{FsEventsError, FsEventsResult},
        file::parse_fsevents_bytes,
        record::RawFsEvent,
    },
    output::{manager::OutputManager, record::serialize_records_to_stream},
    structs::artifacts::os::macos::FseventsOptions,
};
use common::{files::EntryKind, macos::FsEvents};
use tracing::warn;

/// Grab and parse all `FsEvents` files
pub(crate) fn grab_fsevents(
    options: &FseventsOptions,
    manager: &mut OutputManager,
) -> FsEventsResult<()> {
    let paths = if let Some(alt_path) = &options.alt_file {
        vec![alt_path.as_str()]
    } else {
        vec!["/System/Volumes/Data/.fseventsd/*", "/.fseventsd/*"]
    };

    let mut accessor = Accessor::with_defaults();
    for pattern in paths {
        let files = match accessor.globfs(pattern) {
            Ok(result) => result,
            Err(err) => {
                warn!("Could not glob FsEvents path '{pattern}': {err:?}");
                continue;
            }
        };

        for entry in files {
            if entry.meta.kind != EntryKind::File || entry.meta.filename == "fseventsd-uuid" {
                continue;
            }

            let Some(handle) = entry.handle.as_file() else {
                continue;
            };

            if let Err(err) = parse_and_output(&mut accessor, handle, manager, options) {
                warn!(
                    "Could not process FSEvents file '{}': {err}",
                    handle.display_path()
                );
            }
        }
    }

    Ok(())
}

/// Parse a single `FsEvent` file and return the records
///
/// Used for `BoaJS` runtime
pub(crate) fn grab_fsevents_records(path: &str) -> FsEventsResult<Vec<FsEvents>> {
    let mut accessor = Accessor::with_defaults();
    let matches = accessor
        .globfs(path)
        .map_err(|err| FsEventsError::io(path, err))?;

    let Some(entry) = matches.first() else {
        warn!("No FsEvents files matched '{path}'");
        return Ok(Vec::new());
    };

    let Some(handle) = entry.handle.as_file() else {
        warn!("FsEvents match '{path}' was not a file");
        return Ok(Vec::new());
    };

    let (raw, evidence) = parse_fsevent(&mut accessor, handle)?;

    Ok(attach_evidence(raw, evidence))
}

/// Parse the `FsEvent` file and output the results
fn parse_and_output(
    accessor: &mut Accessor,
    handle: &FileHandle,
    manager: &mut OutputManager,
    options: &FseventsOptions,
) -> FsEventsResult<()> {
    let path = handle.display_path();
    let (raw, evidence) = parse_fsevent(accessor, handle)?;
    let entries = attach_evidence(raw, evidence);

    output_fsevents(entries, manager, options, &path)
}

/// Parse the `FsEvent` file and return parsed entries
fn parse_fsevent(
    accessor: &mut Accessor,
    handle: &FileHandle,
) -> FsEventsResult<(Vec<RawFsEvent>, EvidenceMeta)> {
    let path = handle.display_path();

    // FsEvent entries do not have any timestamps
    // So we just stat the source and use those
    // It can help a little bit
    // For example it can provide possible time ranges based on the FsEvent flags
    let times = match accessor.stat_handle(handle) {
        Ok(stat) => stat.times,
        Err(err) => {
            warn!("Could not stat FsEvents file '{path}': {err:?}");
            Timestamp::default()
        }
    };

    let bytes = accessor
        .read_file_handle(handle)
        .map_err(|err| FsEventsError::io(&path, err))?;

    let raw = parse_fsevents_bytes(bytes, &path)?;

    Ok((
        raw,
        EvidenceMeta {
            path,
            created: times.created,
            modified: times.modified,
            changed: times.changed,
            accessed: times.accessed,
        },
    ))
}

/// Metadata associated with the `FsEvent` file
struct EvidenceMeta {
    /// Path to the `FsEvent`
    path: String,
    /// When the `FsEvent` file was created
    created: String,
    /// When the `FsEvent` file was modified
    modified: String,
    /// When the `FsEvent` file was changed
    changed: String,
    /// When the `FsEvent` file was accessed
    accessed: String,
}

/// Attach the evidence metadata to the `RawFsEvent` and return array of `FsEvents`
fn attach_evidence(raw: Vec<RawFsEvent>, evidence: EvidenceMeta) -> Vec<FsEvents> {
    raw.into_iter()
        .map(|record| FsEvents {
            flags: record.flags,
            path: record.path,
            node: record.node,
            event_id: record.event_id,
            evidence: evidence.path.clone(),
            evidence_created: evidence.created.clone(),
            evidence_modified: evidence.modified.clone(),
            evidence_changed: evidence.changed.clone(),
            evidence_accessed: evidence.accessed.clone(),
        })
        .collect()
}

/// Output `FsEvents` values
fn output_fsevents(
    entries: Vec<FsEvents>,
    manager: &mut OutputManager,
    options: &FseventsOptions,
    path: &str,
) -> FsEventsResult<()> {
    if entries.is_empty() {
        return Ok(());
    }

    let mut records =
        serialize_records_to_stream(entries).map_err(|err| FsEventsError::serialize(path, err))?;

    manager
        .write_artifact("fsevents", options, &mut records)
        .map_err(|err| FsEventsError::output(path, err))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{
        artifacts::os::macos::fsevents::parser::{grab_fsevents, grab_fsevents_records},
        output::manager::OutputManager,
        structs::{
            artifacts::os::macos::FseventsOptions,
            toml::{OutputConfig, OutputDestination, OutputFormat},
        },
    };
    use std::path::PathBuf;

    fn output_options(name: &str, directory: &str) -> OutputConfig {
        OutputConfig {
            name: name.to_string(),
            directory: PathBuf::from(directory),
            format: OutputFormat::Discard,
            compress: false,
            endpoint_id: String::from("abcd"),
            destination: OutputDestination::Local,
            ..Default::default()
        }
    }

    #[test]
    fn test_grab_fsevents_records() {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push("tests/test_data/macos/fsevents/DLS2/0000000000027d79");

        let results = grab_fsevents_records(path.to_str().unwrap()).unwrap();
        assert_eq!(results.len(), 736);
        assert!(!results[0].evidence.is_empty());
        assert_ne!(results[0].evidence_modified, "1970-01-01T00:00:00.000Z");
    }

    #[test]
    fn test_grab_fsevents_alt_dir() {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push("tests/test_data/macos/fsevents/DLS2/");

        let output = output_options("fsevents_test", "./tmp");
        let mut manager = OutputManager::new(output).unwrap();
        grab_fsevents(
            &FseventsOptions {
                alt_file: Some(path.display().to_string()),
            },
            &mut manager,
        )
        .unwrap();
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn test_grab_fsevents() {
        let output = output_options("fsevents_test", "./tmp");
        let mut manage = OutputManager::new(output).unwrap();
        grab_fsevents(&FseventsOptions { alt_file: None }, &mut manage).unwrap();
    }
}
