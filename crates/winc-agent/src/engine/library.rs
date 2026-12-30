//! 只允许持有任务锁的窗口修改本地记录。删除只作用于缓存里的会话和草稿。
use super::*;
use std::{fs, io};

pub(crate) enum Change {
    Rename(String),
    Archive(bool),
    Delete,
}

impl Runner {
    pub(crate) fn manage(&mut self, id: &str, change: Change) -> io::Result<()> {
        let busy = || io::Error::from(io::ErrorKind::WouldBlock);
        let task = self
            .tasks
            .get_mut(id)
            .filter(|task| {
                !task.elsewhere
                    && task.turn.is_none()
                    && matches!(task.state, State::Ready | State::Failed { .. })
            })
            .ok_or_else(busy)?;
        if !self.claims.contains_key(id) {
            return Err(busy());
        }
        match change {
            Change::Delete => {
                fs::remove_file(self.store.file(id))?;
                self.tasks.remove(id);
                self.opened.remove(id);
                self.drop_link(id);
                self.stats.retain(|(name, _)| name != id);
                self.images.remove(id);
                self.dirty.remove(id);
                self.list_dirty = true;
                self.store.write_draft(id, None)?;
                return Ok(());
            }
            Change::Rename(name) => {
                let name = name.trim();
                if name.is_empty() || name.chars().count() > 120 || name.contains(char::is_control)
                {
                    return Err(io::ErrorKind::InvalidInput.into());
                }
                let previous = task.title.replace(name.to_owned());
                if let Err(e) = self.store.save(task) {
                    task.title = previous;
                    return Err(e);
                }
            }
            Change::Archive(value) => {
                let previous = std::mem::replace(&mut task.archived, value);
                if let Err(e) = self.store.save(task) {
                    task.archived = previous;
                    return Err(e);
                }
            }
        }
        self.dirty.insert(id.to_owned());
        self.list_dirty = true;
        Ok(())
    }

    pub(crate) fn draft(&self, id: &str) -> Option<Json> {
        self.claims.get(id)?;
        self.store.read_draft(id)
    }

    pub(crate) fn persist_draft(&self, id: &str, data: Option<&Json>) -> bool {
        self.claims.contains_key(id) && self.store.write_draft(id, data).is_ok()
    }
}
