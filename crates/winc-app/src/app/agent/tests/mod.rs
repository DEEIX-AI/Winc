//! Agent panel state, event, worktree, and rendering tests.

use super::*;
use crate::app::snapshot::{blank_app, paint};

fn test_panel(size: usize) -> (App, TurnKey) {
    let mut app = blank_app(false);
    app.toggle_agent();
    let panel = app.agent.as_mut().unwrap();
    panel.opening = Some(Opening {
        request: 1,
        send: false,
        is_new: true,
    });
    let key = TurnKey {
        session: "sample".into(),
        turn: "turn".into(),
    };
    panel.event(Event::SessionOpened(
        1,
        Session {
            id: key.session.clone(),
            cwd: PathBuf::new(),
            title: "Winc · Agent transcript".into(),
            model: None,
            effort: None,
        },
        Vec::new(),
        None,
    ));
    panel.connection = Connection::Ready;
    panel.error = None;
    for index in 0..size {
        panel.event(Event::Delta(
            key.clone(),
            index.to_string(),
            DeltaKind::Message,
            format!("消息 {index} · reply with `code`."),
        ));
    }
    (app, key)
}

fn test_temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("winc-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn app_in_dir(path: &Path) -> App {
    let mut app = blank_app(false);
    app.editor.open_folder(path).unwrap();
    app.relayout();
    app
}

fn click_hit(app: &mut App, predicate: impl Fn(&Hit) -> bool) {
    paint(app);
    let rect = app
        .agent
        .as_ref()
        .unwrap()
        .hits
        .iter()
        .find_map(|(rect, hit)| predicate(hit).then_some(*rect))
        .expect("expected matching Hit rect");
    assert!(app.agent_click(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5));
}

mod actions;
mod models;
mod provider;
mod transcript;
mod worktrees;

pub(super) use provider::RICH;
pub(super) use worktrees::RecordingProvider;
