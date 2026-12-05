//! 在后台读好展开目录、定位文件要用到的目录。
//!
//! 界面线程上先问要读哪些（[`Workspace::fetch_to_expand`]、[`Workspace::fetch_to_reveal`]），读
//! 交给后台（[`DirFetch::run`]），读好后放进缓存（[`Workspace::adopt`]）再展开或定位：这一步
//! 只用缓存，不访问磁盘。

use winc_backend::remote::Exec;
use winc_search::host::{self, Descent};

use super::scan::read_together;
use super::*;

/// 要在后台读的目录，见 [`Workspace::fetch_to_expand`]、[`Workspace::fetch_to_reveal`]。
#[derive(Debug)]
pub struct DirFetch {
    root: PathBuf,
    /// 先读的目录；读到的子目录中已展开的（`expanded`）继续读，它们随后也要显示。
    dirs: Vec<PathBuf>,
    expanded: HashSet<PathBuf>,
    /// 是否继续读唯一的子目录：展开时它们合并显示为一行。
    chain: bool,
    /// 递归展开时最多找的目录数和目录项数；`None` 为不递归。
    limits: Option<(usize, usize)>,
    /// 读目录的方式。
    listing: Listing,
}

/// 后台读好的目录内容，见 [`DirFetch::run`]，交给 [`Workspace::adopt`]。
#[derive(Debug)]
pub struct DirFetched {
    root: PathBuf,
    /// 读到的各目录的内容；读不出来的不在其中。
    listed: Vec<(PathBuf, Vec<DirEntry>)>,
    /// 递归展开时要展开的各级目录，见 [`Workspace::expand_dirs`]。
    expand: Vec<PathBuf>,
    /// 递归展开时是否因目录太多只找了一部分。
    limited: bool,
    /// 读目录的方式。
    listing: Listing,
}

/// 递归展开的范围，见 [`Workspace::expand_dirs`]。
#[derive(Debug, Default)]
pub struct Expansion {
    /// 要展开的各级目录；为空时只展开那一行本身。
    pub dirs: Vec<PathBuf>,
    /// 是否因目录太多只展开了一部分（见 [`EXPAND_DIRS`]）。
    pub limited: bool,
}

impl DirFetch {
    /// 读出各目录的内容；递归展开时同时找出要展开的各级目录。
    ///
    /// 访问磁盘，耗时没有上限，在后台线程上调用。
    pub fn run(self) -> DirFetched {
        let listing = self.listing;
        let mut fetched = DirFetched {
            root: self.root,
            listed: Vec::new(),
            expand: Vec::new(),
            limited: false,
            listing,
        };
        let mut queue = self.dirs;
        if let Some((dirs, entries)) = self.limits {
            for dir in queue.clone() {
                let (found, limited) = descend(&dir, dirs, entries);
                fetched.limited |= limited;
                queue.extend(found.iter().cloned());
                fetched.expand.extend(found);
            }
        }

        // 一轮读完队列中的目录，读到的子目录中要显示的放进下一轮。远端的各个目录互不依赖，
        // 每个要等一次往返，同一轮的一起读。
        let remote = winc_backend::is_remote(&fetched.root) && winc_backend::remote::may_block();
        let mut seen: HashSet<PathBuf> = HashSet::new();
        while !queue.is_empty() {
            let round: Vec<PathBuf> = (queue.drain(..))
                .filter(|dir| seen.insert(dir.clone()))
                .collect();
            let read = match remote {
                true => read_together(&round, &|dir| list_dir_with(dir, listing)),
                false => round
                    .iter()
                    .map(|dir| list_dir_with(dir, listing))
                    .collect(),
            };
            for (dir, children) in round.into_iter().zip(read) {
                let Ok(children) = children else {
                    continue;
                };
                let sole = sole_folder(&children).filter(|_| self.chain);
                queue.extend(sole.map(|only| only.path.clone()));
                let open = |child: &&DirEntry| {
                    child.kind == EntryKind::Dir && self.expanded.contains(&child.path)
                };
                queue.extend(children.iter().filter(open).map(|child| child.path.clone()));
                fetched.listed.push((dir, children));
            }
        }
        fetched
    }
}

