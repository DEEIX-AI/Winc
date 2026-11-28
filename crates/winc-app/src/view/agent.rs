//! Paints the Codex panel with the existing renderer and multiline input field.

mod composer;
mod header;
mod interactions;
mod markdown;
mod overlays;
mod p0;
mod status;
mod transcript;

use composer::draw_composer;
use header::draw_header;
use interactions::{draw_approval, draw_elicitation};
use overlays::{draw_permissions, draw_workspace_prompt, draw_worktrees};
use status::{draw_session_usage, draw_status};
use transcript::draw_chat;

use winc_agent::{
    ApprovalDecision, ApprovalKind, Backend, ElicitationFieldKind, ItemKind, PermissionMode,
};

use crate::app::Focus;
use crate::app::agent::{
    Card, Connection, Hit, Link, Panel, Tab, TextHit, TextPoint, TextSelection,
};
use crate::layout::wrap_text;

use super::*;

const ROW: f32 = 20.0;
const CARD_PAD: f32 = TAB_INSET;
const USER_MESSAGE_PAD_X: f32 = CARD_PAD + 5.0;
const CARD_GAP: f32 = SIDEBAR_GAP;
const CONTENT_TOP: f32 = SIDEBAR_LIST_GAP;
const USER_MESSAGE_PAD_Y: f32 = SIDEBAR_GAP;
const MESSAGE_FOOTER: f32 = 16.0;
const STATUS_TOP_GAP: f32 = SIDEBAR_GAP + SIDEBAR_LIST_GAP;
const STATUS_PAD_Y: f32 = 6.0;
const RUNNING_SPIN_SCALE: f32 = 0.5;
const FOLLOW_MIN_SPEED: f32 = 180.0;
const FOLLOW_MAX_SPEED: f32 = 720.0;
const FOLLOW_CATCHUP_GAIN: f32 = 3.0;
const FOLLOW_MAX_CARDS_GAP: usize = 16;

#[derive(Clone, Copy, Default)]
pub(super) struct Faux {
    pub(super) bold: bool,
    pub(super) italic: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AgentFont {
    Ui,
    Mono,
    Prose,
}

fn font(kind: AgentFont, size: f32, faux: Faux) -> cpui_render::Font {
    let font = match kind {
        AgentFont::Ui => cpui_render::Font::ui(size),
        AgentFont::Mono => cpui_render::Font::mono(size),
        AgentFont::Prose => cpui_render::Font::new(crate::theme::PROSE_FONT, size),
    };
    let font = if faux.bold { font.bold() } else { font };
    if faux.italic { font.italic() } else { font }
}

trait AgentFrameCompat {
    fn measure_compat(&mut self, kind: AgentFont, size: f32, text: &str) -> f32;
    fn metrics_compat(&self, kind: AgentFont, size: f32) -> cpui_render::Metrics;
    fn advances_faux(&mut self, kind: AgentFont, faux: Faux, size: f32, chars: &[char])
    -> Vec<f32>;
    fn advance_faux(&mut self, kind: AgentFont, faux: Faux, size: f32, c: char) -> f32;
    #[allow(clippy::too_many_arguments)]
    fn text_compat(
        &mut self,
        kind: AgentFont,
        size: f32,
        x: f32,
        baseline: f32,
        text: &str,
        color: Color,
        clip: Rect,
    ) -> f32;
    fn rect_clipped_compat(&mut self, rect: Rect, color: Color, radius: f32, clip: Rect);
    fn rect_corners_compat(&mut self, rect: Rect, color: Color, radii: [f32; 4], clip: Rect);
}

impl AgentFrameCompat for Frame<'_> {
    fn measure_compat(&mut self, kind: AgentFont, size: f32, text: &str) -> f32 {
        self.measure(font(kind, size, Faux::default()), text)
    }

    fn metrics_compat(&self, kind: AgentFont, size: f32) -> cpui_render::Metrics {
        self.metrics(font(kind, size, Faux::default()))
    }

    fn advances_faux(
        &mut self,
        kind: AgentFont,
        faux: Faux,
        size: f32,
        chars: &[char],
    ) -> Vec<f32> {
        self.advances(font(kind, size, faux), chars)
    }

