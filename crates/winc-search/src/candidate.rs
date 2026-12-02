//! 在同一次逐块读取中标记可能需要查看上下文的文件。标记不占用普通匹配的配额。

use std::path::Path;

use regex::bytes::Regex;

/// 跨块的上下文覆盖最多 4 KiB 的声明窗口，包括 CRLF 额外占用的字节。
const OVERLAP: usize = 8192;

/// 额外标记哪些文件供调用方复核。表达式中每处匹配都包含查询的必含文字。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CandidatePattern {
    /// 在原文上运行的正则。
    pub pattern: String,
    /// 适用的扩展名（不区分大小写）。
    pub extensions: Vec<String>,
}

pub(crate) struct FileProbe<'a> {
    pattern: &'a Regex,
    required: &'a [u8],
    tail: Vec<u8>,
    pub found: bool,
}

impl<'a> FileProbe<'a> {
    pub fn new(pattern: &'a Regex, required: &'a [u8]) -> Self {
        Self {
            pattern,
            required,
            tail: Vec::new(),
            found: false,
        }
    }

    pub fn restart(&mut self, decoded: &str) {
        self.tail.clear();
        self.found = false;
        self.observe(decoded.as_bytes());
    }

    pub fn observe(&mut self, block: &[u8]) {
        if self.found || block.is_empty() {
            return;
        }
        let matches = |bytes: &[u8]| {
            memchr::memmem::find(bytes, self.required).is_some() && self.pattern.is_match(bytes)
        };
        if block.len() >= OVERLAP {
            self.found = matches(block);
            if !self.found && !self.tail.is_empty() {
                self.tail.extend_from_slice(&block[..OVERLAP]);
                self.found = matches(&self.tail);
            }
            self.tail.clear();
            self.tail.extend_from_slice(&block[block.len() - OVERLAP..]);
        } else {
            self.tail.extend_from_slice(block);
            self.found = matches(&self.tail);
            self.tail.drain(..self.tail.len().saturating_sub(OVERLAP));
        }
    }
}

#[derive(Clone)]
pub(crate) struct CandidateFiles {
    pattern: Regex,
    extensions: Vec<String>,
    required: String,
}

impl CandidateFiles {
    pub fn new(rule: &CandidatePattern, required: &str) -> Result<Self, String> {
        Ok(Self {
            pattern: Regex::new(&rule.pattern).map_err(|e| e.to_string())?,
            extensions: rule.extensions.clone(),
            required: required.to_owned(),
        })
    }

    pub fn probe(&self, path: &Path) -> Option<FileProbe<'_>> {
        let extension = path.extension()?.to_str()?;
        self.extensions
            .iter()
            .any(|s| s.eq_ignore_ascii_case(extension))
            .then(|| FileProbe::new(&self.pattern, self.required.as_bytes()))
    }
}
