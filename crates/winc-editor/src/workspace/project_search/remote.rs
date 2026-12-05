//! 远端主机上的目录：把条件交给远端的服务进程，由它遍历、读文件并匹配，这里只收取结果。
//!
//! 文件不经连接传回本机。远端与本机用同一套规则（`winc_search`）匹配、解码和分行，搜出的位置
//! 与打开后的文本一致；有未保存修改的文件由远端报告遍历到了，这里按内存中的内容搜索。
//! 未部署 `winc-server` 时，SSH 命令模式优先运行远端 `rg --json` 或回退 `grep`/PowerShell。

use std::collections::HashSet;
use std::io::{self, BufRead, BufReader};
use std::sync::mpsc::Sender;

use ropey::Rope;
use winc_backend::remote::{self, Exec};
use winc_backend::{Location, Target};
use winc_config::Json;
use winc_search::host::{self, Exclusion, Mode, Record, Request};
use winc_search::{Filter, LineMatch, Searcher};

use super::*;

/// 交给一台远端主机的一次搜索。
pub(super) struct Remote {
    /// 在远端运行搜索的目录，也用来找到连接。
    at: PathBuf,
    target: Target,
    request: Request,
    /// `request.skip` 中各文件在本机的路径（有未保存修改的文档）。
    skipped: Vec<PathBuf>,
}

impl Remote {
    /// 改为只搜索目录下的依赖目录。
    pub(super) fn dependencies(mut self) -> Self {
        self.request.mode = Mode::Dependencies;
        self
    }
}

impl Walk {
    /// 返回遍历远端目录 `dirs` 的搜索，每个目录一个；`ignored` 为是否也搜索被忽略的文件。
    ///
    /// 「包含」「排除」相对于工作区的根目录；根目录不在同一台主机上时相对于这个目录。
    pub(super) fn tree_requests(&self, dirs: &[PathBuf], ignored: bool) -> Vec<Remote> {
        let root = winc_backend::locate(&self.root);
        (dirs.iter())
            .filter_map(|dir| {
                let at = winc_backend::locate(dir)?;
                let base = match &root {
                    Some(root) if root.target == at.target => root.path.clone(),
                    _ => at.path.clone(),
                };
                let paths = vec![at.path.clone()];
                Some(self.remote(dir.clone(), &at, Mode::Tree { ignored }, base, paths))
            })
            .collect()
    }

    /// 返回重新搜索远端文件 `files` 的搜索，每台主机一个。
    pub(super) fn file_requests(&self, files: Vec<PathBuf>) -> Vec<Remote> {
        let mut hosts: Vec<(Location, Vec<Vec<u8>>)> = Vec::new();
        for file in &files {
            let Some(at) = winc_backend::locate(file) else {
                continue;
            };
            match hosts.iter_mut().find(|(host, _)| host.target == at.target) {
                Some((_, paths)) => paths.push(at.path),
                None => hosts.push((at.clone(), vec![at.path])),
            }
        }
        (hosts.into_iter())
            .map(|(at, paths)| {
                let dir = winc_backend::virtual_path(&at.target, b"/");
                self.remote(dir, &at, Mode::Files, b"/".to_vec(), paths)
            })
            .collect()
    }

    /// 构造在 `at` 所在的主机上搜索 `paths` 的请求；匹配数的上限在发出时再定。
    fn remote(
        &self,
        dir: PathBuf,
        at: &Location,
        mode: Mode,
        root: Vec<u8>,
        paths: Vec<Vec<u8>>,
    ) -> Remote {
        let (skip, skipped) = (self.dirty.keys())
            .filter_map(|path| {
                let place = winc_backend::locate(path)?;
                (place.target == at.target).then(|| (place.path, path.clone()))
            })
            .unzip();
        let exclude = Exclusion::of(&dir);
        Remote {
            at: dir,
            target: at.target.clone(),
            request: Request {
                query: self.query.clone(),
                region: winc_search::text::region().map(str::to_owned),
                limit: MAX_RESULTS,
                mode,
                root,
                paths,
                skip,
                exclude,
            },
            skipped,
        }
    }

