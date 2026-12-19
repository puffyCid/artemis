use crate::{
    artifacts::os::macos::error::MacArtifactError,
    output::{manager::OutputManager, record::serialize_records_to_stream},
    structs::artifacts::os::macos::UnifiedLogsOptions,
};
use common::macos::LogValue;
use macos_unifiedlogs::{
    log_entry::LogEntry,
    logarchive::{visit_live_system, visit_logarchive},
};
use std::path::PathBuf;
use tracing::{error, warn};

/// Use the provided strings, shared strings, timesync data to parse the Unified Log data at provided path.
pub(crate) fn grab_logs(
    options: &UnifiedLogsOptions,
    manager: &mut OutputManager,
) -> Result<(), MacArtifactError> {
    let limit = 1000;
    let mut results = Vec::with_capacity(limit);
    let mut index = 0;
    if let Some(path) = &options.logarchive_path {
        let status = visit_logarchive(&PathBuf::from(path), |entry| {
            let evidence = entry.evidence.display().to_string();
            if !options.sources.is_empty()
                && !options.sources.iter().any(|value| evidence.contains(value))
            {
                return;
            }
            log_value(index, entry, &mut results);
            index += 1;
            if results.len() >= limit {
                output_logs(manager, options, std::mem::take(&mut results));
                results.clear();
            }
        });

        if let Err(err) = status {
            warn!("Failed to parse Unified log archive at '{path}': {err:?}");
        }

        if !results.is_empty() {
            output_logs(manager, options, std::mem::take(&mut results));
        }

        return Ok(());
    }

    let status = visit_live_system(|entry| {
        let evidence = entry.evidence.display().to_string();
        if !options.sources.is_empty()
            && !options.sources.iter().any(|value| evidence.contains(value))
        {
            return;
        }
        log_value(index, entry, &mut results);
        index += 1;
        if results.len() >= limit {
            output_logs(manager, options, std::mem::take(&mut results));
            results.clear();
        }
    });

    if let Err(err) = status {
        warn!("Failed to parse Unified log archive: {err:?}");
    }

    if !results.is_empty() {
        output_logs(manager, options, std::mem::take(&mut results));
    }

    Ok(())
}

/// Store Unified Log values
fn log_value(index: usize, entry: &LogEntry<'_, '_>, results: &mut Vec<LogValue>) {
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

/// Output the Unified Log results
fn output_logs(manager: &mut OutputManager, params: &UnifiedLogsOptions, entries: Vec<LogValue>) {
    let mut records = match serialize_records_to_stream(entries) {
        Ok(results) => results,
        Err(err) => {
            error!("Failed to serialize unifiedlogs: {err:?}");
            return;
        }
    };

    let artifact_name = "unifiedlogs";
    if let Err(err) = manager.write_artifact(artifact_name, params, &mut records) {
        error!("Failed to output unifiedlogs: {err:?}");
    }
}

#[cfg(test)]
#[cfg(target_os = "macos")]
mod tests {
    use super::grab_logs;
    use crate::structs::toml::{OutputConfig, OutputDestination, OutputFormat};
    use crate::{
        output::manager::OutputManager, structs::artifacts::os::macos::UnifiedLogsOptions,
    };
    use std::path::PathBuf;

    fn output_options(name: &str, directory: &str, compress: bool) -> OutputConfig {
        OutputConfig {
            name: name.to_string(),
            directory: PathBuf::from(directory),
            format: OutputFormat::Csv,
            compress,
            endpoint_id: String::from("abcd"),
            destination: OutputDestination::Local,
            ..Default::default()
        }
    }

    #[test]
    fn test_grab_logs() {
        let sources = vec![String::from("Special")];
        let output = output_options("unified_log_test", "./tmp", false);
        let mut manage = OutputManager::new(output).unwrap();

        grab_logs(
            &UnifiedLogsOptions {
                logarchive_path: None,
                sources,
            },
            &mut manage,
        )
        .unwrap();
    }
}
