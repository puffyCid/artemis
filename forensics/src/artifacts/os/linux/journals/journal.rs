use super::{
    error::JournalError,
    header::{IncompatFlags, JournalHeader},
    objects::{
        array::EntryArray,
        header::{ObjectHeader, ObjectType},
    },
};
use crate::{
    accessor::{access::Accessor, entry::handle::FileHandle, io::reader::AccessorReader},
    artifacts::os::linux::journals::objects::cache::ObjectCache,
    output::manager::OutputManager,
    structs::artifacts::os::linux::JournalOptions,
};
use common::linux::Journal;
use std::{collections::HashSet, io::Read};
use tracing::{debug, error};

/// Parse provided `Journal` file path. Will output results when finished. Use `parse_journal_file` if you want the results
pub(crate) fn parse_journal(
    accessor: &mut Accessor,
    file: &FileHandle,
    manager: &mut OutputManager,
    options: &JournalOptions,
) -> Result<(), JournalError> {
    let mut reader = match accessor.open_reader_handle(file) {
        Ok(result) => result,
        Err(err) => {
            error!(
                "Could not create reader for file {}: {err:?}",
                file.display_path()
            );
            return Err(JournalError::ReaderError);
        }
    };

    // We technically only need first 232 bytes but version 252 is 264 bytes in size
    let mut header_buff = [0; 264];
    if reader.read_exact(&mut header_buff).is_err() {
        error!("Could not read file header {}", file.display_path());
        return Err(JournalError::ReadError);
    }

    let header_result = JournalHeader::parse_header(&header_buff);
    let journal_header = match header_result {
        Ok((_, result)) => result,
        Err(_err) => {
            error!("Could not parser file header {}", file.display_path());
            return Err(JournalError::JournalHeader);
        }
    };

    let signature = 5211307194293375052;
    if journal_header.sig != signature {
        error!("Bad journal header signature {}", file.display_path());
        return Err(JournalError::JournalHeader);
    }

    let is_compact = journal_header
        .incompatible_flags
        .contains(&IncompatFlags::Compact);

    let mut cache = ObjectCache::new();
    get_entries(
        &mut reader,
        journal_header.entry_array_offset,
        is_compact,
        manager,
        options,
        file,
        &mut cache,
    )?;

    debug!("Cache count is '{}'", cache.len());

    Ok(())
}

/// Parse provided `Journal` file path. Returns parsed entries.
pub(crate) fn parse_journal_file(
    reader: &mut AccessorReader,
    file: &FileHandle,
) -> Result<Vec<Journal>, JournalError> {
    // We technically only need first 232 bytes but version 252 is 264 bytes in size
    let mut header_buff = [0; 264];
    if reader.read_exact(&mut header_buff).is_err() {
        error!("Could not read file header {}", file.display_path());
        return Err(JournalError::ReadError);
    }

    let header_result = JournalHeader::parse_header(&header_buff);
    let journal_header = match header_result {
        Ok((_, result)) => result,
        Err(_err) => {
            error!("Could not parse file header {}", file.display_path());
            return Err(JournalError::JournalHeader);
        }
    };

    let signature = 5211307194293375052;
    if journal_header.sig != signature {
        error!("Bad journal header signature {}", file.display_path());
        return Err(JournalError::JournalHeader);
    }

    let is_compact = journal_header
        .incompatible_flags
        .contains(&IncompatFlags::Compact);

    let mut offset = journal_header.entry_array_offset;
    // Track offsets to make sure we do not encounter infinite loops
    let mut offset_tracker: HashSet<u64> = HashSet::new();
    offset_tracker.insert(offset);

    let last_entry = 0;

    let mut entries = EntryArray {
        entries: Vec::new(),
        next_entry_array_offset: 0,
    };

    let mut cache = ObjectCache::new();
    while offset != last_entry {
        let object_header = ObjectHeader::parse_header(reader, offset)?;
        if object_header.obj_type != ObjectType::EntryArray {
            error!(
                "Did not get Entry Array type at entry_array_offset. Got: {:?}. Exiting for {}",
                object_header.obj_type,
                file.display_path()
            );
            break;
        }

        let entry_result =
            EntryArray::walk_all_entries(reader, &object_header.payload, is_compact, &mut cache);
        let mut entry_array = match entry_result {
            Ok((_, result)) => result,
            Err(_err) => {
                error!("Could not walk journal entries. Exiting early");
                break;
            }
        };

        entries.entries.append(&mut entry_array.entries);
        offset = entry_array.next_entry_array_offset;

        if offset_tracker.contains(&offset) {
            error!("Found recursive offset. Exiting now");
            break;
        }
    }

    let messages = EntryArray::parse_messages(&entries.entries, file);

    Ok(messages)
}

