use crate::{
    accessor::{
        disk::{
            ewf::{
                checksum::ewf_adler32,
                section::{EwfSection, EwfSectionKind},
                segments::EwfSegment,
                volume::{CompressionLevel, EwfVolume, MediaFlags, MediaType},
            },
            inspect::read_at,
        },
        error::{AccessorError, AccessorResult},
    },
    utils::{nom_helper::nom_u32, strings::extract_utf8_string_lossy},
};
use base16ct::lower::encode_str;
use miniz_oxide::inflate::{
    TINFLStatus,
    core::{
        DecompressorOxide, decompress,
        inflate_flags::{TINFL_FLAG_PARSE_ZLIB_HEADER, TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF},
    },
};
use serde::Serialize;
use std::{collections::HashMap, fs::File};
use tracing::{debug, warn};

/// Metadata associated with the EWF disk image
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct EwfImageMetadata {
    /// Number of segment files for the EWF disk image
    pub(crate) segment_count: usize,
    /// Media type for the image
    pub(crate) media_type: MediaType,
    /// Media flags for the image
    pub(crate) media_flags: Vec<MediaFlags>,
    /// Compression level used for the image
    pub(crate) compression: CompressionLevel,
    /// Bytes in one sector
    pub(crate) bytes_per_sector: u32,
    /// Sectors in one chunk
    pub(crate) sectors_per_chunk: u32,
    /// Chunk size in bytes
    pub(crate) chunk_size: u64,
    /// Number of chunks in the guest disk
    pub(crate) chunk_count: u32,
    /// Number of sectors in the guest disk
    pub(crate) sector_count: u64,
    /// Share UUID for the EWF file(s)
    pub(crate) set_id: String,
    /// Description for EWF image
    pub(crate) description: Option<String>,
    /// Case number for EWF image
    pub(crate) case_number: Option<String>,
    /// Evidence number for EWF image
    pub(crate) evidence_number: Option<String>,
    /// Examiner name for EWF image
    pub(crate) examiner: Option<String>,
    /// Notes for EWF image
    pub(crate) notes: Option<String>,
    /// Media model for EWF image
    pub(crate) model: Option<String>,
    /// Media serial number for EWF image
    pub(crate) serial_number: Option<String>,
    /// Device label for EWF image
    pub(crate) device_label: Option<String>,
    /// Imaging software version
    pub(crate) software_version: Option<String>,
    /// Acquisition platform
    pub(crate) platform: Option<String>,
    /// Acquisition date
    pub(crate) acquisition_date: Option<String>,
    /// System date for EWF image
    pub(crate) system_date: Option<String>,
    /// Password hash for EWF image
    ///
    /// Currently encrypted EWF images are not supported
    pub(crate) password_hash: Option<String>,
    /// Compression for header in EWF image
    pub(crate) header_compression: Option<String>,
    /// MD5 hash for the raw disk (guest disk)
    pub(crate) md5: Option<String>,
    /// SHA1 hash for the raw disk (guest disk)
    pub(crate) sha1: Option<String>,
}

/// Read metadata associated with the EWF image
pub(super) fn read_info(
    segments: &[EwfSegment],
    volume: &EwfVolume,
) -> AccessorResult<EwfImageMetadata> {
    let first = segments
        .first()
        .ok_or_else(|| AccessorError::volume("EWF segment set is empty"))?;

    let header2 = read_optional_header(first, EwfSectionKind::Header2);
    let header = read_optional_header(first, EwfSectionKind::Header);

    let (md5, sha1) = read_hashes(segments)?;

    Ok(EwfImageMetadata {
        segment_count: segments.len(),
        media_type: volume.media_type(),
        media_flags: volume.media_flags(),
        compression: volume.compression_level(),
        bytes_per_sector: volume.bytes_per_sector,
        sectors_per_chunk: volume.sectors_per_chunk,
        chunk_size: volume.chunk_size()?,
        chunk_count: volume.chunk_count,
        sector_count: volume.sector_count,
        set_id: volume.set_uuid().to_string(),
        description: header_value(&header2, &header, "a"),
        case_number: header_value(&header2, &header, "c"),
        evidence_number: header_value(&header2, &header, "n"),
        examiner: header_value(&header2, &header, "e"),
        notes: header_value(&header2, &header, "t"),
        model: header_value(&header2, &header, "md"),
        serial_number: header_value(&header2, &header, "sn"),
        device_label: header_value(&header2, &header, "l"),
        software_version: header_value(&header2, &header, "av"),
        platform: header_value(&header2, &header, "ov"),
        acquisition_date: header_value(&header2, &header, "m"),
        system_date: header_value(&header2, &header, "u"),
        password_hash: password_hash(&header2, &header),
        header_compression: header_value(&header2, &header, "r"),
        md5,
        sha1,
    })
}

