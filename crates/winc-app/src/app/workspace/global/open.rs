//! 结果对应的文档：只在打开的文件中搜索时（「包含」右端的开关）收集打开的文档，并按结果的键找回
//! 已打开的文档。未命名的文档在结果中以键（[`winc_editor::untitled_key`]）区分，打开、替换、取
//! 一行文字都按文档处理，不访问磁盘。

use std::io::Read;
use std::path::{Path, PathBuf};

use ropey::Rope;
use winc_editor::{Document, Untitled, untitled_id};

use super::*;

impl App {
    /// 是否只在打开的文件中搜索：打开了「包含」右端的开关，或者没有打开目录。
    pub(crate) fn searches_open_only(&self) -> bool {
        self.panels.global.open_only || self.editor.workspace.is_none()
    }

    /// 返回只在打开的文件中搜索时（[`App::searches_open_only`]）的范围：有路径的文档（有未保存
    /// 修改时附带当前内容）和未命名的文档。终端、差异、日志、输出等不是文件内容的标签不在其中。
    ///
    /// 内容共享持有，不复制；耗时与打开的标签数有关。
    pub(super) fn open_search_documents(&self) -> (Vec<(PathBuf, Option<Rope>)>, Vec<Untitled>) {
        let mut files = Vec::new();
        let mut untitled = Vec::new();
        let docs = self.editor.documents.iter();
        for doc in docs.filter(|d| !d.terminal && d.title.is_none() && d.edits_text()) {
            match &doc.path {
                Some(path) => {
                    let rope = doc.is_dirty().then(|| doc.text().rope().cloned());
                    files.push((path.clone(), rope.flatten()));
                }
                None => {
                    if let Some(text) = doc.text().rope() {
                        let name = doc.name().into_owned();
                        let text = text.clone();
                        untitled.push(Untitled {
                            id: doc.id,
                            name,
                            text,
                        });
                    }
                }
            }
        }
        (files, untitled)
    }

    /// 返回结果的键 `path` 对应的已打开文档：未命名的文档按键换回的标识找，其余按路径找；尚未
    /// 读取的不算，它的内容以磁盘为准。
    pub(super) fn document_at(&mut self, path: &Path) -> Option<&mut Document> {
        let id = untitled_id(path);
        (self.editor.documents.iter_mut()).find(|d| is_result_of(d, path, id))
    }

    /// 同 [`App::document_at`]，只读。
    pub(super) fn result_document(&self, path: &Path) -> Option<&Document> {
        let id = untitled_id(path);
        (self.editor.documents.iter()).find(|d| is_result_of(d, path, id))
    }

    /// 返回重新搜索结果中的 `path` 时按哪份内容搜索：未命名的文档总是内存中的内容，其余只在有
    /// 未保存的修改时用内存中的内容（[`App::dirty_rope`]），否则为 `None`，读磁盘。
    pub(super) fn result_rope(&self, path: &Path) -> Option<Rope> {
        match untitled_id(path) {
            Some(_) => self.result_document(path)?.text().rope().cloned(),
            None => self.dirty_rope(path),
        }
    }

    /// 切换到结果中未命名文档（键为 `path`）的标签，再执行 `then`；文档已经关闭时把它移出结果。
    pub(super) fn open_untitled_result(&mut self, path: &Path, then: impl FnOnce(&mut App)) {
        let index = untitled_id(path).and_then(|id| self.editor.index_of(id));
        let Some(index) = index else {
            self.panels.global.engine.remove_file(path);
            self.panels.global.rebuild_rows();
            return;
        };
        self.activate_tab(index);
        then(self);
    }

    /// 返回有未保存修改的文档的路径和当前内容（rope 共享持有，不复制），项目搜索据此按内存中的
    /// 内容搜索这些文件。
    ///
    /// 未命名的文档不在其中。
    pub(in crate::app) fn dirty_ropes(&self) -> Vec<(PathBuf, Rope)> {
        self.editor
            .documents
            .iter()
            .filter(|d| d.is_dirty())
            .filter_map(|d| Some((d.path.clone()?, d.text().rope()?.clone())))
            .collect()
    }

    /// 返回路径为 `path`、有未保存修改的文档的当前内容；没有这样的文档时返回 `None`。
    pub(in crate::app) fn dirty_rope(&self, path: &Path) -> Option<Rope> {
        self.editor
            .documents
            .iter()
            .find(|d| d.path.as_deref() == Some(path))
            .filter(|d| d.is_dirty())
            .and_then(|d| d.text().rope().cloned())
    }
}

/// 文档 `doc` 是否是结果的键 `path` 对应的文档；`id` 是键换回的未命名文档的标识。尚未读取的
/// 文档不算。
fn is_result_of(doc: &Document, path: &Path, id: Option<winc_editor::DocumentId>) -> bool {
    let same = match id {
        Some(id) => doc.id == id,
        None => doc.path.as_deref() == Some(path),
    };
    same && !doc.is_pending()
}

