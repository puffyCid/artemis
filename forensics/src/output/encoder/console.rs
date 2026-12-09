use crate::output::{
    context::ArtifactContext,
    encoder::{artifact_encoder::ArtifactEncoder, metadata::append_metadata},
    error::OutputResult,
    record::RecordStream,
};
use std::io::Write;

/// Encoder for Console data
#[derive(Debug, PartialEq)]
pub(crate) struct ConsoleEncoder;

impl ArtifactEncoder for ConsoleEncoder {
    fn extension(&self) -> &str {
        "console"
    }

    fn mime_type(&self) -> &str {
        "application/octet-stream"
    }

    fn encode(
        &self,
        records: &mut dyn RecordStream,
        writer: &mut dyn Write,
        context: &ArtifactContext,
    ) -> OutputResult<usize> {
        let mut count = 0;

        while let Some(record) = records.next_record()? {
            let mut value = record.into_value()?;
            append_metadata(&mut value, context);
            serde_json::to_writer(&mut *writer, &value)?;
            writer.write_all(b"\n")?;

            count += 1;
        }

        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::ConsoleEncoder;
    use crate::output::{
        context::CollectionContext,
        encoder::artifact_encoder::ArtifactEncoder,
        record::{JsonRecord, Record, VecRecordStream},
    };
    use crate::structs::toml::OutputConfig;
    use serde_json::{Map, Value};
    use std::{io::Cursor, path::PathBuf};

    fn context() -> crate::output::context::ArtifactContext {
        let output = OutputConfig::default();
        CollectionContext::new(&output, PathBuf::from("./tmp")).artifact(
            "prefetch",
            &output.start_time_filter,
            &output.end_time_filter,
        )
    }

    fn record(path: &str) -> Record {
        let mut fields = Map::new();
        fields.insert(String::from("path"), path.into());
        Record::Json(JsonRecord::new(fields))
    }

    #[test]
    fn test_console_encoder_writes_jsonl() {
        let context = context();
        let mut records =
            VecRecordStream::new(vec![record("/tmp/one.txt"), record("/tmp/two.txt")]);
        let mut writer = Cursor::new(Vec::new());

        let count = ConsoleEncoder
            .encode(&mut records, &mut writer, &context)
            .unwrap();

        assert_eq!(count, 2);
        let output = String::from_utf8(writer.into_inner()).unwrap();
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines.len(), 2);

        let first: Value = serde_json::from_str(lines[0]).unwrap();
        let second: Value = serde_json::from_str(lines[1]).unwrap();

        assert_eq!(first["path"], "/tmp/one.txt");
        assert_eq!(second["path"], "/tmp/two.txt");
        assert_eq!(first["collection_metadata"]["artifact_name"], "prefetch");
        assert_eq!(second["collection_metadata"]["artifact_name"], "prefetch");
    }

    #[test]
    fn test_console_encoder_empty_stream() {
        let context = context();
        let mut records = VecRecordStream::new(Vec::new());
        let mut writer = Cursor::new(Vec::new());

        let count = ConsoleEncoder
            .encode(&mut records, &mut writer, &context)
            .unwrap();

        assert_eq!(count, 0);
        assert!(writer.into_inner().is_empty());
    }
}
