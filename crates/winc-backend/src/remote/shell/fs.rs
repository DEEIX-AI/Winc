//! SSH 命令模式下的远端文件系统操作实现（参考 Mayoi `internal/remote/fs.go` / `windows.go`）。
//!
//! 对外实现与 [`super::super::Connection`] 相同的 18 个文件系统操作，不依赖远端安装 `winc-server`。

use std::collections::HashMap;
use std::io::{self, Write};

use super::{ShellTransport, windows};
use crate::fs::{Kind, Metadata, SaveError, Stamp, Unix};
use crate::remote::{Chunk, Output};

/// 单次批量 `stat` 最多附带的路径数，避免命令行超过系统 `ARG_MAX`。
const STAT_BATCH: usize = 512;

/// 读取文件时的 UTF-8 BOM。
const UTF8_BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];

impl ShellTransport {
    fn stat_cmd(&self, follow: bool) -> &'static str {
        let (gnu, nanos) = self.stat_flags();
        let l = if follow { "-L " } else { "" };
        match (gnu, nanos) {
            (true, true) => {
                if follow {
                    "stat -L -c '%s %.9Y %f %u %h %d %i|%n'"
                } else {
                    "stat -c '%s %.9Y %f %u %h %d %i|%n'"
                }
            }
            (true, false) => {
                if follow {
                    "stat -L -c '%s %Y %f %u %h %d %i|%n'"
                } else {
                    "stat -c '%s %Y %f %u %h %d %i|%n'"
                }
            }
            (false, _) => {
                let _ = l;
                if follow {
                    "stat -L -f '%z %Fm %Xp %u %l %d %i|%N'"
                } else {
                    "stat -f '%z %Fm %Xp %u %l %d %i|%N'"
                }
            }
        }
    }

    fn is_windows(&self) -> bool {
        self.host().is_windows()
    }

    pub(crate) fn metadata(&self, path: &[u8], follow: bool) -> io::Result<Metadata> {
        let st = self.stat_cmd(follow);
        let posix = format!(
            "{st} -- \"$1\" 2>/dev/null && exit 0\nif [ -e \"$1\" ] || [ -L \"$1\" ]; then exit 4; fi\nexit 3\n"
        );
        let follow_arg: &[u8] = if follow { b"1" } else { b"0" };
        let args_win = [follow_arg, path];
        let args_posix = [path];
        let out = self.run_script(
            posix.as_bytes(),
            windows::PS_STAT,
            if self.is_windows() {
                &args_win
            } else {
                &args_posix
            },
            &[],
            &|| false,
        )?;
        if out.code != Some(0) {
            return Err(map_exit_error(&out, "stat"));
        }
        let mut parsed = parse_stat_map(&out.stdout, !self.is_windows());
        parsed
            .remove(path)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "not found"))
    }

    pub(crate) fn metadata_many(&self, paths: &[&[u8]]) -> io::Result<Vec<io::Result<Metadata>>> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let st = self.stat_cmd(true);
        let posix = format!("{st} -- \"$@\" 2>/dev/null; exit 0\n");
        let is_win = self.is_windows();
        let mut out_results = Vec::with_capacity(paths.len());
        for chunk in paths.chunks(STAT_BATCH) {
            let mut args: Vec<&[u8]> = Vec::with_capacity(chunk.len() + 1);
            if is_win {
                args.push(b"1");
            }
            args.extend_from_slice(chunk);
            let out = self.run_script(posix.as_bytes(), windows::PS_STAT, &args, &[], &|| false)?;
            if out.code != Some(0) {
                return Err(map_exit_error(&out, "stat"));
            }
            let map = parse_stat_map(&out.stdout, !is_win);
            for path in chunk {
                out_results.push(
                    map.get(*path)
                        .copied()
                        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "not found")),
                );
            }
        }
        Ok(out_results)
    }

    pub(crate) fn open(&self, path: &[u8], len: u32) -> io::Result<(Metadata, io::Result<Chunk>)> {
        let st = self.stat_cmd(true);
        let posix = format!(
            "if [ -d \"$1\" ]; then\n  {st} -- \"$1\" 2>/dev/null || exit 3\n  printf '\\001winc-dir\\001\\n'\n  exit 0\nfi\nline=$({st} -- \"$1\" 2>/dev/null) || exit 3\nif [ ! -f \"$1\" ]; then\n  printf '%s\\n\\001winc-other\\001\\n' \"$line\"\n  exit 0\nfi\nprintf '%s\\n\\001winc-data\\001\\n' \"$line\"\nexec head -c \"$2\" -- \"$1\"\n"
        );
        let limit_str = if self.is_windows() {
            len.to_string()
        } else {
            u64::from(len).saturating_add(1).to_string()
        };
        let out = self.run_script(
            posix.as_bytes(),
            windows::PS_OPEN,
            &[path, limit_str.as_bytes()],
            &[],
            &|| false,
        )?;
        if out.code != Some(0) {
            return Err(map_exit_error(&out, "open"));
        }
        let is_unix = !self.is_windows();
        if let Some(pos) = find_bytes(&out.stdout, b"\x01winc-dir\x01\n") {
            let meta = parse_stat_single(&out.stdout[..pos], path, is_unix)?;
            return Ok((meta, Err(io::ErrorKind::IsADirectory.into())));
        }
        if let Some(pos) = find_bytes(&out.stdout, b"\x01winc-other\x01\n") {
            let meta = parse_stat_single(&out.stdout[..pos], path, is_unix)?;
            return Ok((
                meta,
                Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "not a regular file",
                )),
            ));
        }
        if let Some(pos) = find_bytes(&out.stdout, b"\x01winc-data\x01\n") {
            let meta = parse_stat_single(&out.stdout[..pos], path, is_unix)?;
            let mut data = out.stdout[pos + b"\x01winc-data\x01\n".len()..].to_vec();
            let end = if data.len() > len as usize {
                data.truncate(len as usize);
                false
            } else {
                true
            };
            return Ok((meta, Ok((data, end))));
        }
        // Windows `PS_OPEN` 使用 `!DIR` / `!DATA` 标记。
        if let Some(pos) = find_bytes(&out.stdout, b"!DIR\n") {
            let meta = parse_stat_single(&out.stdout[..pos], path, is_unix)?;
            return Ok((meta, Err(io::ErrorKind::IsADirectory.into())));
        }
        if let Some(pos) = find_bytes(&out.stdout, b"!DATA\n") {
            let meta = parse_stat_single(&out.stdout[..pos], path, is_unix)?;
            let mut data = out.stdout[pos + b"!DATA\n".len()..].to_vec();
            let end = if data.len() > len as usize {
                data.truncate(len as usize);
                false
            } else {
                true
            };
            return Ok((meta, Ok((data, end))));
        }
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unexpected open response",
        ))
    }

    pub(crate) fn read_dir(&self, path: &[u8]) -> io::Result<Vec<(Vec<u8>, Kind)>> {
        const POSIX: &str = concat!(
            "if [ ! -e \"$1\" ] && [ ! -L \"$1\" ]; then exit 3; fi\n",
            "if [ ! -d \"$1\" ]; then exit 2; fi\n",
            "cd -- \"$1\" 2>/dev/null || exit 4\n",
            "for f in * .*; do\n",
            "  case $f in .|..) continue;; esac\n",
            "  if [ -L \"$f\" ]; then printf 'l %s\\0' \"$f\"\n",
            "  elif [ -d \"$f\" ]; then printf 'd %s\\0' \"$f\"\n",
            "  elif [ -f \"$f\" ]; then printf 'f %s\\0' \"$f\"\n",
            "  elif [ -e \"$f\" ]; then printf 'o %s\\0' \"$f\"\n",
            "  fi\n",
            "done\n",
        );
        let out = self.run_script(
            POSIX.as_bytes(),
            windows::PS_READ_DIR,
            &[path],
            &[],
            &|| false,
        )?;
        if out.code != Some(0) {
            return Err(map_exit_error(&out, "read_dir"));
        }
        let mut entries = Vec::new();
        for item in out.stdout.split(|&b| b == 0) {
            if item.len() < 3 || item[1] != b' ' {
                continue;
            }
            let kind = match item[0] {
                b'd' => Kind::Dir,
                b'f' => Kind::File,
                b'l' => Kind::Symlink,
                _ => Kind::Other,
            };
            let name = &item[2..];
            if name.is_empty() || name.contains(&b'/') || name == b"." || name == b".." {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid entry name",
                ));
            }
            entries.push((name.to_vec(), kind));
        }
        Ok(entries)
    }

    pub(crate) fn read_range(
        &self,
        path: &[u8],
        offset: u64,
        len: u32,
    ) -> io::Result<(Vec<u8>, bool)> {
        let len = len.min(super::super::MAX_READ);
        let posix = concat!(
            "if [ -d \"$1\" ]; then exit 5; fi\n",
            "if [ ! -e \"$1\" ]; then exit 3; fi\n",
            "if [ ! -f \"$1\" ]; then exit 6; fi\n",
            "if [ \"$2\" -eq 1 ]; then\n",
            "  exec head -c \"$3\" -- \"$1\"\n",
            "else\n",
            "  tail -c +\"$2\" -- \"$1\" | head -c \"$3\"\n",
            "fi\n",
        );
        let off_str = if self.is_windows() {
            offset.to_string()
        } else {
            offset.saturating_add(1).to_string()
        };
        let want_str = if self.is_windows() {
            len.to_string()
        } else {
            u64::from(len).saturating_add(1).to_string()
        };
        let out = self.run_script(
            posix.as_bytes(),
            windows::PS_READ_RANGE,
            &[path, off_str.as_bytes(), want_str.as_bytes()],
            &[],
            &|| false,
        )?;
        if out.code != Some(0) {
            return Err(map_exit_error(&out, "read"));
        }
        let mut data = out.stdout;
        let end = if data.len() > len as usize {
            data.truncate(len as usize);
            false
        } else {
            true
        };
        Ok((data, end))
    }

    pub(crate) fn read(&self, path: &[u8]) -> io::Result<Vec<u8>> {
        if self.is_windows() {
            let mut all = Vec::new();
            loop {
                let (chunk, end) =
                    self.read_range(path, all.len() as u64, super::super::MAX_READ)?;
                all.extend_from_slice(&chunk);
                if end {
                    return Ok(all);
                }
            }
        }
        const POSIX: &str = concat!(
            "if [ -d \"$1\" ]; then exit 5; fi\n",
            "if [ ! -e \"$1\" ]; then exit 3; fi\n",
            "if [ ! -f \"$1\" ]; then exit 6; fi\n",
            "exec cat -- \"$1\"\n",
        );
        let out = self.run_script(
            POSIX.as_bytes(),
            windows::PS_READ_RANGE,
            &[path],
            &[],
            &|| false,
        )?;
        if out.code != Some(0) {
            return Err(map_exit_error(&out, "read"));
        }
        Ok(out.stdout)
    }

    pub(crate) fn read_link(&self, path: &[u8]) -> io::Result<Vec<u8>> {
        const POSIX: &str = concat!(
            "if [ ! -L \"$1\" ]; then\n",
            "  if [ -e \"$1\" ]; then exit 6; else exit 3; fi\n",
            "fi\n",
            "t=$(readlink -- \"$1\") || exit 1\n",
            "printf '%s' \"$t\"\n",
        );
        let out = self.run_script(
            POSIX.as_bytes(),
            windows::PS_READ_LINK,
            &[path],
            &[],
            &|| false,
        )?;
        if out.code != Some(0) {
            return Err(map_exit_error(&out, "read_link"));
        }
        Ok(out.stdout)
    }

    pub(crate) fn create_dir(&self, path: &[u8], all: bool) -> io::Result<()> {
        let posix = if all {
            "exec mkdir -p -- \"$1\"\n"
        } else {
            "exec mkdir -- \"$1\"\n"
        };
        let all_arg: &[u8] = if all { b"1" } else { b"0" };
        let args_win = [path, all_arg];
        let args_posix = [path];
        let out = self.run_script(
            posix.as_bytes(),
            windows::PS_MKDIR,
            if self.is_windows() {
                &args_win
            } else {
                &args_posix
            },
            &[],
            &|| false,
        )?;
        if out.code != Some(0) {
            return Err(map_exit_error(&out, "create_dir"));
        }
        Ok(())
    }

    pub(crate) fn create_new(&self, path: &[u8], contents: &[u8]) -> io::Result<()> {
        const POSIX: &str = concat!(
            "if [ -e \"$1\" ] || [ -L \"$1\" ]; then exit 7; fi\n",
            "if ( set -C; : > \"$1\" ) 2>/dev/null; then\n",
            "  cat > \"$1\" || { rm -f -- \"$1\"; exit 1; }\n",
            "else\n",
            "  if [ -e \"$1\" ] || [ -L \"$1\" ]; then exit 7; fi\n",
            "  exit 1\n",
            "fi\n",
        );
        let out = self.run_script(
            POSIX.as_bytes(),
            windows::PS_CREATE_NEW,
            &[path],
            contents,
            &|| false,
        )?;
        if out.code != Some(0) {
            return Err(map_exit_error(&out, "create_new"));
        }
        Ok(())
    }

    pub(crate) fn write(&self, path: &[u8], contents: &[u8]) -> io::Result<()> {
        const POSIX: &str = "exec cat > \"$1\"\n";
        let out = self.run_script(
            POSIX.as_bytes(),
            windows::PS_WRITE,
            &[path],
            contents,
            &|| false,
        )?;
        if out.code != Some(0) {
            return Err(map_exit_error(&out, "write"));
        }
        Ok(())
    }

    pub(crate) fn rename(&self, from: &[u8], to: &[u8]) -> io::Result<()> {
        const POSIX: &str = "exec mv -- \"$1\" \"$2\"\n";
        let out = self.run_script(
            POSIX.as_bytes(),
            windows::PS_RENAME,
            &[from, to],
            &[],
            &|| false,
        )?;
        if out.code != Some(0) {
            return Err(map_exit_error(&out, "rename"));
        }
        Ok(())
    }

    pub(crate) fn copy(&self, from: &[u8], to: &[u8]) -> io::Result<u64> {
        const POSIX: &str = concat!(
            "if [ ! -e \"$1\" ]; then exit 3; fi\n",
            "if [ -d \"$1\" ]; then exit 5; fi\n",
            "cp -p -- \"$1\" \"$2\" || exit 1\n",
            "wc -c < \"$2\" | tr -dc '0-9'\n",
        );
        let out = self.run_script(
            POSIX.as_bytes(),
            windows::PS_COPY,
            &[from, to],
            &[],
            &|| false,
        )?;
        if out.code != Some(0) {
            return Err(map_exit_error(&out, "copy"));
        }
        String::from_utf8_lossy(&out.stdout)
            .trim()
            .parse::<u64>()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid copy size"))
    }

    pub(crate) fn copy_symlink(&self, from: &[u8], to: &[u8]) -> io::Result<()> {
        const POSIX: &str = concat!(
            "if [ ! -L \"$1\" ]; then\n",
            "  if [ -e \"$1\" ]; then exit 6; else exit 3; fi\n",
            "fi\n",
            "t=$(readlink -- \"$1\") || exit 1\n",
            "exec ln -s -- \"$t\" \"$2\"\n",
        );
        let out = self.run_script(
            POSIX.as_bytes(),
            windows::PS_COPY_SYMLINK,
            &[from, to],
            &[],
            &|| false,
        )?;
        if out.code != Some(0) {
            return Err(map_exit_error(&out, "copy_symlink"));
        }
        Ok(())
    }

    pub(crate) fn set_mode(&self, path: &[u8], mode: u32) -> io::Result<()> {
        if self.is_windows() {
            return Ok(());
        }
        let octal = format!("{:o}", mode & 0o7777);
        const POSIX: &str = "exec chmod -- \"$1\" \"$2\"\n";
        let out = self.run_script(
            POSIX.as_bytes(),
            "",
            &[octal.as_bytes(), path],
            &[],
            &|| false,
        )?;
        if out.code != Some(0) {
            return Err(map_exit_error(&out, "set_mode"));
        }
        Ok(())
    }

    pub(crate) fn symlink(&self, target: &[u8], link: &[u8]) -> io::Result<()> {
        const POSIX: &str = "exec ln -s -- \"$1\" \"$2\"\n";
        let out = self.run_script(
            POSIX.as_bytes(),
            windows::PS_SYMLINK,
            &[target, link],
            &[],
            &|| false,
        )?;
        if out.code != Some(0) {
            return Err(map_exit_error(&out, "symlink"));
        }
        Ok(())
    }

    pub(crate) fn remove_file(&self, path: &[u8]) -> io::Result<()> {
        const POSIX: &str = concat!(
            "if [ ! -e \"$1\" ] && [ ! -L \"$1\" ]; then exit 3; fi\n",
            "if [ -d \"$1\" ] && [ ! -L \"$1\" ]; then exit 5; fi\n",
            "exec rm -- \"$1\"\n",
        );
        let out = self.run_script(
            POSIX.as_bytes(),
            windows::PS_REMOVE_FILE,
            &[path],
            &[],
            &|| false,
        )?;
        if out.code != Some(0) {
            return Err(map_exit_error(&out, "remove_file"));
        }
        Ok(())
    }

    pub(crate) fn remove_all(&self, path: &[u8]) -> io::Result<()> {
        const POSIX: &str = concat!(
            "if [ ! -e \"$1\" ] && [ ! -L \"$1\" ]; then exit 3; fi\n",
            "exec rm -rf -- \"$1\"\n",
        );
        let out = self.run_script(
            POSIX.as_bytes(),
            windows::PS_REMOVE_ALL,
            &[path],
            &[],
            &|| false,
        )?;
        if out.code != Some(0) {
            return Err(map_exit_error(&out, "remove_all"));
        }
        Ok(())
    }

    pub(crate) fn save(
        &self,
        path: &[u8],
        bom: bool,
        in_memory: bool,
        write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
    ) -> Result<Metadata, SaveError> {
        let mut buffer = Vec::new();
        if bom {
            buffer.extend_from_slice(&UTF8_BOM);
        }
        write(&mut buffer)?;

        let (gnu, _) = self.stat_flags();
        let meta_fmt = if gnu {
            "stat -c '%a %h %u' -- \"$p\""
        } else {
            "stat -f '%OLp %l %u' -- \"$p\""
        };
        let st = self.stat_cmd(true);
        let posix = format!(
            concat!(
                "p=$1; expected=$2; in_mem=$3\n",
                "n=0\n",
                "while [ -L \"$p\" ] && [ $n -lt 40 ]; do\n",
                "  t=$(readlink -- \"$p\") || break\n",
                "  case $t in /*) p=$t ;; *) p=$(dirname -- \"$p\")/$t ;; esac\n",
                "  n=$((n+1))\n",
                "done\n",
                "dir=$(dirname -- \"$p\")\n",
                "mkdir -p -- \"$dir\" || {{ cat >/dev/null; exit 1; }}\n",
                "perm=''; inplace=0\n",
                "if [ -e \"$p\" ]; then\n",
                "  info=$({meta_fmt} 2>/dev/null) || {{ cat >/dev/null; exit 1; }}\n",
                "  set -- $info; perm=$1; nlink=$2; uid=$3\n",
                "  case $perm in *[2367]*) ;; *) cat >/dev/null; exit 10 ;; esac\n",
                "  me=$(id -u)\n",
                "  if [ \"$nlink\" -gt 1 ] || [ \"$uid\" -ne \"$me\" ]; then\n",
                "    if [ \"$in_mem\" = \"1\" ]; then inplace=1; else cat >/dev/null; exit 11; fi\n",
                "  fi\n",
                "fi\n",
                "tmp=$(mktemp \"$dir/.winc-save.XXXXXX\" 2>/dev/null)\n",
                "if [ -z \"$tmp\" ]; then\n",
                "  if [ \"$in_mem\" = \"1\" ] && [ -e \"$p\" ]; then\n",
                "    inplace=1\n",
                "    tmp=$(mktemp \"${{TMPDIR:-/tmp}}/.winc-save.XXXXXX\" 2>/dev/null) || {{ cat >/dev/null; exit 12; }}\n",
                "  else\n",
                "    cat >/dev/null; exit 12\n",
                "  fi\n",
                "fi\n",
                "trap 'rm -f \"$tmp\"' EXIT\n",
                "umask 077\n",
                "cat > \"$tmp\" || exit 1\n",
                "actual=$(wc -c < \"$tmp\" | tr -dc '0-9')\n",
                "if [ \"$actual\" -ne \"$expected\" ]; then echo 'short write' >&2; exit 1; fi\n",
                "if [ -n \"$perm\" ]; then chmod \"$perm\" \"$tmp\" || exit 1; fi\n",
                "if [ \"$inplace\" -eq 1 ]; then\n",
                "  cat \"$tmp\" > \"$p\" || exit 1\n",
                "else\n",
                "  mv -f -- \"$tmp\" \"$p\" || exit 1\n",
                "fi\n",
                "{st} -- \"$p\"\n"
            ),
            meta_fmt = meta_fmt,
            st = st,
        );

        let expected_str = buffer.len().to_string();
        let in_mem_arg: &[u8] = if in_memory { b"1" } else { b"0" };
        let args: Vec<&[u8]> = if self.is_windows() {
            vec![path, expected_str.as_bytes()]
        } else {
            vec![path, expected_str.as_bytes(), in_mem_arg]
        };
        let out = self.run_script(posix.as_bytes(), windows::PS_SAVE, &args, &buffer, &|| {
            false
        })?;
        match out.code {
            Some(0) => Ok(parse_stat_single(&out.stdout, path, !self.is_windows())?),
            Some(10) => Err(SaveError::ReadOnly),
            Some(11) => Err(SaveError::IdentityWouldChange),
            Some(12) => Err(SaveError::TemporaryFile),
            _ => Err(SaveError::Io(map_exit_error(&out, "save"))),
        }
    }
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn parse_stat_single(out: &[u8], path: &[u8], is_unix: bool) -> io::Result<Metadata> {
    let mut map = parse_stat_map(out, is_unix);
    map.remove(path)
        .or_else(|| map.into_values().next())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "could not parse stat output"))
}

