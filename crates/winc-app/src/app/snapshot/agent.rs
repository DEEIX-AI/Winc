//! Interactions with the native Codex panel and its existing IME pipeline.

use super::*;
use winit::event::Ime;

fn codex_button(app: &App) -> Option<(f32, f32)> {
    app.hits.status.iter().find_map(|&(rect, item)| {
        (item == StatusItem::Agent).then_some((rect.x + rect.w / 2.0, rect.y + rect.h / 2.0))
    })
}

#[test]
fn agent_panel_is_lazy_and_uses_the_multiline_input_pipeline() {
    let mut app = blank_app(false);
    assert!(app.agent.is_none());
    let editor_width = app.layout.editor.w;
    paint(&mut app);
    let button = codex_button(&app).unwrap();
    assert!(app.layout.status.contains(button.0, button.1));
    assert!(app.agent.is_none());
    click(&mut app, button);
    assert_eq!(app.focus, Focus::Agent);
    let panel = app.agent.as_ref().unwrap();
    assert!(panel.standalone);
    assert!(app.agent_matches_workspace(panel));
    assert!(panel.attachments.is_empty());
    assert!(app.editor.workspace.is_none());
    assert!(app.editor.active().is_none());
    assert!(app.layout.editor.w < editor_width);
    assert!(app.layout.editor.right() < app.agent_rects().body.x);

    app.on_ime(Ime::Preedit("ni".into(), Some((0, 2))));
    app.on_ime(Ime::Commit("你好".into()));
    app.edit_field(|field| field.insert("\n第二行"));
    assert_eq!(app.agent.as_ref().unwrap().field.text(), "你好\n第二行");

    let before = app.agent_rects().body.w;
    let divider = app.agent_rects().divider;
    let edge = (divider.x + divider.w / 2.0, divider.y + 30.0);
    app.on_mouse_move(edge.0, edge.1);
    paint(&mut app);
    assert!(near(pixel(&app, edge), app.palette.frame_bg));

    assert!(app.agent_click(divider.x + 2.0, divider.y + 30.0));
    app.on_mouse_move(divider.x - 500.0, divider.y + 30.0);
    app.on_mouse_up(MouseButton::Left);
    let widened = app.agent_rects().body.w;
    assert!(widened > before);

    let divider = app.agent_rects().divider;
    assert!(app.agent_click(divider.x + 2.0, divider.y + 30.0));
    app.on_mouse_move(divider.x + 50.0, divider.y + 30.0);
    app.on_mouse_up(MouseButton::Left);
    let narrowed = app.agent_rects().body.w;
    assert!(narrowed < widened);

    paint(&mut app);
    assert_eq!(codex_button(&app), Some(button));
    click(&mut app, button);
    assert_eq!(app.focus, Focus::Editor);
    assert_eq!(app.layout.editor.w, editor_width);
    assert_eq!(app.agent.as_ref().unwrap().field.text(), "你好\n第二行");

    click(&mut app, button);
    assert_eq!(app.agent_rects().body.w, narrowed);
}

#[test]
fn agent_configuration_hides_the_entry_point() {
    let mut app = blank_app(false);
    app.config.agent_enabled = Some(false);
    paint(&mut app);
    assert!(codex_button(&app).is_none());
    app.toggle_agent();
    assert!(app.agent.is_none());
}

#[test]
fn agent_entry_tooltip_names_the_agent_panel_and_active_backend() {
    let mut app = blank_app(false);
    app.pointer.cursor_inside = true;
    paint(&mut app);
    let button = codex_button(&app).unwrap();

    let tooltip = |app: &mut App| {
        app.on_mouse_move(button.0, button.1);
        crate::view::tests::tooltip(app).unwrap().1
    };
    let open = winc_i18n::t!("agent-toggle-open").to_owned();
    assert!(tooltip(&mut app).starts_with(&open));
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        shoot(&mut app, "agent-entry-tooltip");
    }

    app.toggle_agent();
    app.agent.as_mut().unwrap().backend = winc_agent::Backend::Claude;
    paint(&mut app);
    let close = winc_i18n::t!("agent-toggle-close", name = "Claude").to_owned();
    assert!(tooltip(&mut app).starts_with(&close));
}

