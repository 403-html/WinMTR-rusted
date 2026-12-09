// SPDX-License-Identifier: GPL-2.0-only
//! File export through `std::fs`.

use std::path::Path;

use winmtr_app::ports::FileSink;

#[derive(Debug, Clone, Copy, Default)]
pub struct FsFiles;

impl FileSink for FsFiles {
    fn write(&self, path: &Path, contents: &str) -> std::io::Result<()> {
        std::fs::write(path, contents)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_contents_verbatim() {
        let path = std::env::temp_dir().join(format!("winmtr-files-{}.txt", std::process::id()));
        FsFiles.write(&path, "a\r\nb").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"a\r\nb");
        std::fs::remove_file(path).unwrap();
    }
}
