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