#[test]
fn agent_panel_and_actions_have_rounded_corners() {
    use crate::app::agent::{Connection, Hit};

    let mut app = blank_app(false);
    app.window.controls = true;
    app.pointer.cursor_inside = true;
    paint(&mut app);
    let entry = codex_button(&app).unwrap();
    app.toggle_agent();
    app.on_mouse_move(entry.0, entry.1);
    paint(&mut app);

    let entry_rect = app
        .hits
        .status
        .iter()
        .find_map(|(rect, item)| (*item == StatusItem::Agent).then_some(*rect))
        .unwrap();
    let background_sample = (entry_rect.x + 3.0, entry_rect.y + 4.0);
    app.on_mouse_move(0.0, 0.0);
    paint(&mut app);
    assert!(near(pixel(&app, background_sample), app.palette.frame_bg));

    app.on_mouse_move(entry.0, entry.1);
    paint(&mut app);
    let agent_hover = pixel(&app, background_sample);
    assert!(!near(agent_hover, app.palette.frame_bg));
    let outside = (entry_rect.x + 1.0, entry_rect.y + 1.0);
    assert!(!near(pixel(&app, outside), app.palette.hover));

    let settings = app
        .hits
        .status
        .iter()
        .find_map(|(rect, item)| (*item == StatusItem::Settings).then_some(*rect))
        .unwrap();
    app.on_mouse_move(settings.x + settings.w / 2.0, settings.y + settings.h / 2.0);
    paint(&mut app);
    let settings_sample = (settings.x + 3.0, settings.y + 4.0);
    assert_eq!(pixel(&app, settings_sample), agent_hover);

    app.agent.as_mut().unwrap().connection = Connection::Ready;
    paint(&mut app);
    let new = app
        .agent
        .as_ref()
        .unwrap()
        .hits
        .iter()
        .find_map(|(rect, hit)| matches!(hit, Hit::New).then_some(*rect))
        .unwrap();
    app.on_mouse_move(new.x + new.w * 0.5, new.y + new.h * 0.5);
    paint(&mut app);
    let outside = (new.x + 1.0, new.y + 1.0);
    assert!(!near(pixel(&app, outside), app.palette.hover));

    let panel = app.agent_rects().body;
    assert!(near(
        pixel(&app, (panel.x + 1.0, panel.y + 1.0)),
        app.palette.frame_bg
    ));
}

#[test]
fn agent_attaches_the_editor_selection_and_opens_local_references() {
    let root = sample_folder("agent-context");
    let mut app = app_with(&root, false);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    app.open_path(&root.join("short.rs"));
    app.go_to(1, 4, 7);
    app.agent_attach(true);
    let panel = app.agent.as_ref().unwrap();
    assert_eq!(panel.attachments[0].path(), "short.rs");

    let link = crate::app::agent::Link::parse("a.txt:2:5", true).unwrap();
    app.finish_agent_link(root.clone(), Some(root.join("a.txt")), link, false);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.name(), "a.txt");
    assert_eq!(doc.text().pos_to_line_col(doc.selection.head), (1, 4));
}

#[test]
fn standalone_agent_shows_a_composer_without_file_actions() {
    let mut app = blank_app(true);
    app.window.controls = true;
    paint(&mut app);
    let button = codex_button(&app).unwrap();
    click(&mut app, button);
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        shoot(&mut app, "codex-standalone-dark");
    } else {
        paint(&mut app);
    }
    let panel = app.agent.as_ref().unwrap();
    assert!(panel.field.view.area.h > 0.0);
    assert_eq!(panel.rects.body.y, app.layout.top_bar.y);
    assert!(near(
        pixel(
            &app,
            (
                panel.rects.body.x + 2.0,
                panel.rects.body.y + TOP_BAR_END + 2.0,
            ),
        ),
        app.palette.editor_bg
    ));
    assert!(
        !panel
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, crate::app::agent::Hit::StartReview(_)))
    );
    let (close, _) = panel
        .hits
        .iter()
        .find(|(_, hit)| matches!(hit, crate::app::agent::Hit::Close))
        .unwrap();
    assert_eq!((close.w, close.h), (BUTTON, BUTTON));
    assert_eq!(close.y, app.layout.sidebar_button.y);
    assert!(close.right() <= app.layout.controls.x);
    assert!(app.caption_controls().contains(close));
    let point = (close.x + close.w / 2.0, close.y + close.h / 2.0);
    assert!(!app.over_title_bar(point.0, point.1));
    assert!(app.over_title_bar(panel.rects.body.x + SIDEBAR_GAP + BUTTON_SMALL, point.1));
    let controls = app.layout.controls;
    assert!(!app.agent_click(controls.x + 4.0, controls.y + 4.0));
    click(&mut app, point);
    assert!(!app.agent.as_ref().unwrap().shown);
}

#[test]
fn agent_header_groups_session_actions_before_panel_controls() {
    use crate::app::agent::{Connection, Hit, Tab};

    let mut app = blank_app(false);
    app.window.controls = true;
    app.toggle_agent();
    app.agent.as_mut().unwrap().connection = Connection::Ready;

    for width in [750.0, 240.0] {
        app.agent.as_mut().unwrap().width = width;
        paint(&mut app);
        let panel = app.agent.as_ref().unwrap();
        let caption_controls = app.caption_controls();
        let actions: Vec<_> = panel
            .hits
            .iter()
            .filter(|(_, hit)| {
                matches!(
                    hit,
                    Hit::New | Hit::Show(Tab::History) | Hit::Maximize | Hit::Split | Hit::Close
                )
            })
            .collect();
        assert!(matches!(
            actions.as_slice(),
            [
                (_, Hit::New),
                (_, Hit::Show(Tab::History)),
                (_, Hit::Maximize),
                (_, Hit::Split),
                (_, Hit::Close)
            ]
        ));
        for (rect, _) in &actions {
            assert_eq!(rect.y, app.layout.sidebar_button.y);
            assert!(rect.right() <= app.layout.controls.x);
            assert!(caption_controls.contains(rect));
        }
        let gaps: Vec<_> = actions
            .windows(2)
            .map(|pair| pair[1].0.x - pair[0].0.right())
            .collect();
        assert!(gaps.iter().all(|&gap| gap > 0.0));
        assert!(gaps[1] > gaps[0]);
    }
}

