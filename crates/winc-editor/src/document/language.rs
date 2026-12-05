//! 按文件名及首行确定文档语言。

use super::*;

impl Document {
    /// 按文件名更新未手动指定的语言。返回语言是否改变。
    pub fn update_language(
        &mut self,
        associations: Option<&winc_syntax::FileAssociations>,
    ) -> bool {
        if self.language_chosen || self.is_pending() {
            return false;
        }
        let Some(name) = self
            .path
            .as_deref()
            .and_then(crate::file_name)
            .map(std::borrow::Cow::into_owned)
        else {
            return false;
        };
        self.detect_language(&name, associations, false)
    }

    pub(super) fn detect_language(
        &mut self,
        name: &str,
        associations: Option<&winc_syntax::FileAssociations>,
        force: bool,
    ) -> bool {
        let first: String = self
            .text
            .line_prefix(0, SHEBANG_CHARS * 4)
            .slice()
            .chars()
            .take(SHEBANG_CHARS)
            .collect();
        let language = associations.map_or_else(
            || winc_syntax::detect_with_first_line(name, &first),
            |types| types.detect(name, &first),
        );
        let changed = !std::ptr::eq(language, self.highlighter.language());
        if changed || force {
            self.language_chosen = false;
            self.apply_language(language);
        }
        changed
    }
}