fn parse_stat_map(out: &[u8], is_unix: bool) -> HashMap<Vec<u8>, Metadata> {
    let mut map = HashMap::new();
    for line in out.split(|&b| b == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let Some(bar) = line.iter().position(|&b| b == b'|') else {
            continue;
        };
        let head = String::from_utf8_lossy(&line[..bar]);
        let name = &line[bar + 1..];
        let fields: Vec<&str> = head.split_whitespace().collect();
        if fields.len() != 7 {
            continue;
        }
        let Ok(len) = fields[0].parse::<u64>() else {
            continue;
        };
        let modified = parse_time(fields[1]);
        let Ok(mode) = u32::from_str_radix(fields[2].trim_start_matches("0x"), 16) else {
            continue;
        };
        let uid = fields[3].parse::<u32>().unwrap_or(0);
        let nlink = fields[4].parse::<u64>().unwrap_or(1);
        let dev = fields[5].parse::<u64>().unwrap_or(0);
        let ino = fields[6].parse::<u64>().unwrap_or(0);

        let kind = match mode & 0o170000 {
            0o100000 => Kind::File,
            0o040000 => Kind::Dir,
            0o120000 => Kind::Symlink,
            _ => Kind::Other,
        };
        let readonly = (mode & 0o222) == 0;
        let unix = is_unix.then_some(Unix {
            mode,
            uid,
            nlink,
            dev,
            ino,
        });
        map.insert(
            name.to_vec(),
            Metadata {
                kind,
                len,
                modified,
                readonly,
                unix,
            },
        );
    }
    map
}