    /// 在远端搜索并把结果送给界面线程；远端没能搜完时记下结果不全。
    pub(super) fn search_remote(&self, remote: &Remote, sender: &Sender<Message>) {
        let Some(limit) = self.run.budget.remaining() else {
            return;
        };
        if self.run.budget.stopped() {
            return;
        }
        let searched = self.receive(remote, limit, sender);
        if searched.is_err() && !self.run.budget.stopped() {
            self.run.remote_failed.store(true, Relaxed);
        }
    }

    /// 发出请求，逐条收取远端送回的结果，直到远端报告搜完。
    ///
    /// # Errors
    ///
    /// 无法启动远端的搜索、连接中断、远端出错或送回的数据不合格式时返回对应的 `io::Error`。
    fn receive(&self, remote: &Remote, limit: usize, sender: &Sender<Message>) -> io::Result<()> {
        if !remote::has_server(&remote.target) {
            return self.receive_shell(remote, limit, sender);
        }
        let request = Request {
            limit,
            ..remote.request.clone()
        };
        let exec = Exec::this_server()
            .arg(host::SEARCH)
            .stdin(request.encode());
        let running = remote::spawn(&remote.at, &exec)?;
        self.run.watch(running.stopper());
        let mut input = BufReader::new(running);
        loop {
            let found = match host::read_record(&mut input)? {
                // 没有送回结束的一条就断了：远端出错或被结束。
                None => return Err(io::ErrorKind::UnexpectedEof.into()),
                Some(Record::End { truncated, gave_up }) => {
                    if truncated {
                        self.run.budget.mark_truncated();
                    }
                    if gave_up {
                        self.matcher.mark_gave_up();
                    }
                    return Ok(());
                }
                Some(Record::File {
                    path,
                    matches,
                    lossy,
                }) => Some((
                    winc_backend::virtual_path(&remote.target, &path),
                    matches,
                    lossy,
                )),
                Some(Record::Skipped(index)) => {
                    let path = remote
                        .skipped
                        .get(index)
                        .ok_or(io::ErrorKind::InvalidData)?;
                    (self.dirty.get(path))
                        .and_then(|rope| Searcher::new(&self.matcher, &self.run.budget).text(rope))
                        .map(|matches| (path.clone(), matches, false))
                }
            };
            if let Some((path, matches, lossy)) = found
                && self.emit(path, matches, lossy, sender).is_break()
            {
                self.run.stop();
                return Ok(());
            }
        }
    }

