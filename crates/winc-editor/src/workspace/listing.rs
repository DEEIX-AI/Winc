//! 由远端服务进程按工作区的忽略规则列出路径；未部署服务进程时以 SSH 命令回退。

use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use winc_backend::remote::{self, Exec};
use winc_search::Probe;
use winc_search::host::{self, Listing};

/// 由远端的服务进程查看根目录 `root` 下的各个路径（见 [`winc_search::probe`]），一次往返；任务
/// 被取消、无法启动或连接中断时返回 `None`。
pub(super) fn probe_remote(
    root: &Path,
    paths: &[String],
    layers: Option<usize>,
    cancel: &AtomicBool,
) -> Option<Vec<Probe>> {
    let at = winc_backend::locate(root)?;
    if !remote::has_server(&at.target) {
        return probe_remote_shell(root, &at, paths, layers, cancel);
    }
    let listing = Listing {
        root: at.path,
        paths: paths.to_vec(),
        layers,
        exclude: host::Exclusion::of(root),
    };
    let exec = Exec::this_server().arg(host::FILES).stdin(listing.encode());
    let mut input = std::io::BufReader::new(winc_backend::remote::spawn(root, &exec).ok()?);
    let mut found = Vec::with_capacity(paths.len());
    while found.len() < paths.len() {
        // 放弃读取时远端的进程随之结束。
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        found.push(host::read_probe(&mut input).ok()??);
    }
    Some(found)
}

/// SSH 命令模式下查看远端工作区的文件列表或增量路径变化。
fn probe_remote_shell(
    root: &Path,
    at: &winc_backend::Location,
    paths: &[String],
    layers: Option<usize>,
    cancel: &AtomicBool,
) -> Option<Vec<Probe>> {
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    if paths.len() == 1 && paths[0].is_empty() {
        let probe = collect_tree_shell(root, at, layers, cancel)?;
        return Some(vec![probe]);
    }
    let mut results = Vec::with_capacity(paths.len());
    for rel in paths {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let target_path = if rel.is_empty() {
            root.to_path_buf()
        } else {
            winc_backend::join(root, rel)
        };
        let Ok(meta) = winc_backend::fs::metadata(&target_path) else {
            results.push(Probe::Missing);
            continue;
        };
        let (_, rules) = winc_search::rules_for(&target_path);
        if rules.excludes(&target_path, meta.is_dir()) {
            results.push(Probe::Unlisted);
            continue;
        }
        if meta.is_file() {
            results.push(Probe::File);
            continue;
        }
        if meta.is_dir() {
            let sub_at = winc_backend::locate(&target_path)?;
            let sub_layers = layers.map(|l| {
                let depth = rel.split('/').filter(|s| !s.is_empty()).count();
                l.saturating_sub(depth)
            });
            let Some(Probe::Dir { files, dirs }) =
                collect_tree_shell(&target_path, &sub_at, sub_layers, cancel)
            else {
                return None;
            };
            let prefix = rel.trim_end_matches('/');
            let join_rel = |child: String| {
                if prefix.is_empty() {
                    child
                } else if child.is_empty() {
                    prefix.to_owned()
                } else {
                    format!("{prefix}/{child}")
                }
            };
            let files = files.into_iter().map(join_rel).collect();
            let dirs = dirs.into_iter().map(join_rel).collect();
            results.push(Probe::Dir { files, dirs });
        } else {
            results.push(Probe::Unlisted);
        }
    }
    Some(results)
}