fn parse_time(text: &str) -> Option<Stamp> {
    let (secs_str, frac_str) = match text.split_once('.') {
        Some((s, f)) => (s, f),
        None => (text, ""),
    };
    let secs = secs_str.parse::<i64>().ok()?;
    let nanos = if frac_str.is_empty() {
        0
    } else {
        let mut digits = [b'0'; 9];
        for (i, b) in frac_str.bytes().take(9).enumerate() {
            if !b.is_ascii_digit() {
                return None;
            }
            digits[i] = b;
        }
        std::str::from_utf8(&digits).ok()?.parse::<u32>().ok()?
    };
    Some(Stamp { secs, nanos })
}

fn map_exit_error(out: &Output, op: &str) -> io::Error {
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    let lower = stderr.to_ascii_lowercase();
    let kind = match out.code {
        Some(2) => io::ErrorKind::NotADirectory,
        Some(3) => io::ErrorKind::NotFound,
        Some(4) => io::ErrorKind::PermissionDenied,
        Some(5) => io::ErrorKind::IsADirectory,
        Some(6) => io::ErrorKind::InvalidInput,
        Some(7) => io::ErrorKind::AlreadyExists,
        Some(8) => io::ErrorKind::DirectoryNotEmpty,
        _ => {
            if lower.contains("no such file") || lower.contains("not found") {
                io::ErrorKind::NotFound
            } else if lower.contains("permission denied") || lower.contains("access is denied") {
                io::ErrorKind::PermissionDenied
            } else if lower.contains("file exists") || lower.contains("already exists") {
                io::ErrorKind::AlreadyExists
            } else if lower.contains("not a directory") {
                io::ErrorKind::NotADirectory
            } else if lower.contains("is a directory") {
                io::ErrorKind::IsADirectory
            } else if lower.contains("directory not empty") {
                io::ErrorKind::DirectoryNotEmpty
            } else if lower.contains("read-only file system") {
                io::ErrorKind::ReadOnlyFilesystem
            } else {
                io::ErrorKind::Other
            }
        }
    };
    let msg = if stderr.is_empty() {
        format!("{op} failed (exit {:?})", out.code)
    } else {
        stderr
    };
    io::Error::new(kind, msg)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("winc-shell-fs-{}", std::process::id()))
            .join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn wire(p: &std::path::Path) -> Vec<u8> {
        p.as_os_str().as_bytes().to_vec()
    }

    #[test]
    fn shell_fs_covers_metadata_open_read_write_dir_links_and_save() {
        let dir = scratch("all");
        let tr = ShellTransport::local_sh();

        // create_dir + create_dir_all + create_new
        let sub = dir.join("a/b");
        assert_eq!(
            tr.create_dir(&wire(&sub), false).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        tr.create_dir(&wire(&sub), true).unwrap();
        let file = sub.join("it's a file.txt");
        tr.create_new(&wire(&file), b"hello world\nsecond line")
            .unwrap();
        assert_eq!(
            tr.create_new(&wire(&file), b"dup").unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );

        // open + metadata + metadata_many
        let (meta, chunk) = tr.open(&wire(&file), 5).unwrap();
        assert!(meta.is_file());
        assert_eq!(meta.len, 23);
        let (head, end) = chunk.unwrap();
        assert_eq!(head, b"hello");
        assert!(!end);

        let (_, full_chunk) = tr.open(&wire(&file), 100).unwrap();
        assert_eq!(
            full_chunk.unwrap(),
            (b"hello world\nsecond line".to_vec(), true)
        );

        let (dir_meta, dir_err) = tr.open(&wire(&sub), 10).unwrap();
        assert!(dir_meta.is_dir());
        assert_eq!(dir_err.unwrap_err().kind(), io::ErrorKind::IsADirectory);

        let missing = dir.join("missing");
        let many = tr
            .metadata_many(&[&wire(&file), &wire(&missing), &wire(&sub)])
            .unwrap();
        assert!(many[0].as_ref().unwrap().is_file());
        assert_eq!(
            many[1].as_ref().unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        assert!(many[2].as_ref().unwrap().is_dir());

        // read_range + read
        assert_eq!(
            tr.read_range(&wire(&file), 6, 5).unwrap(),
            (b"world".to_vec(), false)
        );
        assert_eq!(
            tr.read_range(&wire(&file), 12, 100).unwrap(),
            (b"second line".to_vec(), true)
        );
        assert_eq!(tr.read(&wire(&file)).unwrap(), b"hello world\nsecond line");

        // symlink + read_link + symlink_metadata + copy_symlink + read_dir
        let link = sub.join("sym");
        tr.symlink(b"it's a file.txt", &wire(&link)).unwrap();
        assert_eq!(tr.read_link(&wire(&link)).unwrap(), b"it's a file.txt");
        assert!(tr.metadata(&wire(&link), false).unwrap().is_symlink());
        assert!(tr.metadata(&wire(&link), true).unwrap().is_file());
        let link2 = sub.join("sym2");
        tr.copy_symlink(&wire(&link), &wire(&link2)).unwrap();
        assert_eq!(tr.read_link(&wire(&link2)).unwrap(), b"it's a file.txt");

        let mut entries = tr.read_dir(&wire(&sub)).unwrap();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            entries,
            vec![
                (b"it's a file.txt".to_vec(), Kind::File),
                (b"sym".to_vec(), Kind::Symlink),
                (b"sym2".to_vec(), Kind::Symlink),
            ]
        );

        // set_mode + copy + rename + write
        tr.set_mode(&wire(&file), 0o750).unwrap();
        assert_eq!(
            tr.metadata(&wire(&file), true).unwrap().unix.unwrap().mode & 0o777,
            0o750
        );
        let copied = sub.join("copied.txt");
        assert_eq!(tr.copy(&wire(&file), &wire(&copied)).unwrap(), 23);
        let renamed = sub.join("renamed.txt");
        tr.rename(&wire(&copied), &wire(&renamed)).unwrap();
        tr.write(&wire(&renamed), b"overwritten").unwrap();
        assert_eq!(tr.read(&wire(&renamed)).unwrap(), b"overwritten");

        // save: BOM, preserves mode, refuses readonly, hardlink in-place vs IdentityWouldChange
        let saved = tr
            .save(&wire(&file), true, true, |w| w.write_all(b"abc"))
            .unwrap();
        assert_eq!(saved.len, 6);
        assert_eq!(saved.unix.unwrap().mode & 0o777, 0o750);
        assert_eq!(std::fs::read(&file).unwrap(), b"\xEF\xBB\xBFabc");

        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444)).unwrap();
        assert!(matches!(
            tr.save(&wire(&file), false, true, |w| w.write_all(b"x")),
            Err(SaveError::ReadOnly)
        ));
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();

        let hard = sub.join("hard.txt");
        std::fs::hard_link(&file, &hard).unwrap();
        assert!(matches!(
            tr.save(&wire(&file), false, false, |w| w.write_all(b"x")),
            Err(SaveError::IdentityWouldChange)
        ));
        tr.save(&wire(&file), false, true, |w| w.write_all(b"in-place"))
            .unwrap();
        assert_eq!(std::fs::read(&hard).unwrap(), b"in-place");

        // remove_file + remove_all
        tr.remove_file(&wire(&renamed)).unwrap();
        assert_eq!(
            tr.remove_file(&wire(&sub)).unwrap_err().kind(),
            io::ErrorKind::IsADirectory
        );
        tr.remove_all(&wire(&dir)).unwrap();
        assert!(!dir.exists());
    }
}