    fn advance_faux(&mut self, kind: AgentFont, faux: Faux, size: f32, c: char) -> f32 {
        self.measure(font(kind, size, faux), &c.to_string())
    }

    fn text_compat(
        &mut self,
        kind: AgentFont,
        size: f32,
        x: f32,
        baseline: f32,
        text: &str,
        color: Color,
        clip: Rect,
    ) -> f32 {
        self.text(
            font(kind, size, Faux::default()),
            (x, baseline),
            text,
            color,
            clip,
        )
    }

    fn rect_clipped_compat(&mut self, rect: Rect, color: Color, radius: f32, clip: Rect) {
        self.rect_clipped(rect, radius, color, clip);
    }

    fn rect_corners_compat(&mut self, rect: Rect, color: Color, radii: [f32; 4], clip: Rect) {
        self.rect_corners(rect, radii, color, clip);
    }
}

fn follow_distance(
    cards: &std::collections::VecDeque<Card>,
    from: (usize, f32),
    to: (usize, f32),
) -> f32 {
    if from.0 > to.0 {
        return -follow_distance(cards, to, from);
    }
    if from.0 == to.0 {
        return to.1 - from.1;
    }
    let mut dist = (cards[from.0].display_height() - from.1).max(0.0);
    for card in cards.iter().take(to.0).skip(from.0 + 1) {
        dist += card.display_height();
    }
    dist + to.1
}

fn follow_advance(
    cards: &std::collections::VecDeque<Card>,
    from: (usize, f32),
    step: f32,
) -> (usize, f32) {
    let mut row = from.0;
    let mut offset = from.1 + step;
    let last = cards.len().saturating_sub(1);
    while row < last && offset >= cards[row].display_height() {
        offset -= cards[row].display_height();
        row += 1;
    }
    (row, offset.max(0.0))
}

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    if app.agent_rects().body.w <= 0.0 {
        return;
    }
    // The field and chat caches are mutated while drawing. The existing
    // input renderer also reads the window's theme, metrics and IME state.
    if let Some(mut panel) = app.agent.take() {
        let whole = panel.rects.body;
        if app.agent_split {
            frame.rect(whole, app.palette.editor_bg);
            let left_w = ((whole.w - 1.0) * 0.5).floor().max(0.0);
            let right_x = whole.x + left_w + 1.0;
            let left = Rect::new(whole.x, whole.y, left_w, whole.h);
            let right = Rect::new(
                right_x,
                whole.y,
                (whole.right() - right_x).max(0.0),
                whole.h,
            );
            panel.rects.body = if app.agent_focus_right { right } else { left };
            draw_panel(app, frame, &mut panel);
            if let Some(mut peer) = app.agent_peer.take() {
                peer.rects.body = if app.agent_focus_right { left } else { right };
                let focus = app.focus;
                app.focus = Focus::Editor;
                draw_panel(app, frame, &mut peer);
                app.focus = focus;
                peer.rects.body = whole;
                app.agent_peer = Some(peer);
            }
            frame.rect(
                Rect::new(whole.x + left_w, whole.y, 1.0, whole.h),
                app.palette.border,
            );
        } else {
            draw_panel(app, frame, &mut panel);
        }
        panel.rects.body = whole;
        app.agent = Some(panel);
    }
}

