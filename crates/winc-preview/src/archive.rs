//! 读 zip 压缩包中的文件，供预览以外的地方使用（如 VS Code 扩展的 `.vsix` 包）。
//!
//! 与预览办公文档用的是同一个读取器：只支持「存储」和 deflate 两种压缩方法，不支持 zip64 和
//! 加密；累计解压量有上限，压缩比异常的包读到一半就会被拒绝。

use crate::zip;

/// 打开的 zip 压缩包。
pub struct Zip<'a>(zip::Archive<'a>);

impl<'a> Zip<'a> {
    /// 读 `bytes` 的中央目录。
    ///
    /// # Errors
    ///
    /// 不是 zip 压缩包、结构损坏，或者是 zip64、加密的包时返回原因。
    pub fn open(bytes: &'a [u8]) -> Result<Self, String> {
        zip::Archive::open(bytes).map(Zip).map_err(message)
    }

    /// 解压包中路径为 `name`（用 `/` 分隔）的文件，不区分大小写；没有该文件时返回 `None`。
    ///
    /// # Errors
    ///
    /// 压缩方法不支持、数据损坏，或者这个包累计解压量超过上限时返回原因。
    pub fn read(&self, name: &str) -> Option<Result<Vec<u8>, String>> {
        self.0.read(name).map(|result| result.map_err(message))
    }
}

/// 读取错误的说明。
fn message(error: zip::Error) -> String {
    match error {
        zip::Error::Invalid => "not a valid zip archive",
        zip::Error::Unsupported => "unsupported zip archive (zip64, encryption or compression)",
        zip::Error::TooLarge => "the archive expands to too much data",
    }
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_files_by_path_ignoring_case() {
        let bytes = zip::build(&[("extension/package.json", b"{}"), ("a.txt", b"hi")], true);
        let zip = Zip::open(&bytes).unwrap();
        assert_eq!(zip.read("Extension/Package.json").unwrap().unwrap(), b"{}");
        assert_eq!(zip.read("a.txt").unwrap().unwrap(), b"hi");
        assert!(zip.read("missing").is_none());
    }

    #[test]
    fn rejects_what_is_not_a_zip() {
        assert!(Zip::open(b"not a zip at all, just some text").is_err());
    }
}
