//! 插件运行前需要的程序（`requires`）：只确认程序或文件存在，不运行它们。

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use winc_config::plugin::Wanted;

use super::{Formatter, ToolPlace, tools};

/// 查找需要的程序时先于 `PATH` 查看的项目目录，从给出的目录起逐级向上查看。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramDirs<'a> {
    /// 只按 `PATH` 查找。
    None,
    /// 格式化与修复命令默认查看的目录：`node_modules/.bin`、`.venv/bin` 与 `venv/bin`。
    Default,
    /// 插件 `localBin` 列出的目录。
    Listed(&'a [String]),
}

impl Formatter {
    /// 在 `place` 上查找 `wanted` 的各项，依次返回各项是否找到，无法查询的项为 `None`。
    ///
    /// 程序名先从 `dir` 起向上逐级在 `dirs` 所指的目录中查找，再按该位置的 `PATH` 查找，本机
    /// 必要时通过 xcrun。路径须存在且是文件，以 `~/` 开头时相对于该位置上用户的主目录。`dir`
    /// 是该位置上的目录。要访问文件或等待远端应答，在后台线程调用。
    pub fn find_wanted(
        &self,
        place: &ToolPlace,
        dir: &Path,
        wanted: &[Wanted],
        dirs: ProgramDirs<'_>,
    ) -> Vec<Option<bool>> {
        let mut found: Vec<Option<bool>> = vec![None; wanted.len()];
        let mut searched = Vec::new();
        for (index, item) in wanted.iter().enumerate() {
            match item {
                Wanted::Program(name) => {
                    let local = match dirs {
                        ProgramDirs::None => None,
                        ProgramDirs::Default => tools::find_in_project(name, dir),
                        ProgramDirs::Listed(bins) => tools::find_in_bins(name, dir, bins, false),
                    };
                    if local.is_some() {
                        found[index] = Some(true);
                    } else {
                        searched.push(index);
                    }
                }
                Wanted::Path(text) => found[index] = file_at(place, dir, text),
            }
        }
        if searched.is_empty() {
            return found;
        }
        let names: Vec<String> = (searched.iter())
            .map(|&index| wanted[index].name().to_owned())
            .collect();
        if let Some(paths) = self.find_all(place, &names) {
            for (index, path) in searched.into_iter().zip(paths) {
                found[index] = Some(path.is_some());
            }
        }
        found
    }
}

/// 检查 `place` 上的路径 `text` 是否存在且是文件，`dir` 是该位置上的目录。无法检查时返回
/// `None`。
fn file_at(place: &ToolPlace, dir: &Path, text: &str) -> Option<bool> {
    let Some(rest) = text.strip_prefix("~/") else {
        return place.has_file(dir, Path::new(text));
    };
    let home: PathBuf = match place {
        ToolPlace::Local => std::env::home_dir()?,
        ToolPlace::Wsl(_) => crate::wsl::home_dir(dir)?,
        ToolPlace::Remote(_) => crate::remote_env::home_dir(dir)?,
    };
    match winc_backend::fs::metadata(winc_backend::join(&home, rest)) {
        Ok(metadata) => Some(metadata.is_file()),
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => Some(false),
        Err(_) => None,
    }
}

#[cfg(test)]
mod tests;
