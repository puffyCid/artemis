use crate::utils::checksum::adler32_check;
use tracing::warn;

/// Calculate EWF Adler-32 checksum value
///
/// Mismatched values generate a warning message
pub(super) fn ewf_adler32(label: &str, data: &[u8], expected: u32) {
    let value = adler32_check(data);

    if value != expected {
        warn!("EWF checksum mismatch for {label}: expected {expected:#x}, computed {value:#x}");
    }
}

#[cfg(test)]
mod tests {
    use super::ewf_adler32;
    use crate::{accessor::disk::inspect::read_at, utils::checksum::adler32_check};
    use std::{fs::File, path::PathBuf};

    #[test]
    fn test_ewf_adler32_mismatch_continues() {
        ewf_adler32("test", b"rust is nice", 0);
    }

    #[test]
    fn test_ftk_section_descriptor_checksum() {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push("tests/test_data/disks/ewf/split/ntfs-ftk-split.E01");

        let mut file = File::open(path).unwrap();
        let descriptor = read_at(&mut file, 13, 76).unwrap();
        let stored = u32::from_le_bytes(descriptor[72..76].try_into().unwrap());

        assert_eq!(&descriptor[..6], b"header");
        assert_eq!(adler32_check(&descriptor[..72]), stored);
        ewf_adler32("section descriptor", &descriptor[..72], stored);
    }
}
