//! 任务的落盘：每个任务一个 JSON 文件，按项目分目录。
//!
//! 任务文件同时是它在编辑器里打开的标签，所以文件名短而固定（任务号），标题另存。

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use winc_config::Json;

use crate::task::Task;

/// 任务文件的扩展名；编辑器按它决定用任务的页面打开。
pub const EXTENSION: &str = "wincagent";
/// 进程内已发出的任务号的序号。
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// 一个项目的任务目录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    /// 打开项目 `project` 的任务目录：数据目录 `data` 下 `agents` 里以项目命名的一个子目录，
    /// 不存在时创建。数据目录为 `None` 时用系统临时目录下的 `winc-agents`。
    ///
    /// # Errors
    ///
    /// 无法确定项目目录的名称，或目录无法创建时返回错误。
    pub fn open(data: Option<PathBuf>, project: &Path) -> io::Result<Self> {
        let store = Self {
            dir: data
                .unwrap_or_else(|| std::env::temp_dir().join("winc-agents"))
                .join("agents")
                .join(project_key(project)),
        };
        fs::create_dir_all(&store.dir)?;
        Ok(store)
    }

    /// 任务 `id` 的文件。
    pub fn file(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.{EXTENSION}"))
    }

    /// 目录里的任务号，最近改动过的在前。读不到的条目略去。
    pub fn ids(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut ids: Vec<(u64, String)> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                (path.extension().is_some_and(|ext| ext == EXTENSION)).then_some(())?;
                let modified = entry
                    .metadata()
                    .ok()
                    .and_then(|meta| meta.modified().ok())
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |since| since.as_millis() as u64);
                Some((modified, path.file_stem()?.to_string_lossy().into_owned()))
            })
            .collect();
        ids.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        ids.into_iter().map(|(_, id)| id).collect()
    }

    /// 读回任务 `id`。
    ///
    /// # Errors
    ///
    /// 文件读不到或内容不对时返回错误。
    pub fn load(&self, id: &str) -> io::Result<Task> {
        let text = fs::read_to_string(self.file(id))?;
        let value = Json::parse(&text)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "会话文件不是 JSON"))?;
        Task::load(&value)
            .filter(|task| task.id == id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "会话文件缺字段"))
    }

    // 草稿单独写入，不为一次输入重写整段对话。任务目录按项目隔离。
    pub(crate) fn read_draft(&self, id: &str) -> Option<Json> {
        let data = fs::read_to_string(self.file(id).with_extension("draft")).ok()?;
        Json::parse(&data)
    }

    pub(crate) fn write_draft(&self, id: &str, value: Option<&Json>) -> io::Result<()> {
        let path = self.file(id).with_extension("draft");
        let Some(value) = value else {
            return match fs::remove_file(path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                result => result,
            };
        };
        let temp = self.dir.join(format!(".{}.tmp", fresh_id()));
        let mut stream = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        let result = stream.write_all(value.compact().as_bytes());
        drop(stream);
        result
            .and_then(|()| fs::rename(&temp, path))
            .inspect_err(|_| {
                let _ = fs::remove_file(temp);
            })
    }

    /// 写入新任务；文件已经存在时不覆盖。
    ///
    /// # Errors
    ///
    /// 文件已存在、无法写入或无法改名时返回错误。
    pub fn create(&self, task: &Task) -> io::Result<()> {
        let file = self.file(&task.id);
        let mut out = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&file)?;
        out.write_all(task.save().write(0).as_bytes())
    }

    /// 保存任务：先写临时文件，再改名覆盖，中途退出不会留下写了一半的文件。
    ///
    /// # Errors
    ///
    /// 无法写入或无法改名时返回错误。
    pub fn save(&self, task: &Task) -> io::Result<()> {
        let file = self.file(&task.id);
        let temp = self
            .dir
            .join(format!(".{}.{}.tmp", task.id, std::process::id()));
        fs::write(&temp, task.save().write(0).as_bytes())?;
        match fs::rename(&temp, &file) {
            Ok(()) => Ok(()),
            Err(error) => {
                let _ = fs::remove_file(&temp);
                Err(error)
            }
        }
    }
}