fn draw_panel(app: &mut App, frame: &mut Frame<'_>, panel: &mut Panel) {
    let area = panel.rects.body;
    panel.hits.clear();
    panel.text_hits.clear();
    panel.viewport = Rect::default();
    panel.queue_viewport = Rect::default();
    if area.w <= 0.0 || area.h <= 0.0 {
        return;
    }
    let p = app.palette;
    frame.rect(area, p.editor_bg);
    if area.h < 110.0 {
        panel.field.view.area = Rect::default();
        return;
    }
    let (x, y) = app.mouse();
    let body = area.inset(SIDEBAR_GAP, SIDEBAR_GAP);
    let (header, project_matches) = draw_header(app, frame, panel, area, body);

    let top = header.bottom() + SIDEBAR_LIST_GAP;
    let mut top = draw_session_usage(app, frame, panel, body, top);
    if panel.workspace_parallel {
        let warning = t!("agent-parallel");
        let lines = wrap_text(warning, body.w, |text| {
            frame.measure_compat(AgentFont::Ui, app.fonts.ui, text)
        });
        for text in lines {
            let row = Rect::new(body.x, top, body.w, ROW);
            ui_text(frame, app, row.x, row, text, p.warning, body);
            top += ROW;
        }
    }
    let layout = draw_composer(app, frame, panel, body, top, project_matches);
    let area = layout.area;
    let permission = layout.permission;
    let focused = layout.focused;
    let worktree_button = layout.worktree_button;

    if area.h > 0.0 {
        match panel.tab {
            Tab::Chat if panel.approval().is_some() => draw_approval(app, frame, panel, area),
            Tab::Chat if panel.elicitation().is_some() => draw_elicitation(app, frame, panel, area),
            Tab::Chat => {
                let mut chat = area;
                let thinking = panel.thinking();
                if thinking {
                    let height = ROW.min(area.h);
                    chat.h -= height;
                    let row = Rect::new(area.x, chat.bottom(), area.w, height);
                    draw_thinking(app, frame, row);
                }
                if panel
                    .transcript()
                    .is_none_or(|transcript| transcript.cards.is_empty())
                {
                    panel.viewport = chat;
                    if !thinking {
                        draw_empty_chat(app, frame, chat, panel.backend);
                    }
                } else {
                    draw_chat(app, frame, panel, chat);
                }
            }
            Tab::Changes => p0::draw_changes_tab(app, frame, panel, area),
            Tab::History => p0::draw_history_tab(app, frame, panel, area),
            Tab::Models | Tab::Backends => draw_catalog(app, frame, panel, area),
        }
    }
    if panel.workspace_prompt_open() {
        draw_workspace_prompt(app, frame, panel, body);
    } else if panel.permissions_open {
        draw_permissions(app, frame, panel, body, permission);
    } else if panel.worktree_open
        && let Some(button) = worktree_button
    {
        draw_worktrees(app, frame, panel, body, button);
    } else if focused && app.ime.field_preedit.is_empty() {
        let choices: Vec<_> = panel.completion.items().collect();
        let total = choices.len();
        let visible = total.min(((area.h / TREE_ROW) as usize).min(10));
        if visible > 0 {
            let selected = panel.completion.selected().min(total - 1);
            let start = selected
                .saturating_sub(visible - 1)
                .min(total.saturating_sub(visible));
            let popup = Rect::new(
                area.x,
                area.bottom() - visible as f32 * TREE_ROW,
                area.w,
                visible as f32 * TREE_ROW,
            );
            surface(frame, popup, p.popup_bg, p.border, RADIUS_ROW, area);
            let mut overlay = Vec::new();
            for (slot, (label, description, is_selected)) in
                choices.into_iter().skip(start).take(visible).enumerate()
            {
                let index = start + slot;
                let row = Rect::new(
                    popup.x + 1.0,
                    popup.y + slot as f32 * TREE_ROW,
                    (popup.w - 2.0).max(0.0),
                    TREE_ROW,
                );
                let hovered = app.cursor_inside() && row.contains(x, y);
                draw_button(frame, p, row, popup, hovered, is_selected);
                let inner = row.inset(SIDEBAR_GAP, 0.0);
                if let Some(desc) = description {
                    let label_w = frame
                        .measure_compat(AgentFont::Ui, app.fonts.ui, label)
                        .min(inner.w * 0.55);
                    let label_rect = Rect::new(inner.x, inner.y, label_w, inner.h);
                    let label_text = ellipsize(frame, label, app.fonts.ui, label_rect.w);
                    ui_text(
                        frame,
                        app,
                        label_rect.x,
                        label_rect,
                        &label_text,
                        p.text,
                        label_rect,
                    );
                    let desc_x = label_rect.right() + SIDEBAR_GAP;
                    let desc_w = (inner.right() - desc_x).max(0.0);
                    if desc_w > 16.0 {
                        let desc_rect = Rect::new(desc_x, inner.y, desc_w, inner.h);
                        let desc_text = ellipsize(frame, desc, app.fonts.ui_small, desc_rect.w);
                        ui_text_small(
                            frame,
                            app,
                            desc_rect.x,
                            desc_rect,
                            &desc_text,
                            p.text_muted,
                            desc_rect,
                        );
                    }
                } else {
                    let label_text = ellipsize(frame, label, app.fonts.ui, inner.w);
                    ui_text(frame, app, inner.x, inner, &label_text, p.text, inner);
                }
                overlay.push((row, Hit::Complete(index)));
            }
            panel.hits.splice(0..0, overlay);
        }
    }
}

