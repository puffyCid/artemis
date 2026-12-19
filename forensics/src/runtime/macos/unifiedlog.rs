use crate::runtime::helper::string_arg;
use boa_engine::{Context, JsArgs, JsResult, JsValue};
use common::macos::LogValue;
use macos_unifiedlogs::{
    log_entry::LogEntry,
    logarchive::{visit_live_system, visit_logarchive},
};
use std::path::PathBuf;
use tracing::warn;

/// Expose Unified Log parsing to `BoaJS`
pub(crate) fn js_unified_log(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let input_path = string_arg(args, 0)?;

    let archive_path = if args.get_or_undefined(1).is_undefined() {
        None
    } else {
        Some(string_arg(args, 1)?)
    };

    // If user provides /var/db re-map to /private/var/db
    let path = if input_path.starts_with("/var") {
        format!("/private{input_path}")
    } else {
        input_path
    };

    let mut logs = Vec::new();
    let mut index = 0;
    if let Some(archive) = &archive_path {
        let status = visit_logarchive(&PathBuf::from(archive), |entry| {
            if entry.evidence.display().to_string() != path {
                return;
            }

            log_value(index, entry, &mut logs);
            index += 1;
        });
        if let Err(err) = status {
            warn!("Failed to parse Unified log archive at '{archive} - {path}': {err:?}");
        }
    } else {
        let status = visit_live_system(|entry| {
            if entry.evidence.display().to_string() != path {
                return;
            }

            log_value(index, entry, &mut logs);
            index += 1;
        });
        if let Err(err) = status {
            warn!("Failed to parse Unified log archive at '{path}': {err:?}");
        }
    }

    let results = serde_json::to_value(&logs).unwrap_or_default();
    let value = JsValue::from_json(&results, context)?;

    Ok(value)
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

#[cfg(test)]
mod tests {
    use crate::structs::toml::{OutputConfig, OutputDestination, OutputFormat};
    use crate::{
        output::manager::OutputManager, runtime::run::execute_script,
        structs::artifacts::runtime::script::JSScript,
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
    fn test_js_unified_log() {
        let test = "Ly8gLi4vLi4vYXJ0ZW1pcy1hcGkvc3JjL3V0aWxzL2Vycm9yLnRzCnZhciBFcnJvckJhc2UgPSBjbGFzcyBleHRlbmRzIEVycm9yIHsKICBjb25zdHJ1Y3RvcihuYW1lLCBtZXNzYWdlKSB7CiAgICBzdXBlcigpOwogICAgdGhpcy5uYW1lID0gbmFtZTsKICAgIHRoaXMubWVzc2FnZSA9IG1lc3NhZ2U7CiAgfQp9OwoKLy8gLi4vLi4vYXJ0ZW1pcy1hcGkvc3JjL21hY29zL2Vycm9ycy50cwp2YXIgTWFjb3NFcnJvciA9IGNsYXNzIGV4dGVuZHMgRXJyb3JCYXNlIHsKfTsKCi8vIC4uLy4uL2FydGVtaXMtYXBpL3NyYy9tYWNvcy91bmlmaWVkbG9ncy50cwpmdW5jdGlvbiBnZXRVbmlmaWVkTG9nKHBhdGgpIHsKICB0cnkgewogICAgY29uc3QgZGF0YSA9IGpzX3VuaWZpZWRfbG9nKHBhdGgsIHVuZGVmaW5lZCk7CiAgICByZXR1cm4gZGF0YTsKICB9IGNhdGNoIChlcnIpIHsKICAgIHJldHVybiBuZXcgTWFjb3NFcnJvcigiVU5JRklFRExPR1MiLCBgZmFpbGVkIHRvIHBhcnNlICR7cGF0aH06ICR7ZXJyfWApOwogIH0KfQovLyBodHRwczovL3Jhdy5naXRodWJ1c2VyY29udGVudC5jb20vcHVmZnljaWQvYXJ0ZW1pcy1hcGkvbWFzdGVyL3NyYy91dGlscy9lcnJvci50cwp2YXIgRXJyb3JCYXNlMiA9IGNsYXNzIGV4dGVuZHMgRXJyb3IgewogIGNvbnN0cnVjdG9yKG5hbWUsIG1lc3NhZ2UpIHsKICAgIHN1cGVyKCk7CiAgICB0aGlzLm5hbWUgPSBuYW1lOwogICAgdGhpcy5tZXNzYWdlID0gbWVzc2FnZTsKICB9Cn07CgovLyBodHRwczovL3Jhdy5naXRodWJ1c2VyY29udGVudC5jb20vcHVmZnljaWQvYXJ0ZW1pcy1hcGkvbWFzdGVyL3NyYy9maWxlc3lzdGVtL2Vycm9ycy50cwp2YXIgRmlsZUVycm9yID0gY2xhc3MgZXh0ZW5kcyBFcnJvckJhc2UyIHsKfTsKCi8vIGh0dHBzOi8vcmF3LmdpdGh1YnVzZXJjb250ZW50LmNvbS9wdWZmeWNpZC9hcnRlbWlzLWFwaS9tYXN0ZXIvc3JjL2ZpbGVzeXN0ZW0vZGlyZWN0b3J5LnRzCmFzeW5jIGZ1bmN0aW9uIHJlYWREaXIocGF0aCkgewogIHRyeSB7CiAgICBjb25zdCByZXN1bHQgPSBhd2FpdCBqc19yZWFkX2RpcihwYXRoKTsKICAgIHJldHVybiByZXN1bHQ7CiAgfSBjYXRjaCAoZXJyKSB7CiAgICByZXR1cm4gbmV3IEZpbGVFcnJvcigKICAgICAgIlJFQURfRElSIiwKICAgICAgYGZhaWxlZCB0byByZWFkIGRpcmVjdG9yeSAke3BhdGh9OiAke2Vycn1gLAogICAgKTsKICB9Cn0KCi8vIG1haW4udHMKYXN5bmMgZnVuY3Rpb24gbWFpbigpIHsKICBjb25zdCBwYXRoID0gIi92YXIvZGIvZGlhZ25vc3RpY3MvUGVyc2lzdCI7CiAgY29uc3QgeHByb3RlY3RfZW50cmllcyA9IFtdOwogIGNvbnN0IHJlc3VsdCA9IGF3YWl0IHJlYWREaXIocGF0aCk7CiAgaWYgKHJlc3VsdCBpbnN0YW5jZW9mIEVycm9yKSB7CiAgICByZXR1cm47CiAgfQoKICBmb3IgKGNvbnN0IGVudHJ5IG9mIHJlc3VsdCkgewogICAgaWYgKCFlbnRyeS5pc19maWxlKSB7CiAgICAgIGNvbnRpbnVlOwogICAgfQogICAgY29uc3QgcGVyc2lzdF9maWxlID0gZW50cnkuZmlsZW5hbWU7CiAgICBjb25zdCBwZXJzaXN0X2Z1bGxfcGF0aCA9IGAke3BhdGh9LyR7cGVyc2lzdF9maWxlfWA7CiAgICBjb25zdCBsb2dzID0gZ2V0VW5pZmllZExvZyhwZXJzaXN0X2Z1bGxfcGF0aCk7CiAgICBmb3IgKGxldCBsb2dfZW50cnkgPSAwOyBsb2dfZW50cnkgPCBsb2dzLmxlbmd0aDsgbG9nX2VudHJ5KyspIHsKICAgICAgaWYgKCFsb2dzW2xvZ19lbnRyeV0ubWVzc2FnZS50b0xvd2VyQ2FzZSgpLmluY2x1ZGVzKCJ4cHJvdGVjdCIpKSB7CiAgICAgICAgY29udGludWU7CiAgICAgIH0KICAgICAgeHByb3RlY3RfZW50cmllcy5wdXNoKGxvZ3NbbG9nX2VudHJ5XSk7CiAgICB9CiAgICBicmVhazsKICB9CiAgcmV0dXJuIHhwcm90ZWN0X2VudHJpZXM7Cn0KbWFpbigpOwo=";
        let mut output = output_options("runtime_unifiedlgo_test", "./tmp", true);
        let script = JSScript {
            name: String::from("xprotect_entries"),
            script: test.to_string(),
        };
        let _ = execute_script(&mut output, &script).unwrap();
    }
}
