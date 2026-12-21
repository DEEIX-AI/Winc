//! Winc AI panel state, conversation history and composer layout.

mod composer;
mod conversation;
mod panel;

use std::sync::{Arc, Mutex};

use ::winc_ai::{
    Message,
    history::{Summary, Thread},
    ui::Composer,
};
use winc_editor::shell::Cancel;

type TaskResult<T> = Arc<Mutex<Option<Result<T, String>>>>;

pub(crate) struct WincAiPanel {
    pub(crate) open: bool,
    pub(crate) in_panel: bool,
    pub(crate) right: bool,
    pub(crate) composer: Composer,
    pub(crate) thread: Option<Thread>,
    pub(crate) history: Vec<Summary>,
    store: Option<winc_store::Store>,
    opening: Option<TaskResult<winc_store::Store>>,
    after_open: Option<AfterStoreOpen>,
    resolving: Option<Resolving>,
    pub(crate) error: Option<String>,
    /// None follows the latest message.
    pub(crate) scroll: Option<f32>,
    pub(crate) content_height: f32,
    pending: Option<(TaskResult<Message>, Cancel)>,
}

impl Default for WincAiPanel {
    fn default() -> Self {
        Self {
            open: false,
            in_panel: false,
            right: true,
            composer: Composer::default(),
            thread: None,
            history: Vec::new(),
            store: None,
            opening: None,
            after_open: None,
            resolving: None,
            error: None,
            scroll: None,
            content_height: 0.0,
            pending: None,
        }
    }
}

struct Resolving {
    result: TaskResult<Option<::winc_ai::Endpoint>>,
    config: winc_config::Config,
    text: String,
    thread: Option<String>,
}

enum AfterStoreOpen {
    Conversations,
    Load(String),
    Send {
        text: String,
        thread: Option<String>,
    },
}

impl WincAiPanel {
    pub(crate) fn loading_store(&self) -> bool {
        self.opening.is_some()
    }

    pub(crate) fn busy(&self) -> bool {
        self.pending.is_some() || self.resolving.is_some()
    }

    pub(crate) fn messages(&self) -> &[Message] {
        self.thread
            .as_ref()
            .map_or(&[], |thread| thread.conversation.messages())
    }
}

/// The part of the AI panel that a new window inherits.
#[derive(Clone)]
pub(crate) struct Context {
    state: winc_config::AiPanelState,
    thread: Option<Thread>,
}
