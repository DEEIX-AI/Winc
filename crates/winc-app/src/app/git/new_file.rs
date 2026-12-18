//! 对本机 Git 仓库里新建或复制的文件提供可选的暂存提示。

use super::branch::Then;
use super::*;
use crate::app::AlertButton;

/// 本次创建或复制后可暂存的文件。
pub(super) type NewPaths = (PathBuf, Vec<PathBuf>);

impl App {
    /// 只在 Git 模块启用、用户选择提示时收集新文件。
    pub(in crate::app) fn git_prompts_for_new_files(&self) -> bool {
        self.config.git_prompt_add_new_file == Some(true) && self.git_enabled()
    }

    /// 确认文件已写入，再在后台判断是否未跟踪且未忽略。
    pub(in crate::app) fn git_check_new_file(&mut self, path: &Path) {
        self.git_check_created_paths(std::slice::from_ref(&path.to_path_buf()));
    }

    /// 一次复制已创建的各个叶子文件只检查、确认一次。
    pub(in crate::app) fn git_check_created_paths(&mut self, paths: &[PathBuf]) {
        if !self.git_enabled() || self.config.git_prompt_add_new_file != Some(true) {
            return;
        }
        let Some((root, _)) = paths.first().and_then(|path| self.repo_of(path)) else {
            return;
        };
        if !winc_editor::git::runs_here(&root) {
            return;
        }
        let paths: Vec<_> = paths
            .iter()
            .filter_map(|p| self.repo_of(p))
            .filter_map(|(owner, path)| (owner == root).then_some(path))
            .collect();
        let sender = self.git.new_file_checked.0.clone();
        self.spawn_git(UserEvent::GitNewFileChecked, move |git| {
            if let Ok(git) = git
                && let Ok(files) = git.new_untracked_files(&root, &paths)
                && !files.is_empty()
            {
                let _ = sender.send((root, files));
            }
        });
    }

    /// Git 检查完成后，在仍打开该仓库时询问一次。
    pub(in crate::app) fn poll_git_new_file(&mut self) {
        if !self.git_enabled() || self.config.git_prompt_add_new_file != Some(true) {
            while self.git.new_file_checked.1.try_recv().is_ok() {}
            return;
        }
        // 不在已有对话框上叠加提示；等窗口再次空闲时继续处理。
        if self.overlays.alert.is_some()
            || self.overlays.form_dialog.is_some()
            || self.overlays.plugin_input.is_some()
            || self.git.branch.running.is_some()
            || self.panels.name_input.is_some()
            || self.overlays.picker.open
            || self.bars.goto_input.is_some()
        {
            return;
        }
        while let Ok((root, mut paths)) = self.git.new_file_checked.1.try_recv() {
            paths.retain(|path| self.repo_of(path).is_some_and(|(now, _)| now == root));
            let [path] = paths.as_slice() else {
                if !paths.is_empty() {
                    self.show_git_add_selection(root, paths);
                    return;
                }
                continue;
            };
            let file = path.strip_prefix(&root).unwrap_or(path).to_string_lossy();
            let detail = t!("git-add-new-file-detail", file = file.as_ref());
            let path = path.clone();
            self.show_in_app_alert(
                t!("git-add-new-file-prompt"),
                &detail,
                vec![
                    AlertButton::new(t!("git-add-new-file-yes")),
                    AlertButton::cancel(t!("git-add-new-file-no")),
                ],
                None,
                false,
                move |choice, _| {
                    (choice == 0).then(|| UserEvent::GitStageNewFile(root.clone(), path.clone()))
                },
            );
            return;
        }
    }

    /// 用户同意后，只暂存选中文件；弹窗期间有外部变化时重新检查。
    pub(in crate::app) fn git_stage_new_paths(&mut self, root: PathBuf, mut paths: Vec<PathBuf>) {
        if !self.git_enabled() {
            return;
        }
        paths.retain(|path| self.repo_of(path).is_some_and(|(now, _)| now == root));
        if paths.is_empty() {
            return;
        }
        self.git_operate_in(
            root,
            t!("git-add-new-file-operation").to_owned(),
            move |git, root| {
                // 不把重新检查后新出现的子项加入；用户只选择了具体文件。
                let checked: HashSet<_> =
                    git.new_untracked_files(root, &paths)?.into_iter().collect();
                paths.retain(|path| checked.contains(path));
                // 没有路径的 git add --all 会暂存整个仓库，不能调用。
                if paths.is_empty() {
                    return Ok((String::new(), Then::Nothing));
                }
                git.stage_new_files(root, &paths)
                    .map(|summary| (summary, Then::Nothing))
            },
        );
    }
}