fn permission_label(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::Ask => t!("agent-permission-ask"),
        PermissionMode::AutoReview => t!("agent-permission-auto"),
        PermissionMode::FullAccess => t!("agent-permission-full"),
    }
}

fn button_width(app: &App, frame: &mut Frame<'_>, label: &str) -> f32 {
    frame
        .measure_compat(AgentFont::Ui, app.fonts.ui, label)
        .ceil()
        + 2.0 * SIDEBAR_GAP
}

fn surface(frame: &mut Frame<'_>, rect: Rect, fill: Color, edge: Color, radius: f32, clip: Rect) {
    frame.rect_clipped_compat(rect, edge, radius, clip);
    frame.rect_clipped_compat(rect.inset(1.0, 1.0), fill, radius - 1.0, clip);
}

fn draw_thinking(app: &App, frame: &mut Frame<'_>, row: Rect) {
    const PERIOD: f32 = 1.8;
    const STRIPS: usize = 16;

    let x = row.x + CARD_PAD;
    let label = t!("agent-thinking");
    let end = ui_text_small(frame, app, x, row, label, app.palette.text_muted, row);
    let text_clip = row.intersect(Rect::new(x, row.y, end - x, row.h));

    // Clip the highlight to the glyphs by painting the same text in narrow strips.
    let width = ((end - x) * 0.65).max(1.0);
    let seconds = icons::spin_turn() / crate::theme::SPIN_SPEED;
    let phase = (seconds / PERIOD).fract();
    let left = x - width + (end - x + width) * phase;
    let strip_width = width / STRIPS as f32;
    for index in 0..STRIPS {
        let offset = index as f32 + 0.5;
        let strength = (std::f32::consts::PI * offset / STRIPS as f32).sin();
        let strip = Rect::new(left + index as f32 * strip_width, row.y, strip_width, row.h);
        let clip = text_clip.intersect(strip);
        if clip.w > 0.0 {
            ui_text_small(
                frame,
                app,
                x,
                row,
                label,
                app.palette.text.alpha(strength),
                clip,
            );
        }
    }
}

fn draw_empty_chat(app: &App, frame: &mut Frame<'_>, area: Rect, backend: Backend) {
    if area.h < 110.0 {
        return;
    }
    let p = app.palette;
    let top = area.y + (area.h * 0.25).min(130.0);
    let center = area.x + area.w / 2.0;
    if backend == Backend::Codex {
        icons::codex(frame, (center, top + BUTTON / 2.0), p.text_muted, area);
    }
    let label = if backend == Backend::Codex {
        std::borrow::Cow::Borrowed(t!("agent-empty-chat"))
    } else {
        std::borrow::Cow::Owned(t!("agent-empty-backend", name = backend.name()))
    };
    let width = frame.measure_compat(AgentFont::Ui, app.fonts.ui, &label);
    let row = Rect::new(area.x, top + BUTTON + SIDEBAR_LIST_GAP, area.w, TREE_ROW);
    ui_text(
        frame,
        app,
        (center - width / 2.0).max(area.x),
        row,
        &label,
        p.text_muted,
        area,
    );
}