/// Read and parse the EWF header section
fn read_optional_header(segment: &EwfSegment, kind: EwfSectionKind) -> HashMap<String, String> {
    for section in segment
        .sections
        .iter()
        .filter(|section| section.kind == kind)
    {
        match read_header_section(segment, section) {
            Ok(fields) => return fields,
            Err(err) => {
                warn!(
                    "Could not read EWF {kind:?} section at offset {}: {err}",
                    section.offset
                );
            }
        }
    }

    HashMap::new()
}

/// Read and parse a EWF header section
fn read_header_section(
    segment: &EwfSegment,
    section: &EwfSection,
) -> AccessorResult<HashMap<String, String>> {
    let body = read_section_body(segment, section)?;
    let data = inflate_header(&body)?;
    // Check for both header and header2 sections
    let text = if section.kind == EwfSectionKind::Header2 {
        decode_header2(&data)?
    } else {
        extract_utf8_string_lossy(&data)
            .trim_end_matches('\0')
            .to_string()
    };

    parse_text(&text)
}

/// Read the EWF section data
fn read_section_body(segment: &EwfSegment, section: &EwfSection) -> AccessorResult<Vec<u8>> {
    let max_size = 1024 * 1024;
    let length = usize::try_from(section.body_length()?)
        .map_err(|err| AccessorError::volume(format!("EWF section length is invalid: {err}")))?;

    if length > max_size {
        return Err(AccessorError::volume(format!(
            "EWF {:?} section in {} is {length} bytes. Maximum is {max_size}",
            section.kind,
            segment.path.display()
        )));
    }

    let mut file =
        File::open(&segment.path).map_err(|err| AccessorError::io_path(&segment.path, err))?;

    read_at(&mut file, section.body_offset()?, length)
}

/// EWF headers are usually compressed with Zlib
fn inflate_header(body: &[u8]) -> AccessorResult<Vec<u8>> {
    // We don't know the decompress size. So we cap at 1MB
    let max_size = 1024 * 1024;

    let mut output = vec![0_u8; max_size];
    let flags = TINFL_FLAG_PARSE_ZLIB_HEADER | TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;

    let mut decompressor = DecompressorOxide::new();
    let (status, _read, written) = decompress(&mut decompressor, body, &mut output, 0, flags);

    match status {
        TINFLStatus::Done | TINFLStatus::Adler32Mismatch => {
            debug!(
                "Decompressed header from {} bytes to {written} bytes",
                body.len()
            );

            output.truncate(written);
            Ok(output)
        }
        TINFLStatus::HasMoreOutput => Err(AccessorError::volume(
            "EWF header text is larger than 1 MiB",
        )),
        TINFLStatus::NeedsMoreInput | TINFLStatus::FailedCannotMakeProgress => {
            Err(AccessorError::volume("EWF compressed header is truncated"))
        }
        _ => Err(AccessorError::volume(format!(
            "Failed to decompress EWF header: {status:?}"
        ))),
    }
}

/// EWF header2 section is UTF16 and may have byte order mark
///
/// So we it requires some additional parsing
fn decode_header2(data: &[u8]) -> AccessorResult<String> {
    if data.len() < 2 || !data.len().is_multiple_of(2) {
        return Err(AccessorError::volume("EWF header2 text is truncated"));
    }

    let little_endian = match &data[..2] {
        [0xff, 0xfe] => true,
        [0xfe, 0xff] => false,
        _ => {
            return Err(AccessorError::volume(
                "EWF header2 text is missing a UTF-16 byte order mark",
            ));
        }
    };

    let mut units = Vec::with_capacity((data.len() - 2) / 2);
    for pair in data[2..].as_chunks::<2>().0 {
        let unit = if little_endian {
            u16::from_le_bytes([pair[0], pair[1]])
        } else {
            u16::from_be_bytes([pair[0], pair[1]])
        };
        units.push(unit);
    }

    // Try to extract UTF16 string
    String::from_utf16(&units)
        .map_err(|err| AccessorError::volume(format!("EWF header2 is not valid UTF-16: {err}")))
}

/// Parse the header section text details
///
/// Contains metadata about the imaging software
fn parse_text(text: &str) -> AccessorResult<HashMap<String, String>> {
    let lines: Vec<&str> = text.lines().collect();
    let Some(main) = lines.iter().position(|line| *line == "main") else {
        return Err(AccessorError::volume(
            "EWF header is missing the main category",
        ));
    };

    let ids = lines
        .get(main + 1)
        .ok_or_else(|| AccessorError::volume("EWF header is missing the main identifiers"))?;

    let values = lines
        .get(main + 2)
        .ok_or_else(|| AccessorError::volume("EWF header is missing the main values"))?;

    let id_values: Vec<&str> = ids.split('\t').collect();
    let main_values: Vec<&str> = values.split('\t').collect();
    let mut fields = HashMap::new();
    for (index, id) in id_values.iter().enumerate() {
        if id.is_empty() {
            continue;
        }

        let value = main_values.get(index).copied().unwrap_or_default();
        fields.insert(id.to_string(), value.to_string());
    }

    Ok(fields)
}

