/**
 * macOS `Bookmarks` are binary data that can be used to point to another file on disk
 * They are very similar to Windows Shortcut files. `Bookmarks` are used by `Safari Downloads` and `LoginItems`
 *
 * References:  
 *   `https://mac-alias.readthedocs.io/en/latest/bookmark_fmt.html`
 *   `http://michaellynn.github.io/2015/10/24/apples-bookmarkdata-exposed/`
 *
 * Other Parsers:
 *   `https://github.com/dmgbuild/mac_alias`
 */
use super::{
    bookmark::{parse_bookmark_data, parse_bookmark_header},
    error::BookmarkError,
};
use common::macos::BookmarkData;
use tracing::error;

/// Parse provided bookmark data
pub(crate) fn parse_bookmark(data: &[u8]) -> Result<BookmarkData, BookmarkError> {
    let header_size = 48;
    if data.len() < header_size {
        error!("Data size less than bookmark header size");
        return Err(BookmarkError::BadHeader);
    }

    // Read first 48 bytes of bookmark header
    let header_results = parse_bookmark_header(data);
    let (bookmark_data, header) = match header_results {
        Ok((bookmark_data, header)) => (bookmark_data, header),
        Err(err) => {
            error!("Failed to get bookmark header: {err:?}");
            return Err(BookmarkError::BadHeader);
        }
    };
    let book_sig: u32 = 1802465122;
    let book_data_offset: u32 = 48;

    // Check for bookmark signature and expected offset
    if header.signature != book_sig || header.bookmark_data_offset < book_data_offset {
        error!("Data is not a bookmark got incorrect signature/offset");
        return Err(BookmarkError::BadHeader);
    }

    let data_results = parse_bookmark_data(bookmark_data);
    match data_results {
        Ok((_, bookmark_results)) => Ok(bookmark_results),
        Err(err) => {
            error!("Failed to get bookmark data: {err:?}");
            Err(BookmarkError::BadBookmarkData)
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        accessor::access::Accessor, artifacts::os::macos::bookmarks::parser::parse_bookmark,
    };
    use common::macos::{CreationFlags, TargetFlags, VolumeFlags};
    use std::path::PathBuf;

    fn fixtures(bookmark_file: &str) -> Vec<u8> {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push(format!("tests/test_data/macos/bookmarks/{bookmark_file}"));

        Accessor::with_defaults()
            .read_file(path.to_str().unwrap())
            .unwrap()
    }

    #[test]
    fn test_parse_bookmark() {
        let data = fixtures("downloads.bookmark");

        let bookmark = parse_bookmark(&data).unwrap();
        let volume_path = "/";
        let volume_url = "file:///";
        let volume_name = "Macintosh HD";
        let volume_uuid = "96FB41C0-6CE9-4DA2-8435-35BC19C735A3";

        let volume_size = 2000662327296;
        let volume_root = true;
        let localized_name = String::new();
        let username = "puffycid";
        let folder_index = 2;
        let uid = 501;
        let security_extension = String::new();

        assert_eq!(bookmark.created, "2022-06-20T03:21:40.074Z");
        assert_eq!(bookmark.volume_created, "2022-02-26T07:05:07.000Z");

        assert_eq!(
            bookmark.path,
            "/Users/puffycid/Downloads/powershell-7.2.4-osx-x64.pkg"
        );
        assert_eq!(bookmark.cnid_path, "/21327/360459/360510/37602008");

        assert_eq!(bookmark.volume_path, volume_path);
        assert_eq!(bookmark.volume_url, volume_url);
        assert_eq!(bookmark.volume_name, volume_name);
        assert_eq!(bookmark.volume_uuid, volume_uuid);
        assert_eq!(bookmark.volume_size, volume_size);
        assert_eq!(
            bookmark.volume_flags,
            vec![
                VolumeFlags::Local,
                VolumeFlags::Internal,
                VolumeFlags::SupportsPersistentIds
            ]
        );

        assert_eq!(bookmark.volume_root, volume_root);
        assert_eq!(bookmark.localized_name, localized_name);

        assert_eq!(bookmark.target_flags, vec![TargetFlags::RegularFile]);
        assert_eq!(bookmark.username, username);
        assert_eq!(bookmark.folder_index, folder_index);
        assert_eq!(bookmark.uid, uid);
        assert_eq!(
            bookmark.creation_options,
            vec![
                CreationFlags::WithoutImplicitSecurityScope,
                CreationFlags::SecurityScopeAllowOnlyReadAccess,
                CreationFlags::SecurityScope
            ]
        );
        assert_eq!(bookmark.security_extension_rw, security_extension);
        assert_eq!(bookmark.security_extension_ro, security_extension);
        assert_eq!(bookmark.file_ref_flag, false);
    }

    #[test]
    fn test_parse_bookmark_header_sharedfile() {
        let test = [
            98, 111, 111, 107, 4, 3, 0, 0, 0, 0, 5, 16, 64, 0, 0, 0, 101, 39, 232, 197, 210, 113,
            156, 30, 237, 21, 10, 44, 39, 233, 142, 234, 42, 210, 90, 88, 125, 66, 187, 7, 247,
            103, 169, 11, 25, 17, 146, 222, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 216, 1,
            0, 0, 4, 0, 0, 0, 3, 3, 0, 0, 0, 8, 0, 40, 5, 0, 0, 0, 1, 1, 0, 0, 85, 115, 101, 114,
            115, 0, 0, 0, 8, 0, 0, 0, 1, 1, 0, 0, 112, 117, 102, 102, 121, 99, 105, 100, 8, 0, 0,
            0, 1, 1, 0, 0, 80, 114, 111, 106, 101, 99, 116, 115, 4, 0, 0, 0, 1, 1, 0, 0, 82, 117,
            115, 116, 11, 0, 0, 0, 1, 1, 0, 0, 99, 114, 97, 98, 98, 121, 45, 99, 111, 114, 101, 0,
            20, 0, 0, 0, 1, 6, 0, 0, 16, 0, 0, 0, 32, 0, 0, 0, 48, 0, 0, 0, 64, 0, 0, 0, 76, 0, 0,
            0, 8, 0, 0, 0, 4, 3, 0, 0, 79, 83, 0, 0, 0, 0, 0, 0, 8, 0, 0, 0, 4, 3, 0, 0, 11, 128,
            5, 0, 0, 0, 0, 0, 8, 0, 0, 0, 4, 3, 0, 0, 168, 86, 11, 0, 0, 0, 0, 0, 8, 0, 0, 0, 4, 3,
            0, 0, 123, 190, 199, 0, 0, 0, 0, 0, 8, 0, 0, 0, 4, 3, 0, 0, 210, 234, 154, 3, 0, 0, 0,
            0, 20, 0, 0, 0, 1, 6, 0, 0, 124, 0, 0, 0, 140, 0, 0, 0, 156, 0, 0, 0, 172, 0, 0, 0,
            188, 0, 0, 0, 8, 0, 0, 0, 0, 4, 0, 0, 65, 197, 72, 220, 251, 168, 193, 232, 24, 0, 0,
            0, 1, 2, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 31, 2, 0, 0, 0, 0, 0, 0, 26, 2, 0, 0, 0, 0, 0,
            0, 8, 0, 0, 0, 4, 3, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 4, 0, 0, 0, 3, 3, 0, 0, 245, 1, 0,
            0, 8, 0, 0, 0, 1, 9, 0, 0, 102, 105, 108, 101, 58, 47, 47, 47, 12, 0, 0, 0, 1, 1, 0, 0,
            77, 97, 99, 105, 110, 116, 111, 115, 104, 32, 72, 68, 8, 0, 0, 0, 4, 3, 0, 0, 0, 112,
            196, 208, 209, 1, 0, 0, 8, 0, 0, 0, 0, 4, 0, 0, 65, 199, 104, 251, 116, 0, 0, 0, 36, 0,
            0, 0, 1, 1, 0, 0, 57, 54, 70, 66, 52, 49, 67, 48, 45, 54, 67, 69, 57, 45, 52, 68, 65,
            50, 45, 56, 52, 51, 53, 45, 51, 53, 66, 67, 49, 57, 67, 55, 51, 53, 65, 51, 24, 0, 0,
            0, 1, 2, 0, 0, 129, 0, 0, 0, 1, 0, 0, 0, 239, 19, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 1, 0, 0, 0, 1, 1, 0, 0, 47, 0, 0, 0, 0, 0, 0, 0, 1, 5, 0, 0, 228, 0, 0, 0, 254,
            255, 255, 255, 1, 0, 0, 0, 0, 0, 0, 0, 18, 0, 0, 0, 4, 16, 0, 0, 96, 0, 0, 0, 0, 0, 0,
            0, 5, 16, 0, 0, 204, 0, 0, 0, 0, 0, 0, 0, 16, 16, 0, 0, 248, 0, 0, 0, 0, 0, 0, 0, 64,
            16, 0, 0, 232, 0, 0, 0, 0, 0, 0, 0, 2, 32, 0, 0, 196, 1, 0, 0, 0, 0, 0, 0, 5, 32, 0, 0,
            52, 1, 0, 0, 0, 0, 0, 0, 16, 32, 0, 0, 68, 1, 0, 0, 0, 0, 0, 0, 17, 32, 0, 0, 120, 1,
            0, 0, 0, 0, 0, 0, 18, 32, 0, 0, 88, 1, 0, 0, 0, 0, 0, 0, 19, 32, 0, 0, 104, 1, 0, 0, 0,
            0, 0, 0, 32, 32, 0, 0, 164, 1, 0, 0, 0, 0, 0, 0, 48, 32, 0, 0, 208, 1, 0, 0, 0, 0, 0,
            0, 1, 192, 0, 0, 24, 1, 0, 0, 0, 0, 0, 0, 17, 192, 0, 0, 32, 0, 0, 0, 0, 0, 0, 0, 18,
            192, 0, 0, 40, 1, 0, 0, 0, 0, 0, 0, 16, 208, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 23, 240, 0,
            0, 76, 0, 0, 0, 0, 0, 0, 0, 15, 0, 15, 0, 208, 1, 0, 0, 0, 0, 0, 0,
        ];

        let result = parse_bookmark(&test).unwrap();
        assert_eq!(result.path, "/Users/puffycid/Projects/Rust/crabby-core");
    }

    #[test]
    #[should_panic(expected = "BadHeader")]
    fn test_parse_bookmark_bad_header() {
        let test = [
            98, 111, 111, 107, 4, 3, 0, 0, 0, 0, 5, 16, 28, 0, 0, 0, 101, 39, 232, 197, 210, 113,
            156, 30, 237, 21, 10, 44, 39, 233, 142, 234, 42, 210, 90, 88, 125, 66, 187, 7, 247,
            103, 169, 11, 25, 17, 146, 222, 0, 0, 0, 0, 0, 0, 0,
        ];
        let _ = parse_bookmark(&test).unwrap();
    }

    #[test]
    fn test_read_loginitem() {
        let bytes = fixtures("loginitem.bookmark");
        let value = parse_bookmark(&bytes).unwrap();
        assert_eq!(value.created, "2022-02-02T05:53:09.000Z");
        assert_eq!(value.path, "/Applications/Syncthing.app");

        assert_eq!(value.volume_size, 160851517440);
        assert_eq!(value.localized_name, "Syncthing");
        assert_eq!(value.target_flags, vec![TargetFlags::Directory]);
        assert_eq!(value.is_executable, false);
        assert!(value.security_extension_rw.starts_with("64cb7eaa"));
    }

    #[test]
    fn test_read_ventura() {
        let bytes = fixtures("ventura.bookmark");
        let value = parse_bookmark(&bytes).unwrap();
        assert_eq!(value.created, "2022-07-05T17:06:15.000Z");
        assert_eq!(value.path, "/Applications/Syncthing.app");

        assert_eq!(value.volume_size, 122107002880);
        assert!(value.localized_name.is_empty());
        assert_eq!(value.target_flags, vec![TargetFlags::Directory]);
        assert_eq!(value.is_executable, false);
        assert_eq!(
            value.creation_options,
            vec![CreationFlags::WithoutImplicitSecurityScope]
        );
    }

    #[test]
    fn test_read_systemevents() {
        let bytes = fixtures("systemevents.bookmark");
        let value = parse_bookmark(&bytes).unwrap();
        assert_eq!(value.created, "2020-01-01T08:00:00.000Z");
        assert_eq!(value.path, "/System/Library/CoreServices/System Events.app");

        assert_eq!(value.volume_size, 85555372032);
        assert_eq!(value.localized_name, "System Events");
        assert_eq!(
            value.target_flags,
            vec![
                TargetFlags::Directory,
                TargetFlags::Package,
                TargetFlags::Application
            ]
        );
        assert_eq!(value.is_executable, true);
        assert!(value.security_extension_ro.starts_with("46d8327f"));
    }

    #[test]
    fn test_read_poisonapple() {
        let bytes = fixtures("poisonapple.bookmark");
        let value = parse_bookmark(&bytes).unwrap();
        assert_eq!(value.created, "2022-06-30T02:16:14.922Z");
        assert_eq!(
            value.path,
            "/Users/sur/Library/Python/3.8/lib/python/site-packages/poisonapple/auxiliary/testing.app"
        );

        assert_eq!(value.volume_size, 85555372032);
        assert_eq!(value.localized_name, "testing");
        assert_eq!(
            value.target_flags,
            vec![
                TargetFlags::Directory,
                TargetFlags::Package,
                TargetFlags::Application
            ]
        );

        assert_eq!(value.is_executable, true);
        assert_eq!(value.username, "sur");
        assert_eq!(value.uid, 501);
        assert_eq!(value.folder_index, 9);
    }
}