fn draw_catalog(app: &App, frame: &mut Frame<'_>, panel: &mut Panel, area: Rect) {
    let mut rows: Vec<(String, Hit, bool)> = match panel.tab {
        Tab::History => Vec::new(),
        Tab::Models => panel
            .models()
            .iter()
            .map(|model| {
                let label = if model.is_default {
                    t!("agent-model-default", name = model.name.as_str())
                } else {
                    model.name.clone()
                };
                (
                    label,
                    Hit::ChooseModel(model.id.clone()),
                    panel.model().is_some_and(|m| m.id == model.id),
                )
            })
            .collect(),
        Tab::Backends => [Backend::Codex, Backend::Claude, Backend::Antigravity]
            .into_iter()
            .map(|backend| {
                (
                    backend.name().into(),
                    Hit::ChooseBackend(backend),
                    panel.backend == backend,
                )
            })
            .collect(),
        _ => return,
    };
    if panel.tab == Tab::Models {
        rows.extend(
            panel
                .model()
                .into_iter()
                .flat_map(|model| &model.efforts)
                .map(|effort| {
                    (
                        format!("{} · {}", t!("agent-effort"), effort),
                        Hit::ChooseEffort(effort.clone()),
                        panel.effort() == Some(effort),
                    )
                }),
        );
    }
    panel.viewport = area;
    if panel.more() {
        rows.push((t!("agent-more").into(), Hit::More, false));
    }
    if rows.is_empty() {
        let label = match panel.tab {
            Tab::History if panel.backend != Backend::Codex => std::borrow::Cow::Owned(t!(
                "agent-backend-history-empty",
                name = panel.backend.name()
            )),
            Tab::History => std::borrow::Cow::Borrowed(t!("agent-history-empty")),
            _ => std::borrow::Cow::Borrowed(t!("agent-models-empty")),
        };
        let row = Rect::new(area.x, area.y, area.w, ROW);
        ui_text(frame, app, row.x, row, &label, app.palette.text_muted, area);
        panel.max_scroll = 0.0;
        return;
    }
    let stride = TREE_ROW + BUTTON_GAP;
    panel.max_scroll = (rows.len() as f32 * stride - area.h).max(0.0);
    panel.scroll = panel.scroll.min(panel.max_scroll);
    let first = (panel.scroll / stride) as usize;
    let switching = panel.tab == Tab::Backends && panel.backend_switch_blocked();
    let mut actions = Actions {
        app,
        frame,
        hits: &mut panel.hits,
    };
    for (index, (label, hit, selected)) in rows.into_iter().enumerate().skip(first) {
        let y = area.y + index as f32 * stride - panel.scroll;
        if y >= area.bottom() {
            break;
        }
        let row = Rect::new(area.x, y, area.w, TREE_ROW).intersect(area);
        actions.button(row, &label, hit, selected, !switching || selected);
    }
}

pub(crate) struct CardLayout {
    width: f32,
    size: f32,
    palette: &'static crate::theme::Palette,
    expanded: bool,
    body: Body,
}

impl CardLayout {
    pub(crate) fn scroll_table(&mut self, section: usize, table: usize, pixels: f32) {
        if let Body::Markdown(blocks) = &mut self.body
            && let Some(block) = blocks.get_mut(section)
        {
            block.scroll_table(table, pixels);
        }
    }

