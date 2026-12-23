//! Translate protocol URIs at the filesystem boundary. The LSP 0.97
//! Uri type preserves the wire spelling, while url handles platform paths,
//! including Windows drive letters/UNC and percent-encoded filenames.
use std::path::{Path, PathBuf};

use lsp_types::Uri;

pub(super) fn file_path(uri: &Uri) -> Option<PathBuf> {
    url::Url::parse(uri.as_str()).ok()?.to_file_path().ok()
}

pub(super) fn file_uri(path: impl AsRef<Path>) -> Option<Uri> {
    url::Url::from_file_path(path).ok()?.as_str().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_paths_round_trip_unicode_spaces_and_hash() {
        let path = std::env::temp_dir().join("not-written # семантика.ys");
        let uri = file_uri(&path).unwrap();
        assert_eq!(file_path(&uri), Some(path));
        assert!(uri.as_str().contains("%23"));
        assert!(uri.as_str().contains("%20"));
    }

    #[test]
    fn reject_non_file_document_uris() {
        let uri = "https://example.invalid/a.ys".parse().unwrap();
        assert!(file_path(&uri).is_none());
    }
}
