//! 一次新建或复制产生的 Git 候选文件树；只有叶子文件进入暂存操作。

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::PluginInputField;

#[derive(Debug, Clone)]
pub(crate) struct GitFileTree {
    pub(crate) root: PathBuf,
    pub(crate) rows: Vec<GitFileRow>,
}

#[derive(Debug, Clone)]
pub(crate) struct GitFileRow {
    pub(crate) path: PathBuf,
    pub(crate) directory: bool,
    pub(crate) depth: usize,
    pub(crate) expanded: bool,
    end: usize,
}

impl GitFileTree {
    pub(in crate::app) fn new(root: PathBuf, files: Vec<PathBuf>) -> Self {
        let mut paths = BTreeMap::new();
        for file in files
            .into_iter()
            .filter(|path| path.starts_with(&root) && path != &root)
        {
            for dir in file.ancestors().skip(1).take_while(|dir| *dir != root) {
                paths.insert(dir.to_path_buf(), true);
            }
            paths.insert(file, false);
        }
        let paths: Vec<_> = paths.into_iter().collect();
        let rows = paths
            .iter()
            .enumerate()
            .map(|(index, (path, directory))| {
                let next = index + 1;
                let end = if *directory {
                    next + paths[next..].partition_point(|(child, _)| child.starts_with(path))
                } else {
                    next
                };
                GitFileRow {
                    path: path.clone(),
                    directory: *directory,
                    depth: path
                        .strip_prefix(&root)
                        .map_or(0, |p| p.components().count().saturating_sub(1)),
                    expanded: true,
                    end,
                }
            })
            .collect();
        Self { root, rows }
    }

    pub(crate) fn check_state(&self, fields: &[PluginInputField], index: usize) -> Option<bool> {
        let row = self.rows.get(index)?;
        let from = index + usize::from(row.directory);
        let mut files = (from..row.end)
            .filter(|&i| !self.rows[i].directory)
            .map(|i| fields[i].checked);
        let first = files.next()?;
        if files.any(|checked| checked != first) {
            Some(false)
        } else {
            first.then_some(true)
        }
    }

    pub(in crate::app) fn toggle_check(
        &self,
        fields: &mut [PluginInputField],
        index: usize,
    ) -> bool {
        let Some(row) = self.rows.get(index) else {
            return false;
        };
        let checked = self.check_state(fields, index) != Some(true);
        for (i, field) in fields.iter_mut().enumerate().take(row.end).skip(index) {
            if !self.rows[i].directory {
                field.checked = checked;
            }
        }
        true
    }

    pub(in crate::app) fn toggle_directory(
        &mut self,
        fields: &mut [PluginInputField],
        index: usize,
    ) -> bool {
        let Some(row) = self.rows.get_mut(index).filter(|row| row.directory) else {
            return false;
        };
        row.expanded = !row.expanded;
        let mut hidden_until = 0;
        for (i, (row, field)) in self.rows.iter().zip(fields).enumerate() {
            field.hidden = i < hidden_until;
            if row.directory && !row.expanded {
                hidden_until = hidden_until.max(row.end);
            }
        }
        true
    }

    pub(in crate::app) fn selected(self, fields: Vec<PluginInputField>) -> Vec<PathBuf> {
        self.rows
            .into_iter()
            .zip(fields)
            .filter_map(|(row, field)| (!row.directory && field.checked).then_some(row.path))
            .collect()
    }
}

/// 向右缩进目录层级后，为折叠箭头保留一个独立的点击区域。
pub(in crate::app) fn layout_rows(
    dialog: &super::PluginInputDialog,
    mut layout: crate::layout::PluginInputLayout,
) -> crate::layout::PluginInputLayout {
    let super::PluginInputMode::ChooseGitFiles(tree) = &dialog.mode else {
        return layout;
    };
    for (index, (row, node)) in layout.rows.iter_mut().zip(&tree.rows).enumerate() {
        if dialog.fields[index].hidden {
            continue;
        }
        let indent = (node.depth as f32 * 14.0).min((row.label.w - 50.0).max(0.0));
        let x = row.control.x + indent;
        if node.directory {
            row.browse = Some(cpui_render::Rect::new(
                x - 2.0,
                row.control.y,
                18.0,
                row.control.h,
            ));
        }
        let shift = indent + 18.0;
        row.control.x += shift;
        row.control.w = (row.control.w - shift).max(0.0);
        row.label.x += shift;
        row.label.w = (row.label.w - shift).max(0.0);
    }
    layout
}
