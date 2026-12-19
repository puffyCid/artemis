use crate::{
    artifacts::os::macos::error::MacArtifactError, structs::artifacts::os::macos::MacosSudoOptions,
};
use common::macos::LogValue;
use macos_unifiedlogs::{
    log_entry::LogEntry,
    logarchive::{visit_live_system, visit_logarchive},
};
use tracing::warn;

use std::path::PathBuf;

/// Grab sudo log entries in the Unified Log files
pub(crate) fn grab_sudo_logs(
    options: &MacosSudoOptions,
) -> Result<Vec<LogValue>, MacArtifactError> {
    let mut results = Vec::new();
    let mut index = 0;
    if let Some(path) = &options.logarchive_path {
        let status = visit_logarchive(&PathBuf::from(path), |entry| {
            filter_logs(index, entry, &mut results);
            index += 1;
        });

        if let Err(err) = status {
            warn!("Failed to parse Unified log archive at '{path}': {err:?}");
        }
        return Ok(results);
    }

    let status = visit_live_system(|entry| {
        filter_logs(index, entry, &mut results);
        index += 1;
    });

    if let Err(err) = status {
        warn!("Failed to parse Unified log: {err:?}");
    }

    Ok(results)
}

/// Filter Unified Log files to look for any entry with sudo command
fn filter_logs(index: usize, entry: &LogEntry<'_, '_>, results: &mut Vec<LogValue>) {
    if entry.process != Some("/usr/bin/sudo")
        || !entry.evidence.display().to_string().contains("Persist")
    {
        return;
    }

    let value = LogValue {
        index,
        subsystem: entry.subsystem.unwrap_or_default().to_string(),
        category: entry.category.unwrap_or_default().to_string(),
        thread_id: entry.thread_id,
        pid: entry.pid,
        euid: entry.euid,
        library: entry.library.unwrap_or_default().to_string(),
        library_uuid: entry.library_uuid.to_string(),
        activity_id: entry.activity_id,
        parent_activity_id: entry.parent_activity_id,
        timestamp: entry.timestamp().to_string(),
        time: entry.time,
        event_type: format!("{:?}", entry.event_type),
        log_type: format!("{:?}", entry.log_type),
        process: entry.process.unwrap_or_default().to_string(),
        process_uuid: entry.process_uuid.to_string(),
        message: entry.message().to_string(),
        raw_message: entry.raw_message().to_string(),
        boot_uuid: entry.boot_uuid.to_string(),
        timezone_name: entry.timezone_name.to_string(),
        message_flags: entry
            .message_flags
            .iter()
            .map(|flag| format!("{flag:?}"))
            .collect(),
        evidence: entry.evidence.display().to_string(),
    };

    results.push(value);
}

#[cfg(test)]
#[cfg(target_os = "macos")]
mod tests {
    use super::grab_sudo_logs;
    use crate::structs::artifacts::os::macos::MacosSudoOptions;

    #[test]
    fn test_grab_sudo_logs() {
        let options = MacosSudoOptions {
            logarchive_path: None,
        };
        let _ = grab_sudo_logs(&options).unwrap();
    }
}