    pub(crate) fn selected_text(&self, selection: TextSelection) -> String {
        let (first, last) = selection.ordered();
        let mut runs: Box<dyn Iterator<Item = &str> + '_> = match &self.body {
            Body::Lines(lines) => Box::new(lines.iter().map(|line| line.text.as_str())),
            Body::Markdown(blocks) => Box::new(blocks.iter().map(markdown::RichBlock::text)),
        };
        runs.by_ref()
            .enumerate()
            .skip(first.section)
            .take(last.section - first.section + 1)
            .map(|(section, text)| {
                let from = if section == first.section {
                    first.offset
                } else {
                    0
                };
                let to = if section == last.section {
                    last.offset
                } else {
                    usize::MAX
                };
                text.chars()
                    .skip(from)
                    .take(to.saturating_sub(from))
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

enum Body {
    Lines(Vec<Line>),
    Markdown(Vec<markdown::RichBlock>),
}

struct Line {
    text: String,
    font: AgentFont,
    advances: std::sync::Arc<[f32]>,
}

fn wrap_lines(
    frame: &mut Frame<'_>,
    app: &App,
    text: &str,
    width: f32,
    font: AgentFont,
) -> Vec<Line> {
    text.split('\n')
        .flat_map(|text| {
            wrap_text(text, width.max(4.0), |text| {
                frame.measure_compat(font, app.fonts.ui, text)
            })
            .into_iter()
            .map(|text| Line {
                text: text.to_owned(),
                font,
                advances: std::sync::Arc::default(),
            })
        })
        .collect()
}

fn compact_tool_card(card: &Card) -> bool {
    !card.expanded
        && matches!(
            card.item.kind,
            ItemKind::Command
                | ItemKind::Read
                | ItemKind::Search
                | ItemKind::Test
                | ItemKind::Subagent
                | ItemKind::Compaction
                | ItemKind::FileChange
                | ItemKind::Tool
        )
}

fn card_header_height(kind: ItemKind) -> f32 {
    if matches!(
        kind,
        ItemKind::User | ItemKind::Message | ItemKind::Commentary
    ) {
        0.0
    } else {
        TREE_ROW
    }
}

fn card_pad_x(kind: ItemKind) -> f32 {
    if kind == ItemKind::User {
        USER_MESSAGE_PAD_X
    } else {
        CARD_PAD
    }
}

fn content_top(kind: ItemKind) -> f32 {
    if kind == ItemKind::User {
        USER_MESSAGE_PAD_Y
    } else {
        CONTENT_TOP
    }
}

fn layout_card(frame: &mut Frame<'_>, app: &App, card: &mut Card, width: f32) {
    let pad_x = card_pad_x(card.item.kind);
    let width = if card.item.kind == ItemKind::User {
        let limit = if width < 360.0 {
            width - 12.0
        } else {
            width * 0.85
        };
        let text_width = card
            .item
            .text
            .lines()
            .map(|line| frame.measure_compat(AgentFont::Ui, app.fonts.ui, line))
            .fold(0.0, f32::max);
        (text_width + 2.0 * pad_x)
            .ceil()
            .max(80.0)
            .min(limit.max(4.0))
    } else {
        width
    };
    let layout = card.layout.as_ref();
    let same_geometry = layout.is_some_and(|layout| {
        layout.width == width
            && layout.size == app.fonts.ui
            && std::ptr::eq(layout.palette, app.palette)
    });
    if same_geometry && !card.dirty && layout.is_some_and(|layout| layout.expanded == card.expanded)
    {
        return;
    }
    let content_width = (width - 2.0 * pad_x).max(4.0);
    let compact = compact_tool_card(card);
    let body = if compact {
        Body::Lines(Vec::new())
    } else if matches!(card.item.kind, ItemKind::Message | ItemKind::Commentary) {
        let previous = card
            .layout
            .take()
            .filter(|_| same_geometry)
            .and_then(|layout| match layout.body {
                Body::Markdown(blocks) => Some(blocks),
                Body::Lines(_) => None,
            });
        Body::Markdown(markdown::layout(
            frame,
            app,
            &card.item.text,
            content_width,
            previous.unwrap_or_default(),
        ))
    } else {
        let prose = matches!(
            card.item.kind,
            ItemKind::User | ItemKind::Plan | ItemKind::Error
        );
        let text = if card.item.kind == ItemKind::User || card.expanded {
            card.item.text.as_str()
        } else {
            winc_agent::prefix(&card.item.text, 512)
        };
        let font = if prose {
            AgentFont::Ui
        } else {
            AgentFont::Mono
        };
        let mut lines = wrap_lines(frame, app, text, content_width, font);
        if card.item.kind != ItemKind::User && !card.expanded {
            lines.truncate(2);
        }
        if card.expanded && !card.item.output.is_empty() {
            lines.extend(wrap_lines(
                frame,
                app,
                &card.item.output,
                content_width,
                AgentFont::Mono,
            ));
        }
        for line in &mut lines {
            let chars: Vec<_> = line.text.chars().collect();
            line.advances = frame
                .advances_faux(font, Faux::default(), app.fonts.ui, &chars)
                .into();
        }
        Body::Lines(lines)
    };
    let footer = if card.message_time.is_some() {
        match card.item.kind {
            ItemKind::User => MESSAGE_FOOTER + 2.0 * SIDEBAR_LIST_GAP,
            ItemKind::Message => MESSAGE_FOOTER + SIDEBAR_LIST_GAP,
            _ => 0.0,
        }
    } else {
        0.0
    };
    card.height = card_header_height(card.item.kind)
        + footer
        + if compact {
            BUTTON_GAP
        } else if card.item.kind == ItemKind::User {
            2.0 * USER_MESSAGE_PAD_Y + CARD_GAP
        } else {
            CONTENT_TOP + SIDEBAR_LIST_GAP + CARD_GAP
        }
        + match &body {
            Body::Lines(lines) => lines.len() as f32 * ROW,
            Body::Markdown(blocks) => blocks.last().map_or(0.0, markdown::RichBlock::bottom),
        };
    card.dirty = false;
    card.layout = Some(CardLayout {
        width,
        size: app.fonts.ui,
        palette: app.palette,
        expanded: card.expanded,
        body,
    });
}

struct SelectionPaint {
    hits: Vec<TextHit>,
    selection: Option<TextSelection>,
    card: usize,
    ranges: Option<TextSectionRanges>,
}

struct TextSectionRanges {
    card: usize,
    section: usize,
    words: std::sync::Arc<[(usize, usize)]>,
    paragraphs: std::sync::Arc<[(usize, usize)]>,
    section_len: usize,
}

impl SelectionPaint {
    #[allow(clippy::too_many_arguments)]
    fn run(
        &mut self,
        frame: &mut Frame<'_>,
        app: &App,
        section: usize,
        offset: usize,
        x: f32,
        rect: Rect,
        clip: Rect,
        advances: std::sync::Arc<[f32]>,
        text: &str,
        section_len: usize,
    ) {
        let width = advances.iter().sum();
        let rect = Rect::new(x, rect.y, width, rect.h);
        let hit = rect.intersect(clip);
        if hit.w <= 0.0 || hit.h <= 0.0 {
            return;
        }
        if let Some(selection) = self.selection.filter(|s| s.card == self.card) {
            let (first, last) = selection.ordered();
            if (first.section..=last.section).contains(&section) {
                let from = if section == first.section {
                    first.offset.saturating_sub(offset)
                } else {
                    0
                };
                let to = if section == last.section {
                    last.offset.saturating_sub(offset)
                } else {
                    advances.len()
                };
                let from = from.min(advances.len());
                let to = to.min(advances.len());
                if from < to {
                    let left = x + advances[..from].iter().sum::<f32>();
                    let width = advances[from..to].iter().sum();
                    frame.rect_clipped_compat(
                        Rect::new(left, rect.y, width, rect.h),
                        app.palette.selection,
                        0.0,
                        clip,
                    );
                }
            }
        }
        let (words, paragraphs, section_len) = match self
            .ranges
            .as_ref()
            .filter(|ranges| ranges.card == self.card && ranges.section == section)
        {
            Some(ranges) => (
                ranges.words.clone(),
                ranges.paragraphs.clone(),
                ranges.section_len,
            ),
            None => {
                let words: std::sync::Arc<[(usize, usize)]> = word_ranges(text).into();
                let paragraphs: std::sync::Arc<[(usize, usize)]> = paragraph_ranges(text).into();
                self.ranges = Some(TextSectionRanges {
                    card: self.card,
                    section,
                    words: words.clone(),
                    paragraphs: paragraphs.clone(),
                    section_len,
                });
                (words, paragraphs, section_len)
            }
        };
        self.hits.push(TextHit {
            card: self.card,
            point: TextPoint { section, offset },
            rect: hit,
            x,
            advances,
            words,
            paragraphs,
            section_len,
        });
    }
}

fn word_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut start = 0;
    let mut previous = None;
    for (offset, ch) in text.chars().enumerate() {
        let class = if ch.is_whitespace() {
            0
        } else if ch.is_alphanumeric() || ch == '_' {
            1
        } else {
            2
        };
        if previous.is_some_and(|previous| previous != class) {
            ranges.push((start, offset));
            start = offset;
        }
        previous = Some(class);
    }
    if previous.is_some() {
        ranges.push((start, text.chars().count()));
    }
    ranges
}

fn paragraph_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut start = 0;
    for (offset, ch) in text.chars().enumerate() {
        if ch == '\n' {
            if start < offset {
                ranges.push((start, offset));
            }
            start = offset + 1;
        }
    }
    let end = text.trim_end_matches(['\r', '\n']).chars().count();
    if start < end {
        ranges.push((start, end));
    }
    ranges
}

fn paint_lines(frame: &mut Frame<'_>, app: &App, lines: &[Line], x: f32, top: f32, clip: Rect) {
    let first = ((clip.y - top) / ROW).floor().max(0.0) as usize;
    for (i, line) in lines.iter().enumerate().skip(first) {
        let y = top + i as f32 * ROW;
        if y >= clip.bottom() {
            break;
        }
        let rect = Rect::new(x, y, (clip.right() - x - 5.0).max(0.0), ROW);
        let color = app.palette.text;
        if matches!(line.font, AgentFont::Mono) {
            frame.rect_clipped_compat(rect, app.palette.editor_bg, 0.0, clip);
        }
        frame.text_compat(
            line.font,
            app.fonts.ui,
            x,
            ui_baseline(app, rect, app.fonts.ui),
            &line.text,
            color,
            clip,
        );
    }
}

struct Actions<'app, 'frame, 'target> {
    app: &'app App,
    frame: &'frame mut Frame<'target>,
    hits: &'frame mut Vec<(Rect, Hit)>,
}

