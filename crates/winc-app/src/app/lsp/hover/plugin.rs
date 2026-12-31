//! 代码插件转换悬停说明：先显示服务器的原文，插件应答后就地替换。卡片收起时取消未应答的请求。

use super::*;

/// 一份说明同一时刻只交给一个插件。插件列表在本次转换期间保持不变。
pub(super) struct Asked {
    /// 当前插件在应答的插件列表中的位置。
    index: usize,
    /// 插件进程的启动序号与请求序号。
    call: (u64, u64),
    /// 翻译等操作可能需要网络，沿用插件发起语言服务请求的等待上限。
    deadline: Instant,
    /// 发给当前插件的内容。插件不作修改时原样交给下一个插件。
    input: Vec<Markup>,
}

impl Answer {
    /// 正在转换这份说明的插件与请求。
    fn waiting(&self) -> Option<(&Arc<str>, &Asked)> {
        let asked = self.asked.as_ref()?;
        Some((&self.providers.as_ref()?[asked.index].0, asked))
    }

    /// 取走在途请求。再次打开卡片时从服务器原文开始转换。
    pub(super) fn cancel(&mut self) -> Option<(Arc<str>, (u64, u64))> {
        let asked = self.asked.take()?;
        let providers = self.providers.take()?;
        Some((Arc::clone(&providers[asked.index].0), asked.call))
    }
}

impl App {
    /// 悬停位置仍属于当前文档版本时返回该文档。
    fn hover_document(&self) -> Option<&Document> {
        let anchor = self.lsp.hover.anchor?;
        self.shown_document(anchor.doc)
            .filter(|d| d.revision == anchor.revision)
    }

    /// 只转换实际显示的说明。重新打开相同位置时，仅在插件启停或上次转换被打断后重新转换。
    pub(super) fn ask_hover_plugins(&mut self) {
        let Some(doc) = self.hover_document() else {
            return;
        };
        let providers = self.code_hover_providers(doc);
        let mut changed = false;
        for i in 0..self.lsp.hover.answers.len() {
            let (earlier, rest) = self.lsp.hover.answers.split_at_mut(i);
            let answer = &mut rest[0];
            if answer.contents.is_empty()
                || answer.providers.as_ref() == Some(&providers)
                || earlier.last().is_some_and(|a| a.end == answer.end)
            {
                continue;
            }
            let cancel = answer.cancel();
            changed |= answer.shown.take().is_some();
            answer.providers = Some(providers.clone());
            if let Some((plugin, call)) = cancel {
                self.code_document_cancel(&plugin, call);
            }
            if !providers.is_empty() {
                let input = self.lsp.hover.answers[i].contents.clone();
                self.ask_next_hover_plugin(i, 0, input);
            }
        }
        if changed {
            self.lsp.hover.merge();
            self.request_redraw();
        }
    }

    /// 把目前有效的说明交给下一个仍在运行的插件。
    fn ask_next_hover_plugin(&mut self, i: usize, mut index: usize, input: Vec<Markup>) {
        let Some(anchor) = self.lsp.hover.anchor else {
            return;
        };
        while let Some((plugin, generation)) = self.lsp.hover.answers[i]
            .providers
            .as_ref()
            .and_then(|providers| providers.get(index))
            .cloned()
        {
            if self.code_process_live(&plugin, generation)
                && let Some(call) = self.code_hover_ask(&plugin, (anchor.doc, anchor.at), &input)
            {
                let deadline =
                    Instant::now() + crate::app::lsp::features::WORKSPACE_REQUEST_TIMEOUT;
                self.lsp.hover.answers[i].asked = Some(Asked {
                    index,
                    call,
                    input,
                    deadline,
                });
                return;
            }
            index += 1;
        }
    }

    /// 卡片关闭时取消在途请求。
    pub(super) fn cancel_hover_plugins(&mut self) {
        for i in 0..self.lsp.hover.answers.len() {
            if let Some((plugin, call)) = self.lsp.hover.answers[i].cancel() {
                self.code_document_cancel(&plugin, call);
            }
        }
    }