/// Return EWF password hash if found
fn password_hash(
    header2: &HashMap<String, String>,
    header: &HashMap<String, String>,
) -> Option<String> {
    let value = header_value(header2, header, "p")?;
    if value == "0" { None } else { Some(value) }
}

/// Extract non-empty details from the EWF header sections
fn header_value(
    header2: &HashMap<String, String>,
    header: &HashMap<String, String>,
    key: &str,
) -> Option<String> {
    nonempty(header2.get(key)).or_else(|| nonempty(header.get(key)))
}

/// Get header section values if available
fn nonempty(value: Option<&String>) -> Option<String> {
    value.and_then(|value| {
        if value.is_empty() {
            None
        } else {
            Some(value.clone())
        }
    })
}

/// Read EWF section hashes if available
fn read_hashes(segments: &[EwfSegment]) -> AccessorResult<(Option<String>, Option<String>)> {
    let mut digest_md5 = None;
    let mut digest_sha1 = None;
    let mut hash_md5 = None;

    for segment in segments {
        for section in &segment.sections {
            match section.kind {
                EwfSectionKind::Digest if digest_md5.is_none() && digest_sha1.is_none() => {
                    let (md5, sha1) = read_digest(segment, section)?;
                    digest_md5 = md5;
                    digest_sha1 = sha1;
                }
                EwfSectionKind::Hash if hash_md5.is_none() => {
                    hash_md5 = read_hash(segment, section)?;
                }
                _ => {}
            }
        }
    }

    if let (Some(digest), Some(hash)) = (&digest_md5, &hash_md5)
        && digest != hash
    {
        return Err(AccessorError::volume(
            "EWF digest MD5 does not match the hash section MD5",
        ));
    }

    Ok((digest_md5.or(hash_md5), digest_sha1))
}

/// Extract the EWF hash value
fn read_hash(segment: &EwfSegment, section: &EwfSection) -> AccessorResult<Option<String>> {
    let body = read_fixed_section(segment, section, 36, "hash")?;
    check_section_checksum("EWF hash section", &body)?;
    hex_hash(&body[..16], 32)
}

/// Extract the EWF hash digest
fn read_digest(
    segment: &EwfSegment,
    section: &EwfSection,
) -> AccessorResult<(Option<String>, Option<String>)> {
    let body = read_fixed_section(segment, section, 80, "digest")?;
    check_section_checksum("EWF digest section", &body)?;
    Ok((hex_hash(&body[..16], 32)?, hex_hash(&body[16..36], 40)?))
}

/// Read the EWF hash section
fn read_fixed_section(
    segment: &EwfSegment,
    section: &EwfSection,
    length: usize,
    label: &str,
) -> AccessorResult<Vec<u8>> {
    let body_length = section.body_length()?;
    if body_length != length as u64 {
        return Err(AccessorError::volume(format!(
            "EWF {label} section in {} is {body_length} bytes. Wanted {length}",
            segment.path.display()
        )));
    }

    let mut file =
        File::open(&segment.path).map_err(|err| AccessorError::io_path(&segment.path, err))?;
    read_at(&mut file, section.body_offset()?, length)
}

/// Check the adler-32 checksum for the section
fn check_section_checksum(label: &str, body: &[u8]) -> AccessorResult<()> {
    let checksum_offset = body.len() - 4;
    let (_, checksum) = nom_u32(&body[checksum_offset..], "EWF hash checksum is truncated")?;

    ewf_adler32(label, &body[..checksum_offset], checksum);

    Ok(())
}

/// Treat hash as hex string
fn hex_hash(bytes: &[u8], width: usize) -> AccessorResult<Option<String>> {
    if bytes.iter().all(|byte| *byte == 0) {
        return Ok(None);
    }

    let mut buf = vec![0_u8; width];
    let encoded = encode_str(bytes, &mut buf)
        .map_err(|err| AccessorError::volume(format!("Failed to encode EWF hash: {err}")))?;
    Ok(Some(encoded.to_string()))
}

#[cfg(test)]
mod tests {
    use super::{parse_text, read_info};
    use crate::{
        accessor::disk::ewf::{
            info::inflate_header, section::EwfSectionKind, segments::discover_segments,
            volume::read_volume,
        },
        utils::strings::extract_utf8_string_lossy,
    };
    use std::path::PathBuf;

    fn fixture(relative: &str) -> PathBuf {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push(relative);
        path
    }

