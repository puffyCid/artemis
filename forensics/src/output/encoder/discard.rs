use crate::output::{
    context::ArtifactContext, encoder::artifact_encoder::ArtifactEncoder, error::OutputResult,
    record::RecordStream,
};
use std::io::Write;

/// Encoder for Discard data
#[derive(Debug, PartialEq)]
pub(crate) struct DiscardEncoder;

impl ArtifactEncoder for DiscardEncoder {
    fn extension(&self) -> &str {
        "discard"
    }

    fn mime_type(&self) -> &str {
        "application/octet-stream"
    }

    fn encode(
        &self,
        records: &mut dyn RecordStream,
        _writer: &mut dyn Write,
        _context: &ArtifactContext,
    ) -> OutputResult<usize> {
        let mut count = 0;
        while records.next_record()?.is_some() {
            count += 1;
        }

        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::DiscardEncoder;
    use crate::output::{
        context::CollectionContext,
        encoder::artifact_encoder::ArtifactEncoder,
        record::{JsonRecord, Record, VecRecordStream},
    };
    use crate::structs::toml::OutputConfig;
    use serde_json::Map;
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
    fn test_discard_encoder_counts_records_and_writes_nothing() {
        let context = context();
        let mut records = VecRecordStream::new(vec![
            record("/tmp/one.txt"),
            record("/tmp/two.txt"),
            record("/tmp/three.txt"),
        ]);
        let mut writer = Cursor::new(Vec::new());

        let count = DiscardEncoder
            .encode(&mut records, &mut writer, &context)
            .unwrap();

        assert_eq!(count, 3);
        assert!(writer.into_inner().is_empty());
    }

    #[test]
    fn test_discard_encoder_empty_stream() {
        let context = context();
        let mut records = VecRecordStream::new(Vec::new());
        let mut writer = Cursor::new(Vec::new());

        let count = DiscardEncoder
            .encode(&mut records, &mut writer, &context)
            .unwrap();

        assert_eq!(count, 0);
        assert!(writer.into_inner().is_empty());
    }
}