/// Loop through the `Journal` entries and get the data
fn get_entries(
    reader: &mut AccessorReader,
    array_offset: u64,
    is_compact: bool,
    manager: &mut OutputManager,
    options: &JournalOptions,
    evidence: &FileHandle,
    cache: &mut ObjectCache,
) -> Result<(), JournalError> {
    let mut offset = array_offset;
    let last_entry = 0;

    // Track offsets to make sure we do not encounter infinite loops
    let mut offset_tracker: HashSet<u64> = HashSet::new();
    offset_tracker.insert(offset);

    while offset != last_entry {
        let object_header = ObjectHeader::parse_header(reader, offset)?;
        if object_header.obj_type != ObjectType::EntryArray {
            error!(
                "Did not get Entry Array type at entry_array_offset. Got: {:?}. Exiting for {}",
                object_header.obj_type,
                evidence.display_path()
            );
            break;
        }

        let entry_result = EntryArray::walk_entries(
            reader,
            &object_header.payload,
            is_compact,
            manager,
            options,
            evidence,
            cache,
        );
        let next_offset = match entry_result {
            Ok((_, result)) => result,
            Err(_err) => {
                error!("Could not walk journal entries. Exiting early");
                break;
            }
        };
        offset = next_offset;
        if offset_tracker.contains(&offset) {
            error!("Found recursive offset. Exiting now");
            break;
        }

        offset_tracker.insert(offset);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{get_entries, parse_journal};
    use crate::{
        accessor::{access::Accessor, entry::handle::FileHandle},
        artifacts::os::linux::journals::{
            journal::parse_journal_file, objects::cache::ObjectCache,
        },
        output::manager::OutputManager,
        structs::{
            artifacts::os::linux::JournalOptions,
            toml::{OutputConfig, OutputDestination, OutputFormat},
        },
    };
    use std::path::PathBuf;

    fn output_options(name: &str, directory: &str, compress: bool) -> OutputManager {
        let config = OutputConfig {
            name: name.to_string(),
            directory: PathBuf::from(directory),
            format: OutputFormat::Jsonl,
            compress,
            endpoint_id: String::from("abcd"),
            destination: OutputDestination::Local,
            ..Default::default()
        };
        OutputManager::new(config).unwrap()
    }

    #[test]
    fn test_parse_journal() {
        let mut test_location = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        test_location.push("tests/test_data/linux/journal/user-1000@e755452aab34485787b6d73f3035fb8c-000000000000068d-0005ff8ae923c73b.journal");
        let mut output = output_options("journal_test", "./tmp", false);

        let mut accessor = Accessor::with_defaults();
        let file = FileHandle::host(test_location);
        parse_journal(
            &mut accessor,
            &file,
            &mut output,
            &JournalOptions { alt_dir: None },
        )
        .unwrap();
    }

    #[test]
    fn test_get_entries() {
        let mut test_location = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        test_location.push("tests/test_data/linux/journal/user-1000@e755452aab34485787b6d73f3035fb8c-000000000000068d-0005ff8ae923c73b.journal");

        let mut reader = Accessor::with_defaults()
            .open_reader(test_location.to_str().unwrap())
            .unwrap();
        let mut output = output_options("journal_test", "./tmp", false);
        get_entries(
            &mut reader,
            3738992,
            true,
            &mut output,
            &JournalOptions { alt_dir: None },
            &FileHandle::host(test_location),
            &mut ObjectCache::new(),
        )
        .unwrap();
    }

    #[test]
    fn test_parse_journal_file() {
        let mut test_location = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        test_location.push("tests/test_data/linux/journal/user-1000@e755452aab34485787b6d73f3035fb8c-000000000000068d-0005ff8ae923c73b.journal");
        let mut reader = Accessor::with_defaults()
            .open_reader(test_location.to_str().unwrap())
            .unwrap();
        let result = parse_journal_file(&mut reader, &FileHandle::host(test_location)).unwrap();
        assert_eq!(result.len(), 410);
    }

    #[test]
    fn test_parse_journal_bad_file() {
        let mut test_location = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        test_location.push("tests/test_data/linux/journal/bad_recursive.journal");
        let mut reader = Accessor::with_defaults()
            .open_reader(test_location.to_str().unwrap())
            .unwrap();
        let result = parse_journal_file(&mut reader, &FileHandle::host(test_location)).unwrap();
        assert_eq!(result.len(), 4);
    }

    #[test]
    fn test_parse_journal_bad() {
        let mut test_location = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        test_location.push("tests/test_data/linux/journal/bad_recursive.journal");
        let mut output = output_options("journal_test", "./tmp", false);
        let mut accessor = Accessor::with_defaults();

        parse_journal(
            &mut accessor,
            &FileHandle::host(test_location),
            &mut output,
            &JournalOptions { alt_dir: None },
        )
        .unwrap();
    }

    #[test]
    fn test_parse_journal_file_data_object_cache_size() {
        let mut test_location = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        test_location.push(
        "tests/test_data/linux/journal/user-1000@e755452aab34485787b6d73f3035fb8c-000000000000068d-0005ff8ae923c73b.journal",
    );

        let mut reader = Accessor::with_defaults()
            .open_reader(test_location.to_str().unwrap())
            .unwrap();

        let mut output = output_options("journal_test", "./tmp", false);
        let mut cache = ObjectCache::new();
        get_entries(
            &mut reader,
            3738992,
            true,
            &mut output,
            &JournalOptions { alt_dir: None },
            &FileHandle::host(test_location),
            &mut cache,
        )
        .unwrap();

        assert_eq!(cache.len(), 1392);
    }
}