    /// 退出或未应答的插件不应阻断后续转换。只在有在途请求时安排唤醒。
    pub(in crate::app::lsp) fn hover_plugin_tick(&mut self, now: Instant) -> Option<Instant> {
        self.lsp.hover.anchor?;
        for i in 0..self.lsp.hover.answers.len() {
            let Some((plugin, asked)) = self.lsp.hover.answers[i].waiting() else {
                continue;
            };
            if now >= asked.deadline {
                let plugin = Arc::clone(plugin);
                self.code_document_cancel(&plugin, asked.call);
            } else if self.code_process_live(plugin, asked.call.0) {
                continue;
            }
            self.lsp_hover_transformed(i, None);
        }
        self.lsp
            .hover
            .answers
            .iter()
            .filter_map(|a| a.asked.as_ref().map(|r| r.deadline))
            .min()
    }

    /// 返回正在等待插件 `plugin` 应答请求 `call` 的说明序号。
    pub(in crate::app) fn lsp_hover_waiting(
        &self,
        plugin: &str,
        call: (u64, u64),
    ) -> Option<usize> {
        self.lsp.hover.answers.iter().position(|a| {
            a.waiting()
                .is_some_and(|(name, asked)| name.as_ref() == plugin && asked.call == call)
        })
    }

    /// 只接收当前版本的应答。用户正在选择卡片文字时，留待下次打开卡片再转换。
    pub(in crate::app) fn lsp_hover_transformed(
        &mut self,
        i: usize,
        contents: Option<Vec<Markup>>,
    ) {
        let Some(asked) = self.lsp.hover.answers[i].asked.take() else {
            return;
        };
        if self.hover_document().is_none()
            || self.lsp_tip_selecting(TipCard::Hover)
            || self.lsp_tip_selecting(TipCard::Diagnostic)
        {
            self.lsp.hover.answers[i].providers = None;
            return;
        }
        let mut input = asked.input;
        if let Some(contents) = contents {
            let lines = markup_lines(&contents);
            if lines.iter().any(|line| !line.text.trim().is_empty()) {
                self.lsp.hover.answers[i].shown = Some(lines);
                self.lsp.hover.merge();
                self.request_redraw();
                input = clipped(contents);
            }
        }
        self.ask_next_hover_plugin(i, asked.index + 1, input);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_chain_keeps_the_translation_through_null_and_exit() {
        let mut app = App::for_test(
            winc_editor::Editor::default(),
            winc_config::Config::default(),
        );
        app.plugins = Some(Box::default());
        app.new_file();
        app.editor.active_mut().unwrap().set_language("short.rs");
        for plugin in ["acme.a", "acme.b", "acme.c", "acme.d"] {
            app.code_fake_hover(plugin);
        }
        app.code_tick(Instant::now());
        let doc = app.editor.active().unwrap();
        app.lsp.hover.anchor = Some(Anchor {
            doc: doc.id,
            revision: doc.revision,
            at: 0,
            word: None,
        });
        let original = vec![Markup {
            kind: MarkupKind::PlainText,
            value: "original".into(),
        }];
        app.lsp.hover.answers.push(Answer {
            lines: Some(markup_lines(&original)),
            contents: original,
            ..Answer::default()
        });
        app.lsp.hover.merge();
        app.ask_hover_plugins();

        let reply = |app: &mut App, plugin: &str, result: &str| {
            let id = app.lsp.hover.answers[0].asked.as_ref().unwrap().call.1;
            app.code_message(
                plugin,
                &format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{result}}}"#),
            );
        };
        reply(
            &mut app,
            "acme.a",
            r#"{"contents":[{"kind":"plaintext","value":"translated"}]}"#,
        );
        reply(&mut app, "acme.b", "null");
        app.code_fake_stop("acme.c");
        app.hover_plugin_tick(Instant::now());
        assert!(
            app.code_fake_sent("acme.d")
                .iter()
                .any(|s| s.contains("translated"))
        );

        app.dismiss_lsp_hover();
        assert!(
            app.code_fake_sent("acme.d")
                .iter()
                .any(|s| s.contains("$/cancelRequest"))
        );
    }
}
