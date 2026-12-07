//! 以私有临时副本与只接受文件的格式化工具交换内容。

use std::io::{self, Read};
use std::path::{Path, PathBuf};

use super::MAX_OUTPUT;

/// 临时目录持有到工具结束，退出时连同副本一起清理。
pub(super) struct FormatFile {
    _directory: tempfile::TempDir,
    path: PathBuf,
}

impl FormatFile {
    pub(super) fn new(file: &Path, input: &[u8]) -> io::Result<Self> {
        let mut builder = tempfile::Builder::new();
        builder.prefix("winc-format-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        let directory = builder.tempdir()?;
        let mut path = directory.path().join("buffer");
        if let Some(extension) = file.extension() {
            path.set_extension(extension);
        }
        winc_backend::fs::create_new(&path, input)?;
        Ok(Self {
            _directory: directory,
            path,
        })
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    /// 与管道输出使用相同的长度上限。
    pub(super) fn read(&self) -> io::Result<Vec<u8>> {
        let mut output = Vec::new();
        let mut file = winc_backend::fs::open(&self.path, 0)?;
        file.reader()?
            .take(MAX_OUTPUT as u64 + 1)
            .read_to_end(&mut output)?;
        Ok(output)
    }
}