/// 返回递归展开 `path` 时要展开的各级目录（含它自己），以及是否因超过上限只找了一部分；规则见
/// [`winc_search::descend`]。远端的目录由远端的服务进程一次找出；没能找出时返回空，只展开这一行。
fn descend(path: &Path, dirs: usize, entries: usize) -> (Vec<PathBuf>, bool) {
    let Some(at) = winc_backend::locate(path) else {
        return winc_search::descend(path, dirs, entries);
    };
    if !winc_backend::remote::has_server(&at.target) {
        return descend_shell(path, &at, dirs);
    }
    let descent = Descent {
        path: at.path,
        dirs,
        entries,
        exclude: host::Exclusion::of(path),
    };
    let exec = Exec::this_server().arg(host::DIRS).stdin(descent.encode());
    let found = winc_backend::remote::spawn(path, &exec)
        .and_then(|running| host::read_dirs(&mut std::io::BufReader::new(running)));
    match found {
        Ok((found, limited)) => {
            let found = (found.iter()).map(|dir| winc_backend::virtual_path(&at.target, dir));
            (found.collect(), limited)
        }
        Err(_) => (Vec::new(), false),
    }
}

/// SSH 命令模式下用单次远端命令递归收集要展开的目录。
fn descend_shell(path: &Path, at: &winc_backend::Location, dirs: usize) -> (Vec<PathBuf>, bool) {
    if dirs == 0 {
        return (Vec::new(), false);
    }
    let windows =
        winc_backend::remote::host(&at.target).is_some_and(winc_backend::remote::Host::is_windows);
    let cap = dirs.saturating_add(1);
    let exec = if windows {
        let win_root = winc_backend::host_path::windows_text(&at.path)
            .unwrap_or_else(|| String::from_utf8_lossy(&at.path).into_owned());
        const PS_DIRS: &str = concat!(
            "$r=$args[0];$max=[int]$args[1];",
            "$st=New-Object Collections.Queue;$st.Enqueue($r);$n=0;",
            "$o=[Console]::OpenStandardOutput();$u=[Text.Encoding]::UTF8;",
            "while($st.Count -gt 0 -and $n -lt $max){$d=$st.Dequeue();",
            "$p=$d.Replace('\\','/');if(-not $p.StartsWith('/')){$p='/'+$p};",
            "$o.Write($u.GetBytes($p+[char]0));$n++;",
            "try{$es=[IO.Directory]::GetDirectories($d)}catch{continue};",
            "foreach($c in $es){$bn=[IO.Path]::GetFileName($c);if($bn -eq '.git' -or $bn -eq '.jj'){continue};",
            "$at=[IO.File]::GetAttributes($c);if(-not ($at -band [IO.FileAttributes]::ReparsePoint)){$st.Enqueue($c)}}}"
        );
        Exec::new("powershell")
            .arg("-NoLogo")
            .arg("-NoProfile")
            .arg("-NonInteractive")
            .arg("-Command")
            .arg(PS_DIRS)
            .arg(win_root)
            .arg(cap.to_string())
    } else {
        const SH_DIRS: &str = concat!(
            "find . \\( -name .git -o -name .jj \\) -prune -o -type d -print | ",
            "head -n \"$1\""
        );
        Exec::new("sh")
            .arg("-c")
            .arg(SH_DIRS)
            .arg("winc")
            .arg(cap.to_string())
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let Ok(out) =
        winc_backend::remote::exec(path, &exec, &|| std::time::Instant::now() >= deadline)
    else {
        return (Vec::new(), false);
    };
    let mut found = Vec::new();
    let (_, rules) = winc_search::rules_for(path);
    let delim = if windows { b'\0' } else { b'\n' };
    for raw in out.stdout.split(|&b| b == delim) {
        if raw.is_empty() {
            continue;
        }
        let item = if windows {
            winc_backend::virtual_path(&at.target, raw)
        } else {
            let s = String::from_utf8_lossy(raw);
            let rel = s.trim_start_matches("./");
            if rel.is_empty() || rel == "." {
                path.to_path_buf()
            } else {
                winc_backend::join(path, rel)
            }
        };
        if item != path && rules.excludes(&item, true) {
            continue;
        }
        found.push(item);
        if found.len() >= cap {
            break;
        }
    }
    let limited = found.len() > dirs;
    found.truncate(dirs);
    (found, limited)
}

impl Workspace {
    /// 返回展开第 `index` 行之前要在后台读的目录；`all` 为真时是递归展开。
    ///
    /// 这一行不是目录、下标越界，或不递归而它的内容已经读过时返回 `None`：直接展开即可。远端
    /// 的目录不递归时也返回 `None`，展开后由 [`Workspace::take_missing`] 补入内容。
    pub fn fetch_to_expand(&self, index: usize, all: bool) -> Option<DirFetch> {
        self.fetch_within(index, all.then_some((EXPAND_DIRS, EXPAND_ENTRIES)))
    }

    /// 同 [`Self::fetch_to_expand`]；`limits` 是递归展开的目录数和目录项数上限，`None` 为不递归。
    pub(super) fn fetch_within(
        &self,
        index: usize,
        limits: Option<(usize, usize)>,
    ) -> Option<DirFetch> {
        let entry = self.rows.get(index).filter(|e| e.kind == EntryKind::Dir)?;
        let known = self.children.contains_key(&entry.path);
        if limits.is_none() && (known || winc_backend::is_remote(&self.root)) {
            return None;
        }
        Some(DirFetch {
            root: self.root.clone(),
            dirs: vec![entry.path.clone()],
            expanded: self.expanded.clone(),
            chain: self.compact,
            limits,
            listing: self.listing,
        })
    }

    /// 返回在树中定位 `path` 之前要在后台读的目录：它的各级上级目录中还没有读过的。
    ///
    /// 都已读过、`path` 不在工作区内，或工作区在远端（定位后由 [`Workspace::take_missing`] 补入
    /// 内容）时返回 `None`：直接调用 [`Workspace::reveal`] 即可。
    pub fn fetch_to_reveal(&self, path: &Path) -> Option<DirFetch> {
        if winc_backend::is_remote(&self.root) {
            return None;
        }
        let folder = self.folder_of(path)?;
        let dirs: Vec<PathBuf> = (path.ancestors().skip(1))
            .take_while(|dir| dir.starts_with(folder))
            .filter(|dir| !self.children.contains_key(*dir))
            .map(Path::to_path_buf)
            .collect();
        (!dirs.is_empty()).then(|| DirFetch {
            root: self.root.clone(),
            dirs,
            expanded: self.expanded.clone(),
            chain: false,
            limits: None,
            listing: self.listing,
        })
    }

    /// 把后台读好的目录内容 `fetched` 放进缓存，返回递归展开的范围；不改可见的行。
    ///
    /// 已有缓存的目录保留原来的内容：它由文件监视保持最新。读的是另一个工作区（期间换了目录）
    /// 时什么也不做，返回 `None`。
    pub fn adopt(&mut self, fetched: DirFetched) -> Option<Expansion> {
        if fetched.root != self.root {
            return None;
        }
        let stale_order = fetched.listing.order != self.listing.order;
        let need_metadata = self.listing.metadata() && !fetched.listing.metadata();
        for (dir, mut children) in fetched.listed {
            if stale_order {
                sort_entries(&mut children, self.listing.order);
            }
            if need_metadata && !children.is_empty() && !self.children.contains_key(&dir) {
                self.missing.want(dir.clone());
            }
            self.children.entry(dir).or_insert_with(|| children.into());
        }
        Some(Expansion {
            dirs: fetched.expand,
            limited: fetched.limited,
        })
    }

    /// 展开第 `index` 行的目录和 `dirs` 中的各级目录（[`Expansion::dirs`]）；`dirs` 为空时只展开
    /// 这一行。文件行和越界下标不做任何事。
    ///
    /// 各目录的内容已由 [`Workspace::adopt`] 放进缓存时不访问磁盘。
    pub fn expand_dirs(&mut self, index: usize, dirs: Vec<PathBuf>) {
        let Some(entry) = self.rows.get(index).filter(|e| e.kind == EntryKind::Dir) else {
            return;
        };
        match dirs.is_empty() {
            true => self.expand_chain(entry.path.clone()),
            false => self.expanded.extend(dirs),
        }
        self.rebuild();
    }
}

#[cfg(all(test, unix))]
mod shell_tests {
    use super::*;
    use winc_backend::remote::{Connection, disconnect, register};
    use winc_backend::{Target, virtual_path};

    #[test]
    #[allow(clippy::disallowed_methods, reason = "测试只在临时目录准备本地目录")]
    fn shell_descend_collects_nested_dirs_and_respects_limit() {
        let dir = std::env::temp_dir().join(format!("winc-descend-shell-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        std::fs::create_dir_all(dir.join("c")).unwrap();

        let target = Target::new("descend-shell-test").unwrap();
        register(target.clone(), Connection::local_shell());
        let root = virtual_path(&target, dir.as_os_str().as_encoded_bytes());

        let (found, limited) = descend(&root, 10, 100);
        assert!(!limited);
        assert_eq!(found.len(), 4);

        let (found_lim, limited2) = descend(&root, 2, 100);
        assert!(limited2);
        assert_eq!(found_lim.len(), 2);

        disconnect(&target);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