fn collect_tree_shell(
    root: &Path,
    at: &winc_backend::Location,
    layers: Option<usize>,
    cancel: &AtomicBool,
) -> Option<Probe> {
    let windows = remote::host(&at.target).is_some_and(remote::Host::is_windows);
    let caps = remote::capabilities(&at.target);
    let max_depth = layers.map(|l| l.max(1));

    let exec = if windows {
        let win_root = winc_backend::host_path::windows_text(&at.path)
            .unwrap_or_else(|| String::from_utf8_lossy(&at.path).into_owned());
        const PS_LIST: &str = concat!(
            "$r=$args[0];$d=[int]$args[1];",
            "$base=$r.TrimEnd('\\','/').Length+1;",
            "$st=New-Object Collections.Stack;$st.Push(@($r,0));",
            "while($st.Count -gt 0){$item=$st.Pop();$dir=$item[0];$dep=$item[1];",
            "try{$es=[IO.Directory]::GetFileSystemEntries($dir)}catch{continue};",
            "foreach($p in $es){$n=[IO.Path]::GetFileName($p);",
            "if($n -eq '.git' -or $n -eq '.jj'){continue};",
            "$at=[IO.File]::GetAttributes($p);",
            "if($at -band [IO.FileAttributes]::Directory){",
            "if(-not ($at -band [IO.FileAttributes]::ReparsePoint) -and ($d -le 0 -or $dep+1 -lt $d)){$st.Push(@($p,$dep+1))}",
            "}else{[Console]::OpenStandardOutput().Write([Text.Encoding]::UTF8.GetBytes(($p.Substring($base).Replace('\\','/')+[char]0)))}}}"
        );
        Exec::new("powershell")
            .arg("-NoLogo")
            .arg("-NoProfile")
            .arg("-NonInteractive")
            .arg("-Command")
            .arg(PS_LIST)
            .arg(win_root)
            .arg(max_depth.unwrap_or(0).to_string())
    } else if caps.as_ref().is_some_and(|c| c.has_rg) {
        let mut exec = Exec::new("rg")
            .arg("--files")
            .arg("--hidden")
            .arg("--no-config")
            .arg("--glob")
            .arg("!.git")
            .arg("--glob")
            .arg("!.jj")
            .arg("-0");
        if let Some(depth) = max_depth {
            exec = exec.arg("--max-depth").arg(depth.to_string());
        }
        exec
    } else {
        let depth_arg = max_depth
            .map(|d| format!("-maxdepth {d}"))
            .unwrap_or_default();
        let has_git = caps.as_ref().is_some_and(|c| c.has_git) && max_depth.is_none();
        let script = if has_git {
            concat!(
                "if git rev-parse --is-inside-work-tree >/dev/null 2>&1; then\n",
                "  git ls-files -z --cached --others --exclude-standard\n",
                "else\n",
                "  find . \\( -name .git -o -name .jj \\) -prune -o -type f -exec printf '%s\\0' {} +\n",
                "fi\n",
            )
            .to_owned()
        } else {
            format!(
                "find . {depth_arg} \\( -name .git -o -name .jj \\) -prune -o -type f -exec printf '%s\\0' {{}} +\n"
            )
        };
        Exec::new("sh").arg("-c").arg(script)
    };

    let out = remote::exec(root, &exec, &|| cancel.load(Ordering::Relaxed)).ok()?;
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    if out.code != Some(0) && out.stdout.is_empty() {
        return None;
    }

    let (_, rules) = winc_search::rules_for(root);
    let mut files = Vec::new();
    let mut dir_set = HashSet::new();
    for entry in out.stdout.split(|&b| b == 0) {
        if entry.is_empty() {
            continue;
        }
        let raw = String::from_utf8_lossy(entry);
        let rel = raw.trim_start_matches("./").replace('\\', "/");
        if rel.is_empty() || rel == "." {
            continue;
        }
        if let Some(limit) = max_depth
            && rel.split('/').count() > limit
        {
            continue;
        }
        let full = winc_backend::join(root, &rel);
        if rules.excludes(&full, false) {
            continue;
        }
        // 检查各级祖先目录是否被规则排除。
        let mut excluded_parent = false;
        let mut cursor = rel.as_str();
        while let Some((parent, _)) = cursor.rsplit_once('/') {
            let p_full = winc_backend::join(root, parent);
            if rules.excludes(&p_full, true) {
                excluded_parent = true;
                break;
            }
            dir_set.insert(parent.to_owned());
            cursor = parent;
        }
        if excluded_parent {
            continue;
        }
        files.push(rel);
    }

    let mut dirs: Vec<String> = dir_set.into_iter().collect();
    dirs.sort();
    Some(Probe::Dir { files, dirs })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use winc_backend::remote::{Connection, disconnect, register};
    use winc_backend::{Target, virtual_path};

    #[test]
    #[allow(clippy::disallowed_methods, reason = "测试只在临时目录准备本地文件")]
    fn shell_probe_remote_lists_files_and_incremental_paths() {
        let dir = std::env::temp_dir().join(format!("winc-listing-shell-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/main.rs"), b"fn main() {}").unwrap();
        std::fs::write(dir.join("README.md"), b"hi").unwrap();

        let target = Target::new("listing-shell-test").unwrap();
        register(target.clone(), Connection::local_shell());
        let root = virtual_path(&target, dir.as_os_str().as_encoded_bytes());
        let cancel = AtomicBool::new(false);

        let probes = probe_remote(&root, &[String::new()], None, &cancel).unwrap();
        match &probes[0] {
            Probe::Dir { files, dirs } => {
                assert!(files.contains(&"src/main.rs".to_owned()), "files={files:?}");
                assert!(files.contains(&"README.md".to_owned()), "files={files:?}");
                assert!(dirs.contains(&"src".to_owned()), "dirs={dirs:?}");
            }
            other => panic!("unexpected probe: {other:?}"),
        }

        let inc = probe_remote(
            &root,
            &[
                "README.md".to_owned(),
                "missing.txt".to_owned(),
                "src".to_owned(),
            ],
            None,
            &cancel,
        )
        .unwrap();
        assert_eq!(inc[0], Probe::File);
        assert_eq!(inc[1], Probe::Missing);
        assert!(
            matches!(&inc[2], Probe::Dir { files, .. } if files == &["src/main.rs".to_owned()])
        );

        disconnect(&target);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
