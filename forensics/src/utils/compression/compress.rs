use super::error::CompressionError;
use crate::accessor::{access::Accessor, walk::WalkAccessor};
use std::{
    fs::File,
    io::{Read, copy},
};
use tracing::{error, warn};
use zip::{ZipWriter, write::SimpleFileOptions};

/// Compress the output directory to a zip file
pub(crate) fn compress_output_zip(directory: &str, zip_name: &str) -> Result<(), CompressionError> {
    let mut accessor = Accessor::with_defaults();
    let source = accessor.open_source("host:").map_err(|err| {
        error!("Could not open host accessor for zip output: {err:?}");
        CompressionError::CompressCreate
    })?;

    let limit = 1000;
    let mut walk = WalkAccessor::new(&source, directory)
        .map_err(|err| {
            error!("Could not walk output directory {directory}: {err:?}");
            CompressionError::CompressCreate
        })?
        .max_depth(limit);

    let zip_file_result = File::create(format!("{zip_name}.zip"));
    let zip_file = match zip_file_result {
        Ok(result) => result,
        Err(err) => {
            error!("Could not create compressed zip: {err:?}");
            return Err(CompressionError::CompressCreate);
        }
    };
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut zip_writer = ZipWriter::new(zip_file);

    while let Some(item) = walk.next(&accessor) {
        let entry = match item {
            Ok(result) => result.entry,
            Err(err) => {
                warn!("Failed to get output file info: {err:?}");
                continue;
            }
        };

        if !entry.is_file() {
            continue;
        }

        let Some(handle) = entry.handle.as_file() else {
            continue;
        };

        let name = &entry.meta.filename;
        if let Err(err) = zip_writer.start_file(name, options) {
            warn!("Could not start file to zip: {err:?}");
            continue;
        }

        let path = &entry.meta.full_path;
        // Read 64MB of data at a time
        let bytes_limit = 1024 * 1024 * 64;
        let mut buf = vec![0; bytes_limit];
        let mut reader = match accessor.source_open_reader_handle(&source, handle) {
            Ok(result) => result,
            Err(err) => {
                warn!("Could not read file {path}: {err:?}");
                continue;
            }
        };

        loop {
            let bytes = match reader.read(&mut buf) {
                Ok(result) => result,
                Err(err) => {
                    error!("Failed to read all bytes from file: {err:?}");
                    break;
                }
            };
            if bytes == 0 {
                break;
            }
            if bytes < bytes_limit {
                buf = buf[0..bytes].to_vec();
            }
            let _ = copy(&mut buf.as_slice(), &mut zip_writer);
            if bytes < bytes_limit {
                break;
            }
        }
    }

    if let Err(err) = zip_writer.finish() {
        warn!("Could not finish compressing to zip: {err:?}");
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{filesystem::files::read_file, utils::compression::compress::compress_output_zip};
    use std::{fs::remove_file, path::PathBuf};

    #[test]
    fn test_compress_output_zip() {
        let mut test_location = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        test_location.push("tests/test_data/system/files");
        let _ = compress_output_zip(&test_location.display().to_string(), "compressme").unwrap();

        let data = read_file("compressme.zip").unwrap();
        assert!(!data.is_empty());
        remove_file("compressme.zip").unwrap();
    }
}