impl Actions<'_, '_, '_> {
    fn button(&mut self, area: Rect, label: &str, hit: Hit, emphasized: bool, enabled: bool) {
        if area.w <= 0.0 || area.h <= 0.0 {
            return;
        }
        let left = matches!(
            hit,
            Hit::Expand(_)
                | Hit::ToggleProcess(_)
                | Hit::Open(_, false)
                | Hit::OpenUrl(_)
                | Hit::ChooseSession(_)
                | Hit::ChooseModel(_)
                | Hit::ChooseEffort(_)
                | Hit::Complete(_)
        );
        let p = self.app.palette;
        let (x, y) = self.app.mouse();
        let hovered = enabled && area.contains(x, y);
        if emphasized && !left
            || matches!(
                hit,
                Hit::Decide(..) | Hit::ElicitSubmit | Hit::ElicitDecline | Hit::ElicitCancel
            )
        {
            let role = if emphasized {
                ButtonRole::Primary
            } else {
                ButtonRole::Normal
            };
            let label = ellipsize(
                self.frame,
                label,
                self.app.fonts.ui,
                (area.w - 2.0 * SIDEBAR_LIST_GAP).max(0.0),
            );
            draw_action_button(self.app, self.frame, area, &label, role, enabled, hovered);
        } else {
            draw_button(self.frame, p, area, area, hovered, emphasized);
            let text = area.inset(SIDEBAR_LIST_GAP, 0.0);
            let label = ellipsize(self.frame, label, self.app.fonts.ui_small, text.w);
            let at = if left {
                text.x
            } else {
                let width =
                    self.frame
                        .measure_compat(AgentFont::Ui, self.app.fonts.ui_small, &label);
                (center(area).0 - width / 2.0).round()
            };
            let color = if enabled { p.text } else { p.text_dim };
            ui_text_small(self.frame, self.app, at, area, &label, color, text);
        }
        if enabled {
            self.hits.push((area, hit));
        }
    }
}

