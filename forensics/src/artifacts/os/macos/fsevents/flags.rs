use common::macos::FsEventsFlag;

/// Identify flags associated with the `FsEvents` entry
pub(super) fn decode_flags(bits: u32) -> Vec<FsEventsFlag> {
    let mut flags = Vec::with_capacity(bits.count_ones() as usize);

    if bits & 0x01 != 0 {
        flags.push(FsEventsFlag::Created);
    }
    if bits & 0x02 != 0 {
        flags.push(FsEventsFlag::Removed);
    }
    if bits & 0x04 != 0 {
        flags.push(FsEventsFlag::InodeMetadataModified);
    }
    if bits & 0x08 != 0 {
        flags.push(FsEventsFlag::Renamed);
    }
    if bits & 0x10 != 0 {
        flags.push(FsEventsFlag::Modified);
    }
    if bits & 0x20 != 0 {
        flags.push(FsEventsFlag::Exchange);
    }
    if bits & 0x40 != 0 {
        flags.push(FsEventsFlag::FinderInfoModified);
    }
    if bits & 0x80 != 0 {
        flags.push(FsEventsFlag::DirectoryCreated);
    }
    if bits & 0x100 != 0 {
        flags.push(FsEventsFlag::PermissionChanged);
    }
    if bits & 0x200 != 0 {
        flags.push(FsEventsFlag::ExtendedAttributeModified);
    }
    if bits & 0x400 != 0 {
        flags.push(FsEventsFlag::ExtendedAttributeRemoved);
    }
    if bits & 0x800 != 0 {
        flags.push(FsEventsFlag::DocumentCreated);
    }
    if bits & 0x1000 != 0 {
        flags.push(FsEventsFlag::DocumentRevision);
    }
    if bits & 0x2000 != 0 {
        flags.push(FsEventsFlag::UnmountPending);
    }
    if bits & 0x4000 != 0 {
        flags.push(FsEventsFlag::ItemCloned);
    }
    if bits & 0x10000 != 0 {
        flags.push(FsEventsFlag::NotificationClone);
    }
    if bits & 0x20000 != 0 {
        flags.push(FsEventsFlag::ItemTruncated);
    }
    if bits & 0x40000 != 0 {
        flags.push(FsEventsFlag::DirectoryEvent);
    }
    if bits & 0x80000 != 0 {
        flags.push(FsEventsFlag::LastHardLinkRemoved);
    }
    if bits & 0x100000 != 0 {
        flags.push(FsEventsFlag::IsHardLink);
    }
    if bits & 0x400000 != 0 {
        flags.push(FsEventsFlag::IsSymbolicLink);
    }
    if bits & 0x800000 != 0 {
        flags.push(FsEventsFlag::IsFile);
    }
    if bits & 0x1000000 != 0 {
        flags.push(FsEventsFlag::IsDirectory);
    }
    if bits & 0x2000000 != 0 {
        flags.push(FsEventsFlag::Mount);
    }
    if bits & 0x4000000 != 0 {
        flags.push(FsEventsFlag::Unmount);
    }
    if bits & 0x20000000 != 0 {
        flags.push(FsEventsFlag::EndOfTransaction);
    }

    flags
}

#[cfg(test)]
mod tests {
    use super::decode_flags;
    use common::macos::FsEventsFlag;

    #[test]
    fn test_decodes_created_removed_renamed() {
        let flags = decode_flags(11);
        assert_eq!(
            flags,
            [
                FsEventsFlag::Created,
                FsEventsFlag::Removed,
                FsEventsFlag::Renamed,
            ]
        );
    }

    #[test]
    fn test_decodes_document_revision() {
        let flags = decode_flags(0x1000);
        assert_eq!(flags, [FsEventsFlag::DocumentRevision]);
    }

    #[test]
    fn test_empty_for_unknown_bits_only() {
        assert!(decode_flags(0x8000).is_empty());
        assert!(decode_flags(0x200000).is_empty());
    }

    #[test]
    fn test_all_flags() {
        assert_eq!(decode_flags(0x27DF7FFF).len(), 26);
    }
}
