//! Conversation requests and encrypted history.

use super::*;
use crate::app::{App, UserEvent};
use crate::web::ai;

impl App {
    pub(in crate::app) fn send_winc_ai(&mut self) {
        if self.winc_ai.busy() || !self.winc_ai.composer.can_send() {
            return;
        }
        if ::winc_ai::Endpoint::from_config(&self.config).is_none() {
            self.winc_ai.error = Some(winc_i18n::t!("winc-ai-model-required").to_owned());
            self.request_redraw();
            return;
        }
        let action = AfterStoreOpen::Send {
            text: self.winc_ai.composer.textarea.field.text().to_owned(),
            thread: self.winc_ai.thread.as_ref().map(|t| t.summary.id.clone()),
        };
        if !self.ensure_winc_ai_store(action) {
            return;
        }
        let config = self.config.clone();
        let result = Arc::new(Mutex::new(None));
        let output = Arc::clone(&result);
        self.winc_ai.resolving = Some(Resolving {
            result,
            config: config.clone(),
            text: self.winc_ai.composer.textarea.field.text().to_owned(),
            thread: self.winc_ai.thread.as_ref().map(|t| t.summary.id.clone()),
        });
        self.winc_ai.error = None;
        self.spawn_blocking_then(UserEvent::WincAiCredentialsReady, move || {
            *output.lock().unwrap() = Some(ai::resolve_endpoint(&config));
        });
        self.request_redraw();
    }

    pub(in crate::app) fn finish_winc_ai_credentials(&mut self) {
        let Some(resolving) = self.winc_ai.resolving.as_ref() else {
            return;
        };
        if resolving.result.lock().unwrap().is_none() {
            return;
        }
        let resolving = self.winc_ai.resolving.take().unwrap();
        let result = resolving.result.lock().unwrap().take();
        if !self.winc_ai_shown()
            || self.winc_ai.composer.textarea.field.text() != resolving.text
            || self.winc_ai.thread.as_ref().map(|t| &t.summary.id) != resolving.thread.as_ref()
        {
            self.request_redraw();
            return;
        }
        if self.config != resolving.config {
            self.winc_ai.error = Some(winc_i18n::t!("winc-ai-settings-changed").to_owned());
            self.request_redraw();
            return;
        }
        match result {
            Some(Ok(Some(endpoint))) => self.start_winc_ai_request(endpoint),
            Some(Ok(None)) => {
                self.winc_ai.error = Some(winc_i18n::t!("winc-ai-model-required").to_owned());
            }
            Some(Err(error)) => self.winc_ai.error = Some(error),
            None => {}
        }
        self.request_redraw();
    }

    fn start_winc_ai_request(&mut self, endpoint: ::winc_ai::Endpoint) {
        let text = self
            .winc_ai
            .composer
            .textarea
            .field
            .text()
            .trim()
            .to_owned();
        let result = (|| {
            let mut thread = match self.winc_ai.thread.as_ref().map(|t| t.summary.id.clone()) {
                Some(id) => Thread::load(self.winc_ai_store()?, &id)
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| "Conversation not found".to_owned())?,
                None => Thread::new(&endpoint.model).map_err(|e| e.to_string())?,
            };
            thread.summary.model.clone_from(&endpoint.model);
            thread.push(Message::user(text));
            thread
                .save(self.winc_ai_store()?)
                .map_err(|e| e.to_string())?;
            Ok::<_, String>(thread)
        })();
        let thread = match result {
            Ok(thread) => thread,
            Err(error) => {
                self.winc_ai.error = Some(error);
                self.request_redraw();
                return;
            }
        };
        let messages = thread.conversation.messages().to_vec();
        self.winc_ai.thread = Some(thread);
        self.winc_ai.composer.reset();
        self.winc_ai.error = None;
        self.winc_ai.scroll = None;
        self.remember_winc_ai();

        let result = Arc::new(Mutex::new(None));
        let output = Arc::clone(&result);
        let cancel = Cancel::default();
        let worker_cancel = cancel.clone();
        self.winc_ai.pending = Some((result, cancel));
        self.spawn_blocking_then(UserEvent::WincAiReady, move || {
            let mut curl = crate::web::ai_curl();
            curl.args(["--user-agent", &format!("Winc/{}", winc_version::VERSION)]);
            let reply = ai::complete_messages(
                &endpoint,
                "Continue the conversation. Respond to the latest user message.",
                &messages,
                curl,
                &worker_cancel,
            )
            .map_err(ai::describe);
            *output.lock().unwrap() = Some(reply);
        });
        self.request_redraw();
    }

    pub(in crate::app) fn finish_winc_ai(&mut self) {
        let Some((result, _)) = self.winc_ai.pending.as_ref() else {
            return;
        };
        if result.lock().unwrap().is_none() {
            return;
        }
        let (result, _) = self.winc_ai.pending.take().unwrap();
        if let Some(reply) = result.lock().unwrap().take() {
            match reply {
                Ok(message) => {
                    if let Some(thread) = self.winc_ai.thread.as_mut() {
                        thread.push(message);
                        if let Some(store) = &self.winc_ai.store
                            && let Err(error) = thread.save(store)
                        {
                            self.winc_ai.error = Some(error.to_string());
                        }
                    }
                }
                Err(error) => self.winc_ai.error = Some(error),
            }
        }
        self.winc_ai.scroll = None;
        self.request_redraw();
    }
}
