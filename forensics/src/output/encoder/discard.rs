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
        ""
    }

    fn mime_type(&self) -> &str {
        ""
    }

    fn encode(
        &self,
        _records: &mut dyn RecordStream,
        _writer: &mut dyn Write,
        _context: &ArtifactContext,
    ) -> OutputResult<usize> {
        Ok(0)
    }
}
