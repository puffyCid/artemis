/// `FsEvents` version types
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FsEventsVersion {
    /// Version 1 signature
    Dls1,
    /// Version 2 signature
    Dls2,
    /// Version 3 signature
    Dls3,
}

impl FsEventsVersion {
    /// Version 1 signature
    const DLS1: u32 = 0x444c5331;
    /// Version 2 signature
    const DLS2: u32 = 0x444c5332;
    /// Version 3 signature
    const DLS3: u32 = 0x444c5333;

    /// Identify the `FsEvents` version
    pub(super) fn parse(sig: u32) -> Option<Self> {
        match sig {
            Self::DLS1 => Some(Self::Dls1),
            Self::DLS2 => Some(Self::Dls2),
            Self::DLS3 => Some(Self::Dls3),
            _ => None,
        }
    }

    /// Return raw signature value
    pub(super) fn signature(self) -> u32 {
        match self {
            Self::Dls1 => Self::DLS1,
            Self::Dls2 => Self::DLS2,
            Self::Dls3 => Self::DLS3,
        }
    }

    /// Check if Node ID exists
    pub(super) fn has_node(self) -> bool {
        self != Self::Dls1
    }

    /// Check if 4 byte trailing exists (0 value)
    pub(super) fn has_trailer(self) -> bool {
        self == Self::Dls3
    }
}

#[cfg(test)]
mod tests {
    use super::FsEventsVersion;

    #[test]
    fn parse_known_signatures() {
        assert_eq!(
            FsEventsVersion::parse(0x444c_5331),
            Some(FsEventsVersion::Dls1)
        );
        assert_eq!(
            FsEventsVersion::parse(0x444c_5332),
            Some(FsEventsVersion::Dls2)
        );
        assert_eq!(
            FsEventsVersion::parse(0x444c_5333),
            Some(FsEventsVersion::Dls3)
        );
        assert_eq!(FsEventsVersion::parse(0x1111_1111), None);
    }

    #[test]
    fn test_layout_helpers() {
        assert!(!FsEventsVersion::Dls1.has_node());
        assert!(FsEventsVersion::Dls2.has_node());
        assert!(FsEventsVersion::Dls3.has_node());

        assert!(!FsEventsVersion::Dls1.has_trailer());
        assert!(!FsEventsVersion::Dls2.has_trailer());
        assert!(FsEventsVersion::Dls3.has_trailer());
    }

    #[test]
    fn test_signature_roundtrip() {
        for version in [
            FsEventsVersion::Dls1,
            FsEventsVersion::Dls2,
            FsEventsVersion::Dls3,
        ] {
            assert_eq!(FsEventsVersion::parse(version.signature()), Some(version));
        }
    }
}