pub(super) fn tooltip(app: &App) -> Option<(Rect, String)> {
    if !app.cursor_inside() {
        return None;
    }
    let panel = app.agent.as_deref()?;
    if !panel.shown {
        return None;
    }
    let (x, y) = app.mouse();
    std::iter::once(panel)
        .chain(app.agent_peer.as_deref().filter(|_| app.agent_split))
        .find_map(|panel| {
            panel.hits.iter().find_map(|(rect, hit)| {
                if !rect.contains(x, y) {
                    return None;
                }
                let label = match hit {
                    Hit::Maximize if panel.maximized => t!("agent-restore-panel"),
                    Hit::Maximize => t!("agent-maximize-panel"),
                    Hit::Split => t!("agent-split"),
                    Hit::Close => t!("agent-close-sidebar"),
                    Hit::New => t!("agent-new"),
                    Hit::Show(Tab::History) => t!("agent-history"),
                    Hit::Retry => t!("agent-reconnect"),
                    Hit::SwitchProject => t!("agent-switch-project"),
                    Hit::ToggleWorktrees => t!("agent-worktree-tooltip"),
                    Hit::Compact => t!("agent-compact-tooltip"),
                    Hit::RevertAll | Hit::RevertFile(_) => t!("agent-revert-tooltip"),
                    Hit::ForkSession(_) => t!("agent-fork-tooltip"),
                    Hit::StartRenameSession(_) => t!("agent-rename-tooltip"),
                    Hit::ArchiveSession(_) => t!("agent-archive-tooltip"),
                    _ => return None,
                };
                Some((*rect, label.to_owned()))
            })
        })
}
