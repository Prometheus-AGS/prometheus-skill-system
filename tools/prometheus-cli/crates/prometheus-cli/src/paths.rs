//! Operator path resolution shared by every command.

use std::path::{Path, PathBuf};

/// The operator's home directory. A non-empty `HOME` wins on every platform, then
/// the platform default. On Unix this is what `dirs::home_dir` already does; on
/// Windows `dirs::home_dir` asks the shell's known-folder API and ignores `HOME`,
/// so without this rule a hermetic `HOME` (tests, sandboxes, MSYS shells that set
/// it explicitly) would silently fall through to the real profile.
pub(crate) fn operator_home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(dirs::home_dir)
}

/// A path in the form other programs accept. On Windows `fs::canonicalize`
/// returns verbatim paths (`\\?\C:\…`, `\\?\UNC\server\share\…`) that Rust
/// handles but Node.js and many native tools reject; when the verbatim prefix is
/// not needed it is removed. Elsewhere the path is returned unchanged.
pub(crate) fn for_child_process(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            let bytes = rest.as_bytes();
            if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && &bytes[1..3] == br":\" {
                return PathBuf::from(rest);
            }
        }
    }
    path.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_paths_are_unchanged() {
        let path = std::env::temp_dir().join("prometheus-paths");
        assert_eq!(for_child_process(&path), path);
    }

    #[cfg(windows)]
    #[test]
    fn verbatim_prefixes_are_removed_for_child_processes() {
        assert_eq!(
            for_child_process(Path::new(r"\\?\C:\work\scripts\check.js")),
            PathBuf::from(r"C:\work\scripts\check.js")
        );
        assert_eq!(
            for_child_process(Path::new(r"\\?\UNC\server\share\check.js")),
            PathBuf::from(r"\\server\share\check.js")
        );
        // A verbatim device path has no ordinary spelling and is kept.
        assert_eq!(
            for_child_process(Path::new(r"\\?\Volume{0}\check.js")),
            PathBuf::from(r"\\?\Volume{0}\check.js")
        );
    }
}