    fn info(relative: &str) -> super::EwfImageMetadata {
        let segments = discover_segments(&fixture(relative)).unwrap();
        let volume = read_volume(&segments).unwrap();
        read_info(&segments, &volume).unwrap()
    }

    #[test]
    fn test_ftk_header_metadata() {
        let info = info("tests/test_data/disks/ewf/split/ntfs-ftk-split.E01");

        assert_eq!(info.segment_count, 5);
        assert_eq!(info.case_number.as_deref(), Some("001"));
        assert_eq!(info.evidence_number.as_deref(), Some("1"));
        assert_eq!(
            info.description.as_deref(),
            Some("Created use FTK Imager 8.2.0.26")
        );

        assert_eq!(info.examiner.as_deref(), Some("PuffyCid"));
        assert_eq!(
            info.notes.as_deref(),
            Some("EWF is very complex. FTK Imager Supports SMART format :/")
        );

        assert_eq!(info.software_version.as_deref(), Some("ADI8.2.0.26"));
        assert_eq!(info.platform.as_deref(), Some("Win 201x"));
        assert_eq!(info.acquisition_date.as_deref(), Some("2026 12 24 4 8 39"));
        assert_eq!(info.header_compression.as_deref(), Some("f"));
        assert!(info.password_hash.is_none());

        assert_eq!(
            info.md5.as_deref(),
            Some("559bbb1cf89c971519e80aa5ab36758e")
        );
        assert_eq!(
            info.sha1.as_deref(),
            Some("e56604e1ab2f88b4bd3c4c23c0067740c245800d")
        );
        assert_eq!(info.chunk_count, 245);
        assert_eq!(info.chunk_size, 32768);
    }

    #[test]
    fn test_ewfacquire_header2_metadata() {
        let info = info("tests/test_data/disks/ewf/test.E01");

        assert_eq!(info.segment_count, 1);
        assert_eq!(info.description.as_deref(), Some("ARTEMIS TEST EWF IMAGE"));
        assert_eq!(info.case_number.as_deref(), Some("1"));

        assert_eq!(info.examiner.as_deref(), Some("puffyCid"));
        assert_eq!(
            info.notes.as_deref(),
            Some("Collected using libewf via ewfacquire")
        );

        assert_eq!(info.software_version.as_deref(), Some("20140608"));
        assert_eq!(info.platform.as_deref(), Some("Linux"));
        assert_eq!(info.acquisition_date.as_deref(), Some("1798084243"));
        assert!(info.model.is_none());

        assert!(info.serial_number.is_none());
        assert_eq!(
            info.md5.as_deref(),
            Some("ea86ca4ed7762ba05527cd5375e794ab")
        );
        assert!(info.sha1.is_none());
        assert_eq!(info.set_id, "e8d174e0-a913-6448-9902-a8c00a39569e");
    }

    #[test]
    fn test_parse_text_requires_values() {
        let err = parse_text("1\nmain\nc\tn\n").unwrap_err();
        assert!(err.to_string().contains("main values"));
    }

    #[test]
    fn test_inflate_header_small_zlib_window() {
        let body = [
            0x48, 0xc7, 0x33, 0xe4, 0xca, 0x4d, 0xcc, 0xcc, 0xe3, 0x4a, 0xe6, 0x32, 0xe4, 0x02,
            0x00, 0x11, 0x22, 0x02, 0x93,
        ];

        let data = inflate_header(&body).unwrap();
        let fields = parse_text(&extract_utf8_string_lossy(&data)).unwrap();
        assert_eq!(fields.get("c").map(String::as_str), Some("1"));
    }

    #[test]
    fn test_decode_header_non_utf8() {
        let fields = parse_text(&extract_utf8_string_lossy(
            b"1\nmain\nc\tt\n1\tM\xfcller\n\0",
        ))
        .unwrap();
        assert_eq!(fields.get("c").map(String::as_str), Some("1"));
        assert_eq!(fields.get("t").map(String::as_str), Some("M\u{fffd}ller"));
    }

    #[test]
    fn test_read_info_skips_bad_header() {
        let mut segments =
            discover_segments(&fixture("tests/test_data/disks/ewf/test.E01")).unwrap();
        let volume = read_volume(&segments).unwrap();

        let sections = &mut segments[0].sections;
        let bad = sections
            .iter()
            .find(|section| section.kind == EwfSectionKind::Volume)
            .unwrap()
            .clone();
        for section in sections.iter_mut() {
            if section.kind == EwfSectionKind::Header2 {
                section.offset = bad.offset;
                section.size = bad.size;
            }
        }

        let info = read_info(&segments, &volume).unwrap();
        assert_eq!(info.case_number.as_deref(), Some("1"));
        assert_eq!(
            info.md5.as_deref(),
            Some("ea86ca4ed7762ba05527cd5375e794ab")
        );
    }
}