#[test]
fn agent_header_panel_controls_show_state_aware_tooltips() {
    use crate::app::agent::Hit;

    let mut app = blank_app(false);
    app.window.controls = true;
    app.toggle_agent();
    app.pointer.cursor_inside = true;
    paint(&mut app);

    let control = |app: &App, wanted: &dyn Fn(&Hit) -> bool| {
        app.agent
            .as_ref()
            .unwrap()
            .hits
            .iter()
            .find_map(|(rect, hit)| wanted(hit).then_some(*rect))
            .unwrap()
    };
    let hover = |app: &mut App, rect: Rect| {
        app.on_mouse_move(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
        crate::view::tests::tooltip(app).unwrap()
    };

    let maximize = control(&app, &|hit| matches!(hit, Hit::Maximize));
    assert_eq!(
        hover(&mut app, maximize),
        (maximize, winc_i18n::t!("agent-maximize-panel").to_owned())
    );

    app.agent.as_mut().unwrap().maximized = true;
    app.relayout();
    paint(&mut app);
    let restore = control(&app, &|hit| matches!(hit, Hit::Maximize));
    assert_eq!(
        hover(&mut app, restore),
        (restore, winc_i18n::t!("agent-restore-panel").to_owned())
    );

    let split = control(&app, &|hit| matches!(hit, Hit::Split));
    assert_eq!(
        hover(&mut app, split),
        (split, winc_i18n::t!("agent-split").to_owned())
    );

    let close = control(&app, &|hit| matches!(hit, Hit::Close));
    assert_eq!(
        hover(&mut app, close),
        (close, winc_i18n::t!("agent-close-sidebar").to_owned())
    );
}

#[test]
fn agent_split_draws_solid_divider_without_bleeding_editor_underneath() {
    use crate::app::agent::Hit;
    use winit::window::CursorIcon;

    let root = sample_folder("agent-split-divider");
    let mut app = app_with(&root, false);
    let file = app.editor.workspace.as_ref().unwrap().root.join("short.rs");
    app.open_path(&file);
    app.toggle_agent();
    app.agent.as_mut().unwrap().width = 600.0;
    paint(&mut app);
    let split = app
        .agent
        .as_ref()
        .unwrap()
        .hits
        .iter()
        .find_map(|(rect, hit)| matches!(hit, Hit::Split).then_some(*rect))
        .unwrap();
    click(&mut app, (split.x + split.w / 2.0, split.y + split.h / 2.0));
    assert!(app.agent_split);

    for maximized in [false, true] {
        app.agent.as_mut().unwrap().maximized = maximized;
        paint(&mut app);

        let whole = app.agent_rects().body;
        let divider_x = whole.x + ((whole.w - 1.0) * 0.5).floor();
        for offset in [48.0, 64.0, 80.0, 120.0] {
            let y = whole.y + offset;
            assert!(near(pixel(&app, (divider_x + 0.5, y)), app.palette.border));
            assert!(near(
                pixel(&app, (divider_x - 1.5, y)),
                app.palette.editor_bg
            ));
            assert!(near(
                pixel(&app, (divider_x + 1.5, y)),
                app.palette.editor_bg
            ));
        }

        if !maximized {
            let text = app.layout.text;
            app.on_mouse_move(text.x + 24.0, text.y + 40.0);
            assert_eq!(app.pointer.cursor_icon, CursorIcon::Text);

            let edge = app.agent_rects().divider;
            app.on_mouse_move(edge.x + edge.w * 0.5, edge.y + 80.0);
            assert_eq!(app.pointer.cursor_icon, CursorIcon::EwResize);
        }

        for x in [whole.x + 80.0, divider_x + 0.5, whole.right() - 80.0] {
            app.on_mouse_move(x, whole.y + 120.0);
            assert_eq!(app.pointer.cursor_icon, CursorIcon::Default);
        }

        let left_field = app.agent.as_ref().unwrap().field.view.area;
        let right_field = app.agent_peer.as_ref().unwrap().field.view.area;
        for field in [left_field, right_field] {
            app.on_mouse_move(field.x + 10.0, field.y + field.h * 0.5);
            assert_eq!(app.pointer.cursor_icon, CursorIcon::Text);
        }
    }
}