    /// SSH 命令模式下通过远端 `rg --json` / `grep` / PowerShell 完成搜索。
    fn receive_shell(
        &self,
        remote: &Remote,
        limit: usize,
        sender: &Sender<Message>,
    ) -> io::Result<()> {
        if matches!(remote.request.mode, Mode::Files) {
            for path_bytes in &remote.request.paths {
                if self.run.budget.stopped() {
                    return Ok(());
                }
                let path = winc_backend::virtual_path(&remote.target, path_bytes);
                let found = match self.dirty.get(&path) {
                    Some(rope) => Searcher::new(&self.matcher, &self.run.budget)
                        .text(rope)
                        .map(|matches| (matches, false)),
                    None => Searcher::new(&self.matcher, &self.run.budget).file(&path),
                };
                if let Some((matches, lossy)) = found
                    && self.emit(path, matches, lossy, sender).is_break()
                {
                    self.run.stop();
                    return Ok(());
                }
            }
            return Ok(());
        }

        let (search_dirs, ignored, apply_filter) = match remote.request.mode {
            Mode::Tree { ignored } => (vec![remote.at.clone()], ignored, true),
            Mode::Dependencies => {
                let deps = winc_search::dependency_folders(&remote.at);
                if deps.is_empty() {
                    return Ok(());
                }
                (deps, true, false)
            }
            Mode::Files => unreachable!(),
        };

        let filter = Filter::new(
            &self.root,
            &remote.request.query.include,
            &remote.request.query.exclude,
        )
        .map_err(io::Error::other)?;
        let skipped_set: HashSet<PathBuf> = remote.skipped.iter().cloned().collect();
        let windows = remote::host(&remote.target).is_some_and(remote::Host::is_windows);
        let has_rg = remote::capabilities(&remote.target).is_some_and(|c| c.has_rg);

        // 先搜索脏文档中落在目标目录下的部分。
        for path in &remote.skipped {
            if self.run.budget.stopped() {
                return Ok(());
            }
            let under = search_dirs.iter().any(|dir| path.starts_with(dir));
            if !under {
                continue;
            }
            if apply_filter && !filter.admits(path) {
                continue;
            }
            if let Some(rope) = self.dirty.get(path)
                && let Some(matches) = Searcher::new(&self.matcher, &self.run.budget).text(rope)
                && self.emit(path.clone(), matches, false, sender).is_break()
            {
                self.run.stop();
                return Ok(());
            }
        }

        for dir in &search_dirs {
            if self.run.budget.stopped() {
                return Ok(());
            }
            let Some(loc) = winc_backend::locate(dir) else {
                continue;
            };
            let target_arg = if windows {
                winc_backend::host_path::windows_text(&loc.path)
                    .unwrap_or_else(|| String::from_utf8_lossy(&loc.path).into_owned())
            } else {
                String::from_utf8_lossy(&loc.path).into_owned()
            };
            if has_rg {
                self.search_shell_rg(
                    dir,
                    &remote.target,
                    &target_arg,
                    &remote.request.query,
                    ignored,
                    apply_filter,
                    &skipped_set,
                    limit,
                    sender,
                )?;
            } else if windows {
                self.search_shell_powershell(
                    dir,
                    &remote.target,
                    &target_arg,
                    &remote.request.query,
                    apply_filter.then_some(&filter),
                    &skipped_set,
                    limit,
                    sender,
                )?;
            } else {
                self.search_shell_grep(
                    dir,
                    &remote.target,
                    &target_arg,
                    &remote.request.query,
                    ignored,
                    apply_filter.then_some(&filter),
                    &skipped_set,
                    limit,
                    sender,
                )?;
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn search_shell_rg(
        &self,
        dir: &Path,
        target: &Target,
        target_arg: &str,
        query: &Query,
        ignored: bool,
        apply_filter: bool,
        skipped: &HashSet<PathBuf>,
        limit: usize,
        sender: &Sender<Message>,
    ) -> io::Result<()> {
        let mut exec = Exec::new("rg")
            .arg("--json")
            .arg("--no-config")
            .arg("--hidden")
            .arg("--glob")
            .arg("!.git")
            .arg("--glob")
            .arg("!.jj");
        if query.case_sensitive {
            exec = exec.arg("--case-sensitive");
        } else {
            exec = exec.arg("--ignore-case");
        }
        if query.whole_word {
            exec = exec.arg("--word-regexp");
        }
        if !query.regex {
            exec = exec.arg("--fixed-strings");
        }
        if ignored {
            exec = exec.arg("--no-ignore");
        }
        if apply_filter {
            for pat in split_globs(&query.include) {
                exec = exec.arg("--glob").arg(pat);
            }
            for pat in split_globs(&query.exclude) {
                exec = exec.arg("--glob").arg(format!("!{pat}"));
            }
        }
        exec = exec.arg("--").arg(&query.text).arg(target_arg);

        let running = remote::spawn(dir, &exec)?;
        self.run.watch(running.stopper());
        let mut reader = BufReader::new(running);
        let mut line = String::new();
        let mut current: Option<(PathBuf, Vec<LineMatch>)> = None;

        loop {
            line.clear();
            let read = reader.read_line(&mut line)?;
            if read == 0 {
                break;
            }
            if self.run.budget.stopped() {
                break;
            }
            let Some((path_text, event)) = parse_rg_json_line(&line) else {
                continue;
            };
            match event {
                RgEvent::Match {
                    line_number,
                    line_text,
                    submatch,
                } => {
                    let vpath = to_virtual(target, &path_text);
                    if skipped.contains(&vpath) {
                        continue;
                    }
                    let line_idx = line_number.saturating_sub(1);
                    let mut matched = winc_search::search_lines(
                        &self.matcher,
                        &Rope::from_str(&line_text),
                        limit,
                    );
                    for m in &mut matched {
                        m.line = line_idx;
                    }
                    if matched.is_empty()
                        && let Some((s, e)) = submatch
                        && s <= e
                        && e <= line_text.len()
                        && line_text.is_char_boundary(s)
                        && line_text.is_char_boundary(e)
                    {
                        matched.push(fallback_line_match(line_idx, &line_text, s, e));
                    }
                    if matched.is_empty() {
                        continue;
                    }
                    match &mut current {
                        Some((cur_path, buf)) if *cur_path == vpath => {
                            buf.extend(matched);
                        }
                        Some((cur_path, buf)) => {
                            let prev_path = std::mem::replace(cur_path, vpath);
                            let prev_matches = std::mem::take(buf);
                            *buf = matched;
                            if self.emit(prev_path, prev_matches, false, sender).is_break() {
                                self.run.stop();
                                return Ok(());
                            }
                        }
                        None => {
                            current = Some((vpath, matched));
                        }
                    }
                }
                RgEvent::End => {
                    if let Some((cur_path, buf)) = current.take()
                        && self.emit(cur_path, buf, false, sender).is_break()
                    {
                        self.run.stop();
                        return Ok(());
                    }
                }
            }
        }
        if let Some((cur_path, buf)) = current.take()
            && self.emit(cur_path, buf, false, sender).is_break()
        {
            self.run.stop();
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn search_shell_grep(
        &self,
        dir: &Path,
        target: &Target,
        target_arg: &str,
        query: &Query,
        ignored: bool,
        filter: Option<&Filter>,
        skipped: &HashSet<PathBuf>,
        limit: usize,
        sender: &Sender<Message>,
    ) -> io::Result<()> {
        let mut exec = Exec::new("grep")
            .arg("-rnI")
            .arg("--exclude-dir=.git")
            .arg("--exclude-dir=.jj");
        if !ignored {
            exec = exec.arg("--exclude-dir=node_modules");
        }
        if !query.case_sensitive {
            exec = exec.arg("-i");
        }
        if query.whole_word {
            exec = exec.arg("-w");
        }
        if query.regex {
            exec = exec.arg("-E");
        } else {
            exec = exec.arg("-F");
        }
        exec = exec.arg("--").arg(&query.text).arg(target_arg);

        let running = remote::spawn(dir, &exec)?;
        self.run.watch(running.stopper());
        self.consume_colon_lines(running, target, filter, skipped, limit, sender)
    }

    #[allow(clippy::too_many_arguments)]
    fn search_shell_powershell(
        &self,
        dir: &Path,
        target: &Target,
        target_arg: &str,
        query: &Query,
        filter: Option<&Filter>,
        skipped: &HashSet<PathBuf>,
        limit: usize,
        sender: &Sender<Message>,
    ) -> io::Result<()> {
        const PS_SEARCH: &str = concat!(
            "$root=$args[0];$pat=$args[1];$cs=($args[2] -eq '1');$re=($args[3] -eq '1');",
            "$st=New-Object Collections.Stack;$st.Push($root);",
            "while($st.Count -gt 0){$d=$st.Pop();",
            "try{$es=[IO.Directory]::GetFileSystemEntries($d)}catch{continue};",
            "foreach($p in $es){$n=[IO.Path]::GetFileName($p);",
            "if($n -eq '.git' -or $n -eq '.jj'){continue};",
            "$at=[IO.File]::GetAttributes($p);",
            "if($at -band [IO.FileAttributes]::Directory){",
            "if(-not ($at -band [IO.FileAttributes]::ReparsePoint)){$st.Push($p)}",
            "}else{try{",
            "$res=if($cs){Select-String -LiteralPath $p -Pattern $pat -SimpleMatch:(-not $re) -CaseSensitive}else{Select-String -LiteralPath $p -Pattern $pat -SimpleMatch:(-not $re)};",
            "foreach($m in $res){[Console]::OpenStandardOutput().Write([Text.Encoding]::UTF8.GetBytes(($m.Path+':'+$m.LineNumber+':'+$m.Line+[char]10)))}}catch{}}}}"
        );
        let exec = Exec::new("powershell")
            .arg("-NoLogo")
            .arg("-NoProfile")
            .arg("-NonInteractive")
            .arg("-Command")
            .arg(PS_SEARCH)
            .arg(target_arg)
            .arg(&query.text)
            .arg(if query.case_sensitive { "1" } else { "0" })
            .arg(if query.regex { "1" } else { "0" });

        let running = remote::spawn(dir, &exec)?;
        self.run.watch(running.stopper());
        self.consume_colon_lines(running, target, filter, skipped, limit, sender)
    }

    fn consume_colon_lines(
        &self,
        running: remote::Running,
        target: &Target,
        filter: Option<&Filter>,
        skipped: &HashSet<PathBuf>,
        limit: usize,
        sender: &Sender<Message>,
    ) -> io::Result<()> {
        let mut reader = BufReader::new(running);
        let mut line = String::new();
        let mut current: Option<(PathBuf, Vec<LineMatch>)> = None;

        loop {
            line.clear();
            if reader.read_line(&mut line)? == 0 || self.run.budget.stopped() {
                break;
            }
            let Some((path_str, line_num, text)) =
                parse_colon_match(line.trim_end_matches(['\r', '\n']))
            else {
                continue;
            };
            let vpath = to_virtual(target, path_str);
            if skipped.contains(&vpath) {
                continue;
            }
            if let Some(filter) = filter
                && !filter.admits(&vpath)
            {
                continue;
            }
            let line_idx = line_num.saturating_sub(1);
            let mut matched =
                winc_search::search_lines(&self.matcher, &Rope::from_str(text), limit);
            for m in &mut matched {
                m.line = line_idx;
            }
            if matched.is_empty() {
                continue;
            }
            match &mut current {
                Some((cur_path, buf)) if *cur_path == vpath => buf.extend(matched),
                Some((cur_path, buf)) => {
                    let prev_path = std::mem::replace(cur_path, vpath);
                    let prev_matches = std::mem::take(buf);
                    *buf = matched;
                    if self.emit(prev_path, prev_matches, false, sender).is_break() {
                        self.run.stop();
                        return Ok(());
                    }
                }
                None => current = Some((vpath, matched)),
            }
        }
        if let Some((cur_path, buf)) = current.take()
            && self.emit(cur_path, buf, false, sender).is_break()
        {
            self.run.stop();
        }
        Ok(())
    }
}

enum RgEvent {
    Match {
        line_number: usize,
        line_text: String,
        submatch: Option<(usize, usize)>,
    },
    End,
}

fn parse_rg_json_line(line: &str) -> Option<(String, RgEvent)> {
    let root = Json::parse(line)?;
    let kind = root.get("type")?.as_str()?;
    let data = root.get("data")?;
    let path_text = data.get("path")?.get("text")?.as_str()?.to_owned();
    match kind {
        "match" => {
            let line_number = data.get("line_number")?.as_number()? as usize;
            let raw_text = data.get("lines")?.get("text")?.as_str()?;
            let line_text = raw_text.trim_end_matches(['\r', '\n']).to_owned();
            let submatch = data
                .get("submatches")
                .and_then(Json::as_array)
                .and_then(|arr| arr.first())
                .and_then(|first| {
                    let start = first.get("start")?.as_number()? as usize;
                    let end = first.get("end")?.as_number()? as usize;
                    Some((start, end))
                });
            Some((
                path_text,
                RgEvent::Match {
                    line_number,
                    line_text,
                    submatch,
                },
            ))
        }
        "end" => Some((path_text, RgEvent::End)),
        _ => None,
    }
}

fn parse_colon_match(line: &str) -> Option<(&str, usize, &str)> {
    // Windows 路径可能以盘符 `C:\...` 开头，从索引 2 起找冒号。
    let start = if line.as_bytes().get(1) == Some(&b':') {
        2
    } else {
        0
    };
    let c1 = line[start..].find(':')? + start;
    let rest = &line[c1 + 1..];
    let c2 = rest.find(':')?;
    let line_num: usize = rest[..c2].parse().ok()?;
    Some((&line[..c1], line_num, &rest[c2 + 1..]))
}

fn to_virtual(target: &Target, host_path: &str) -> PathBuf {
    if let Some(wire) = winc_backend::host_path::from_windows_text(host_path) {
        winc_backend::virtual_path(target, &wire)
    } else {
        winc_backend::virtual_path(target, host_path.as_bytes())
    }
}

fn split_globs(input: &str) -> Vec<String> {
    input
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.strip_prefix("./").unwrap_or(s).to_owned())
        .collect()
}

fn fallback_line_match(line: usize, text: &str, start: usize, end: usize) -> LineMatch {
    let trimmed = text.trim_start();
    let indent = text.len() - trimmed.len();
    let s = start.saturating_sub(indent);
    let e = end.saturating_sub(indent).min(trimmed.len());
    let cols_start = text[..start].chars().count();
    let cols_end = cols_start + text[start..end].chars().count();
    LineMatch {
        line,
        cols: cols_start..cols_end,
        preview: trimmed.to_owned(),
        highlight: s..e,
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn parses_rg_json_and_colon_match_lines() {
        let rg_line = r#"{"type":"match","data":{"path":{"text":"/srv/src/main.rs"},"lines":{"text":"    fn hello_world() {}\n"},"line_number":12,"absolute_offset":100,"submatches":[{"match":{"text":"hello"},"start":7,"end":12}]}}"#;
        let (path, ev) = parse_rg_json_line(rg_line).unwrap();
        assert_eq!(path, "/srv/src/main.rs");
        match ev {
            RgEvent::Match {
                line_number,
                line_text,
                submatch,
            } => {
                assert_eq!(line_number, 12);
                assert_eq!(line_text, "    fn hello_world() {}");
                assert_eq!(submatch, Some((7, 12)));
            }
            RgEvent::End => panic!("expected match"),
        }

        assert_eq!(
            parse_colon_match("/srv/a.rs:42:let x = 1;"),
            Some(("/srv/a.rs", 42, "let x = 1;"))
        );
        assert_eq!(
            parse_colon_match(r"C:\proj\a.rs:7:foo:bar"),
            Some((r"C:\proj\a.rs", 7, "foo:bar"))
        );
    }

    #[test]
    #[allow(clippy::disallowed_methods, reason = "测试只在临时目录准备本地文件")]
    fn shell_search_finds_matches_and_respects_dirty_files() {
        let dir = std::env::temp_dir().join(format!("winc-search-shell-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let disk_file = dir.join("a.txt");
        let dirty_file = dir.join("b.txt");
        std::fs::write(&disk_file, b"needle on disk\nother\n").unwrap();
        std::fs::write(&dirty_file, b"needle on disk\n").unwrap();

        let target = Target::new("search-shell-test").unwrap();
        remote::register(target.clone(), remote::Connection::local_shell());
        let root = winc_backend::virtual_path(&target, dir.as_os_str().as_encoded_bytes());
        let dirty_vpath =
            winc_backend::virtual_path(&target, dirty_file.as_os_str().as_encoded_bytes());

        let query = Query {
            text: "needle".to_owned(),
            ..Query::default()
        };
        let mut search = ProjectSearch::default();
        search.start(
            &root,
            &query,
            vec![(dirty_vpath.clone(), Rope::from_str("clean in memory\n"))],
            || {},
        );
        search.wait();

        assert!(!search.remote_failed());
        assert_eq!(search.results.len(), 1);
        assert_eq!(search.results[0].relative, "a.txt");
        assert_eq!(search.results[0].matches[0].line, 0);

        let _ = mpsc::channel::<()>();
        remote::disconnect(&target);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