/// 较小的本地文件一次读入的上限（字节）。
const MAX_SMALL_FILE: u64 = 8 << 20;
/// 顺序读取大文件时每次读取的字节数（字节）。
const READ_CHUNK: usize = 64 << 10;
/// 打开文件时用于识别编码的开头字节数（字节）。
const SNIFF: usize = 4096;

/// 从本地文件 `path` 读取 `wanted` 中行号（从 0 起，升序、不重复）的原行文字。
///
/// 较小的文件按整份文件解码，超出上限或预算的文件按块顺序读取，只保留所需行，不把整个文件
/// 读入内存。找不到的行返回 `None`；读取失败时整体返回 `None`。
pub(super) fn read_lines(
    path: &Path,
    wanted: &[usize],
    budget: &mut u64,
) -> Option<Vec<Option<String>>> {
    if wanted.is_empty() {
        return Some(Vec::new());
    }
    if let Ok(meta) = winc_backend::fs::metadata(path)
        && meta.len <= MAX_SMALL_FILE
        && meta.len <= *budget
    {
        let bytes = winc_backend::fs::read(path).ok()?;
        *budget = budget.saturating_sub(meta.len);
        let (text, _) = winc_editor::encoding::decode_unknown(&bytes);
        let rope = Rope::from_str(&text);
        let mut out = vec![None; wanted.len()];
        for (at, &line) in wanted.iter().enumerate() {
            if line < rope.len_lines() {
                out[at] = Some(line_slice(&rope, line).to_string());
            }
        }
        return Some(out);
    }
    let mut opened = winc_backend::fs::open(path, SNIFF).ok()?;
    let len = opened.metadata.len;
    let head = opened.head.clone();
    let marked = winc_editor::encoding::unicode_encoding(&head);
    if matches!(
        marked,
        Some(winc_editor::encoding::Encoding::Utf16Le | winc_editor::encoding::Encoding::Utf16Be)
    ) {
        let handle = opened.into_handle();
        let check = || Ok(());
        let found = winc_editor::encoding::file_encoding(&handle, len, None, &check).ok()?;
        let mut decoder = found.reader(&handle, len, &check)?;
        return collect_lines(&mut decoder, 0, wanted);
    }
    let skip = if marked == Some(winc_editor::encoding::Encoding::Utf8Bom) {
        winc_editor::encoding::UTF8_BOM.len() as u64
    } else {
        0
    };
    let mut reader = opened.reader().ok()?;
    collect_lines(&mut reader, skip, wanted)
}

/// 从头读取 `read`（先跳过 `skip` 字节），按 `\n`、`\r\n` 和单独的 `\r` 分行，取出 `wanted` 中
/// 的行；找到最后一个所需行后立即停止读取。
fn collect_lines(read: &mut impl Read, skip: u64, wanted: &[usize]) -> Option<Vec<Option<String>>> {
    let mut out = vec![None; wanted.len()];
    let mut buf = vec![0u8; READ_CHUNK];
    let mut skip_left = skip;
    while skip_left > 0 {
        let want = skip_left.min(buf.len() as u64) as usize;
        let n = read_chunk(read, &mut buf[..want])?;
        if n == 0 {
            return Some(out);
        }
        skip_left -= n as u64;
    }
    let (mut next, mut line, mut skip_lf) = (0usize, 0usize, false);
    let mut current = Vec::new();
    loop {
        let n = read_chunk(read, &mut buf)?;
        if n == 0 {
            break;
        }
        let mut at = 0;
        while at < n {
            if skip_lf {
                skip_lf = false;
                if buf[at] == b'\n' {
                    at += 1;
                    continue;
                }
            }
            let wanted_now = next < wanted.len() && wanted[next] == line;
            match buf[at..n].iter().position(|&b| b == b'\n' || b == b'\r') {
                Some(offset) => {
                    let end = at + offset;
                    if wanted_now {
                        current.extend_from_slice(&buf[at..end]);
                        out[next] = Some(decode_line(&current));
                        current.clear();
                        next += 1;
                        if next == wanted.len() {
                            return Some(out);
                        }
                    }
                    let byte = buf[end];
                    line += 1;
                    skip_lf = byte == b'\r';
                    at = end + 1;
                }
                None => {
                    if wanted_now {
                        current.extend_from_slice(&buf[at..n]);
                    }
                    at = n;
                }
            }
        }
    }
    if next < wanted.len() && wanted[next] == line {
        out[next] = Some(decode_line(&current));
    }
    Some(out)
}

/// 读满 `buf` 或到达末尾；被信号中断时重试。
fn read_chunk(read: &mut impl Read, buf: &mut [u8]) -> Option<usize> {
    loop {
        match read.read(buf) {
            Ok(n) => return Some(n),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}

/// 解码一行原始字节：合法的 UTF-8 直接使用，其余按打开文件的规则识别编码。
fn decode_line(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => winc_editor::encoding::decode_unknown(bytes).0,
    }
}