/// 新的任务号：毫秒时间、进程号与进程内的序号，各个辅助进程之间不会重复。
pub fn fresh_id() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64);
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!("{now:013}-{:<05}-{:<03}", std::process::id(), sequence)
}

/// 项目在数据目录里的名字：路径里不能当文件名的字符换成 `-`，只留末尾的 48 个字符，再加上整条
/// 路径的散列，重名的项目不会写到一起。
fn project_key(project: &Path) -> String {
    let text = project.to_string_lossy();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x1000_0000_01b3);
    }
    let safe: String = text
        .chars()
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '-' | '_' => c,
            _ => '-',
        })
        .collect();
    let tail: String = safe
        .chars()
        .rev()
        .take(48)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{tail}-{:08x}", (hash ^ (hash >> 32)) & 0xffff_ffff)
}

/// 一个任务的占用：同一个任务同一时间只由一个窗口使用。
///
/// 占用记录在任务文件旁边的一个小文件上，靠操作系统的文件锁实现；持有者退出时自动释放。
#[derive(Debug)]
pub struct Claim {
    _file: File,
}

impl Claim {
    /// 占用任务文件 `path` 对应的任务；已被别的进程占用时为 `None`。
    ///
    /// # Errors
    ///
    /// 无法创建或打开占用文件时返回错误。
    pub fn acquire(path: &Path) -> io::Result<Option<Self>> {
        let mut name = path.file_name().unwrap_or_default().to_os_string();
        name.push(".lock");
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_file_name(name))?;
        Ok(file.try_lock().is_ok().then_some(Self { _file: file }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 任务号只由数字和连字符组成，在同一进程内不重复；项目目录的名字只用能当文件名的字符，
    /// 路径不同就不同。
    #[test]
    fn ids_and_project_names_are_safe() {
        let first = fresh_id();
        let second = fresh_id();
        assert_ne!(first, second);
        assert!(
            [first.as_str(), second.as_str()]
                .iter()
                .all(|id| id.chars().all(|c| c.is_ascii_digit() || c == '-')),
            "{first}"
        );

        let safe = |key: &str| {
            key.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        };
        let one = project_key(Path::new(r"C:\Projects\Winc"));
        let two = project_key(Path::new(r"C:\Projects\Other"));
        assert!(safe(&one), "{one}");
        assert_ne!(one, two);
        // 只留路径的末尾 48 个字符时，这两个项目的前缀相同，靠散列区分。
        let long = |leaf: &str| {
            project_key(Path::new(&format!(
                "/a/b/c/d/e/f/g/h/i/j/k/l/m/n/o/p/q/r/s/t/u/v/w/x/y/z/{leaf}"
            )))
        };
        assert_ne!(long("one"), long("two"));
    }

    /// 保存后读回的任务相同；占用只让一个持有者拿到。
    #[test]
    fn tasks_round_trip_and_claims_are_exclusive() {
        let dir = std::env::temp_dir().join(format!("winc-agent-test-{}", std::process::id()));
        let store = Store::open(Some(dir.clone()), Path::new("/p/project winc")).unwrap();
        let mut task = Task::new(fresh_id(), "claude", Path::new("/p/project winc"), 42);
        store.create(&task).unwrap();
        task.title = Some("第一条".to_owned());
        store.save(&task).unwrap();
        assert_eq!(store.load(&task.id).unwrap(), task);
        assert_eq!(store.ids(), [task.id.clone()]);
        assert_eq!(store.ids(), [task.id.clone()], "只有一个任务文件");

        let path = store.file(&task.id);
        let mine = Claim::acquire(&path).unwrap();
        assert!(mine.is_some(), "先到的工作进程拿到占用");
        assert!(
            Claim::acquire(&path).unwrap().is_none(),
            "第二个持有者被拒绝"
        );
        drop(mine);
        assert!(
            Claim::acquire(&path).unwrap().is_some(),
            "释放后可以再次占用"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
