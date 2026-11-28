//! Window-owned state and event handling for the native Codex panel.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::{Duration, Instant};

mod actions;
mod attachments;
mod composer;
mod editor;
mod events;
mod management;
mod revert;
mod scrollbar;
mod sessions;
mod stream;
#[cfg(test)]
mod tests;
pub(crate) use editor::Link;
pub(crate) use revert::TurnCheckpoint;
use sessions::Catalog;
pub(crate) use sessions::Tab;

use winc_agent::{
    AgentProvider, Approval, ApprovalDecision, Backend, Command, DeltaKind, Elicitation,
    ElicitationFieldKind, ElicitationResponse, ElicitationValue, Event, Failure, Item, ItemKind,
    LineChanges, ModeOption, PermissionMode, Session, SlashCommand, SubmitError, TurnKey,
    TurnStatus,
};
use winc_i18n::t;

use super::*;

const MIN_WIDTH: f32 = 240.0;
const MAX_CARDS: usize = 10_000;
const MAX_TRANSCRIPT_BYTES: usize = 8 * 1024 * 1024;
const ESTIMATED_HEIGHT: f32 = 52.0;
const MAX_BODY: usize = winc_agent::MAX_PROMPT;
const MAX_OUTPUT: usize = 24 * 1024;

pub(crate) const PROCESS_ROW: f32 = 28.0;
const PROCESS_COLLAPSE: Duration = Duration::from_millis(300);

#[derive(Clone, Copy)]
pub(crate) struct ProcessSummary {
    pub(crate) tools: usize,
    pub(crate) expanded: bool,
}

pub(crate) struct Card {
    pub(crate) turn: TurnKey,
    pub(crate) item: Item,
    pub(crate) done: bool,
    pub(crate) message_time: Option<(i32, i32)>,
    pub(crate) expanded: bool,
    pub(crate) height: f32,
    pub(crate) process_summary: Option<ProcessSummary>,
    pub(crate) process_hidden: bool,
    pub(crate) process_share: f32,
    process_collapse: Option<super::animation::Clock>,
    process_expanded: Option<bool>,
    turn_finished: bool,
    pub(crate) turn_elapsed: Option<Duration>,
    pub(crate) dirty: bool,
    pub(crate) layout: Option<crate::view::agent::CardLayout>,
}

impl Card {
    fn new(turn: TurnKey, item: Item, done: bool) -> Self {
        Self {
            turn,
            item,
            done,
            message_time: None,
            expanded: false,
            height: ESTIMATED_HEIGHT,
            process_summary: None,
            process_hidden: false,
            process_share: 1.0,
            process_collapse: None,
            process_expanded: None,
            turn_finished: false,
            turn_elapsed: None,
            dirty: true,
            layout: None,
        }
    }

    fn is_process(&self) -> bool {
        !matches!(
            self.item.kind,
            ItemKind::User | ItemKind::Message | ItemKind::Compaction | ItemKind::Error
        )
    }

    pub(crate) fn display_height(&self) -> f32 {
        let summary = if self.process_summary.is_some() {
            PROCESS_ROW
        } else {
            0.0
        };
        summary
            + if self.process_hidden {
                0.0
            } else {
                self.height * self.process_share
            }
    }
}

pub(crate) struct DraftImage {
    png: std::sync::Arc<[u8]>,
    pub(crate) preview: winc_preview::image::Pixels,
}

struct Submission {
    queued: bool,
    id: u64,
    steer: bool,
    text: String,
    attachments: Vec<std::rc::Rc<editor::Attachment>>,
    images: Vec<std::rc::Rc<DraftImage>>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct TextPoint {
    pub(crate) section: usize,
    pub(crate) offset: usize,
}

pub(crate) struct TextHit {
    pub(crate) card: usize,
    pub(crate) point: TextPoint,
    pub(crate) rect: Rect,
    pub(crate) x: f32,
    pub(crate) advances: std::sync::Arc<[f32]>,
    pub(crate) words: std::sync::Arc<[(usize, usize)]>,
    pub(crate) paragraphs: std::sync::Arc<[(usize, usize)]>,
    pub(crate) section_len: usize,
}

impl TextHit {
    fn position(&self, x: f32) -> TextPoint {
        let mut edge = self.x;
        let mut offset = self.point.offset;
        for width in self.advances.iter().copied() {
            if x < edge + width * 0.5 {
                break;
            }
            edge += width;
            offset += 1;
        }
        TextPoint {
            offset,
            ..self.point
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct TextSelection {
    pub(crate) card: usize,
    pub(crate) anchor: TextPoint,
    pub(crate) head: TextPoint,
}

impl TextSelection {
    pub(crate) fn ordered(self) -> (TextPoint, TextPoint) {
        (self.anchor.min(self.head), self.anchor.max(self.head))
    }
}

fn expanded_text_selection(
    point: TextPoint,
    clicks: u8,
    words: &[(usize, usize)],
    paragraphs: &[(usize, usize)],
    section_len: usize,
) -> (TextPoint, TextPoint) {
    let bounds = match clicks {
        2 => words
            .iter()
            .copied()
            .find(|&(start, end)| start <= point.offset && point.offset < end)
            .or_else(|| {
                point
                    .offset
                    .checked_sub(1)
                    .and_then(|at| {
                        words
                            .iter()
                            .copied()
                            .find(|&(start, end)| start <= at && at < end)
                    })
            }),
        3 => paragraphs
            .iter()
            .copied()
            .find(|&(start, end)| start <= point.offset && point.offset < end)
            .or(Some((0, section_len))),
        _ => None,
    };
    let Some((start, end)) = bounds else {
        return (point, point);
    };
    (
        TextPoint {
            offset: start,
            ..point
        },
        TextPoint {
            offset: end,
            ..point
        },
    )
}

struct BufferedDelta {
    turn: TurnKey,
    id: String,
    kind: DeltaKind,
    text: String,
    offset: usize,
}

impl BufferedDelta {
    fn remaining(&self) -> &str {
        &self.text[self.offset..]
    }

    fn remaining_len(&self) -> usize {
        self.text.len().saturating_sub(self.offset)
    }
}

pub(crate) struct Transcript {
    pub(crate) cards: VecDeque<Card>,
    indices: HashMap<(TurnKey, String), usize>,
    bytes: usize,
    pub(crate) first: usize,
    pub(crate) anchor: Option<(usize, f32)>,
    pub(crate) follow_pos: Option<(usize, f32)>,
    pub(crate) follow_layout: Option<(f32, f32)>,
    pub(crate) follow_last_tick: Option<Instant>,
    pub(crate) follow_smooth: bool,
    pub(crate) follow_animating: bool,
    pub(crate) unread: bool,
    pub(crate) laid: std::ops::Range<usize>,
    process_animating: bool,
    stream_queue: VecDeque<BufferedDelta>,
    stream_bytes: usize,
    stream_last_tick: Option<Instant>,
    stream_budget: f32,
    stream_hold: Option<stream::HoldState>,
}

impl Default for Transcript {
    fn default() -> Self {
        Self {
            cards: VecDeque::new(),
            indices: HashMap::new(),
            bytes: 0,
            first: MAX_CARDS,
            anchor: None,
            follow_pos: None,
            follow_layout: None,
            follow_last_tick: None,
            follow_smooth: false,
            follow_animating: false,
            unread: false,
            laid: 0..0,
            process_animating: false,
            stream_queue: VecDeque::new(),
            stream_bytes: 0,
            stream_last_tick: None,
            stream_budget: 0.0,
            stream_hold: None,
        }
    }
}

impl Transcript {
    pub(crate) fn layout_processes(&mut self, expanded_by_default: bool, animate: bool) {
        self.process_animating = false;
        let mut first = 0;
        while first < self.cards.len() {
            let turn = self.cards[first].turn.clone();
            let turn = &turn;
            // ACP agents send progress notes as ordinary messages. A message that is
            // followed by tools or a plan in the same turn is an intermediate note, not
            // the final reply, so treat it as commentary and fold it with the process.
            let turn_end = first
                + self
                    .cards
                    .iter()
                    .skip(first)
                    .take_while(|card| card.turn == *turn)
                    .count();
            if let Some(last_process) = (first..turn_end)
                .rev()
                .find(|&index| self.cards[index].is_process())
            {
                for card in self.cards.range_mut(first..last_process) {
                    if card.item.kind == ItemKind::Message {
                        card.item.kind = ItemKind::Commentary;
                        card.dirty = true;
                    }
                }
            }
            let mut end = first;
            let mut leader = None;
            let mut tools = 0;
            while end < self.cards.len() && self.cards[end].turn == *turn {
                let card = &self.cards[end];
                if card.is_process() {
                    leader.get_or_insert(end);
                    tools += usize::from(!matches!(
                        card.item.kind,
                        ItemKind::Commentary | ItemKind::Plan
                    ));
                }
                end += 1;
            }
            let expanded = leader.is_some_and(|index| {
                let lead = &self.cards[index];
                lead.process_expanded
                    .unwrap_or(expanded_by_default && !lead.turn_finished)
            });
            let share = leader.map_or(1.0, |index| {
                let lead = &mut self.cards[index];
                if expanded || !animate {
                    lead.process_collapse = None;
                    return f32::from(expanded);
                }
                if lead.turn_finished
                    && lead.process_expanded.is_none()
                    && lead
                        .process_summary
                        .is_some_and(|previous| previous.expanded)
                {
                    lead.process_collapse = Some(super::animation::Clock::new(PROCESS_COLLAPSE));
                }
                let share = lead.process_collapse.map_or(0.0, |clock| clock.fade_out());
                if share <= 0.0 {
                    lead.process_collapse = None;
                }
                share
            });
            self.process_animating |= !expanded && share > 0.0 && leader.is_some();
            for index in first..end {
                let card = &mut self.cards[index];
                card.process_share = if card.is_process() { share } else { 1.0 };
                card.process_hidden = card.process_share <= 0.0;
                card.process_summary =
                    (Some(index) == leader).then_some(ProcessSummary { tools, expanded });
            }
            first = end;
        }
    }

    fn pop_front(&mut self) -> Option<Card> {
        let card = self.cards.pop_front()?;
        self.first += 1;
        self.bytes -= card.item.text.len() + card.item.output.len();
        self.indices
            .remove(&(card.turn.clone(), card.item.id.clone()));
        Some(card)
    }

    fn clear(&mut self) {
        self.first += self.cards.len() + MAX_CARDS;
        self.cards.clear();
        self.indices.clear();
        self.bytes = 0;
        self.anchor = None;
        self.reset_follow_state();
        self.unread = false;
        self.laid = 0..0;
        self.process_animating = false;
        self.stream_queue.clear();
        self.stream_bytes = 0;
        self.stream_last_tick = None;
        self.stream_budget = 0.0;
        self.stream_hold = None;
    }

    pub(crate) fn reset_follow_state(&mut self) {
        self.follow_pos = None;
        self.follow_last_tick = None;
        self.follow_smooth = false;
        self.follow_animating = false;
    }

    pub(crate) fn arm_smooth_follow(&mut self) {
        if self.anchor.is_none() {
            self.follow_smooth = true;
        }
    }

    pub(crate) fn has_stream_pending(&self) -> bool {
        !self.stream_queue.is_empty()
    }

    fn has_buffered_message(&self, turn: &TurnKey) -> bool {
        self.stream_queue.iter().any(|entry| {
            &entry.turn == turn
                && match entry.kind {
                    DeltaKind::Message => !entry.remaining().trim().is_empty(),
                    DeltaKind::Commentary | DeltaKind::Plan | DeltaKind::Output => true,
                }
        })
    }

    fn full_card_text(&self, card: &Card) -> String {
        let mut text = card.item.text.clone();
        for entry in &self.stream_queue {
            if entry.turn == card.turn
                && entry.id == card.item.id
                && matches!(
                    entry.kind,
                    DeltaKind::Message | DeltaKind::Commentary | DeltaKind::Plan
                )
            {
                append(&mut text, entry.remaining(), MAX_BODY);
            }
        }
        text
    }

    fn apply_delta(
        &mut self,
        turn: TurnKey,
        id: String,
        kind: DeltaKind,
        text: &str,
        finished: bool,
    ) {
        if text.is_empty() {
            return;
        }
        let item_kind = match kind {
            DeltaKind::Message => ItemKind::Message,
            DeltaKind::Commentary => ItemKind::Commentary,
            DeltaKind::Plan => ItemKind::Plan,
            DeltaKind::Output => ItemKind::Tool,
        };
        self.update(turn, id, item_kind, |card| {
            if finished {
                card.done = true;
                card.turn_finished = true;
            }
            match kind {
                DeltaKind::Message | DeltaKind::Commentary | DeltaKind::Plan => {
                    let before = card.item.text.len();
                    append(&mut card.item.text, text, MAX_BODY);
                    card.dirty |= card.item.text.len() != before;
                }
                DeltaKind::Output => {
                    let before = card.item.output.len();
                    append(&mut card.item.output, text, MAX_OUTPUT);
                    card.dirty |= card.expanded && card.item.output.len() != before;
                }
            }
        });
    }

    fn enqueue_delta(&mut self, turn: TurnKey, id: String, kind: DeltaKind, text: String) {
        if text.is_empty() {
            return;
        }
        let card_len = self
            .indices
            .get(&(turn.clone(), id.clone()))
            .and_then(|&ordinal| self.cards.get(ordinal.saturating_sub(self.first)))
            .map_or(0, |card| card.item.text.len());
        let queued_for_card: usize = self
            .stream_queue
            .iter()
            .filter(|entry| entry.turn == turn && entry.id == id && entry.kind == kind)
            .map(BufferedDelta::remaining_len)
            .sum();
        let allowed = MAX_BODY.saturating_sub(card_len.saturating_add(queued_for_card));
        let slice = winc_agent::prefix(&text, allowed);
        if slice.is_empty() {
            return;
        }
        let added = slice.len();
        if let Some(back) = self
            .stream_queue
            .back_mut()
            .filter(|entry| entry.turn == turn && entry.id == id && entry.kind == kind)
        {
            back.text.push_str(slice);
        } else {
            self.stream_queue.push_back(BufferedDelta {
                turn,
                id,
                kind,
                text: slice.to_owned(),
                offset: 0,
            });
        }
        self.stream_bytes = self.stream_bytes.saturating_add(added);
        while self.stream_bytes > MAX_TRANSCRIPT_BYTES {
            let Some(front) = self.stream_queue.pop_front() else {
                self.stream_bytes = 0;
                break;
            };
            let rest = &front.text[front.offset..];
            self.stream_bytes = self.stream_bytes.saturating_sub(rest.len());
            self.apply_delta(front.turn, front.id, front.kind, rest, false);
        }
    }

    fn stream_backlog_cols(&self) -> f32 {
        let mut cols = 0.0;
        for entry in &self.stream_queue {
            for ch in entry.remaining().chars() {
                cols += stream::char_columns(ch);
                if cols >= 8_000.0 {
                    return cols;
                }
            }
        }
        cols
    }

    fn advance_stream(&mut self, now: Instant, finished_turn: Option<&TurnKey>) -> bool {
        if self.stream_queue.is_empty() {
            self.stream_last_tick = None;
            self.stream_budget = 0.0;
            self.stream_hold = None;
            return false;
        }
        let dt = self.stream_last_tick.map_or(1.0 / 60.0, |prev| {
            now.saturating_duration_since(prev)
                .as_secs_f32()
                .clamp(0.0, 0.05)
        });
        self.stream_last_tick = Some(now);
        let backlog = self.stream_backlog_cols();
        let extra = (backlog - stream::STREAM_RAMP_THRESHOLD).max(0.0) * stream::STREAM_RAMP_GAIN;
        let rate = (stream::STREAM_BASE_COLS_PER_SEC + extra).clamp(
            stream::STREAM_BASE_COLS_PER_SEC,
            stream::STREAM_MAX_COLS_PER_SEC,
        );
        self.stream_budget = (self.stream_budget + rate * dt).min(rate * 0.1);
        let mut released = false;
        while self.stream_budget >= 1.0 {
            let queue_len = self.stream_queue.len();
            let Some((turn, id, kind, rest_len)) = self.stream_queue.front().map(|front| {
                (
                    front.turn.clone(),
                    front.id.clone(),
                    front.kind,
                    front.remaining_len(),
                )
            }) else {
                break;
            };
            if rest_len == 0 {
                self.stream_queue.pop_front();
                self.stream_hold = None;
                continue;
            }
            let is_finished = finished_turn == Some(&turn);
            let allow_wait = !is_finished && queue_len == 1;
            let ctx = if matches!(
                kind,
                DeltaKind::Message | DeltaKind::Commentary | DeltaKind::Plan
            ) {
                let revealed = self
                    .indices
                    .get(&(turn.clone(), id.clone()))
                    .and_then(|&ordinal| self.cards.get(ordinal.saturating_sub(self.first)))
                    .map(|card| card.item.text.as_str())
                    .unwrap_or_default();
                stream::LineContext::from_revealed(revealed)
            } else {
                stream::LineContext::plain_text()
            };
            let can_hold =
                stream::HoldState::can_hold(&mut self.stream_hold, now, rest_len, allow_wait);
            let plan = {
                let front = self.stream_queue.front().expect("checked non-empty front");
                stream::plan_chunk(front.remaining(), &ctx, self.stream_budget, can_hold)
            };
            match plan {
                stream::ChunkPlan::Hold => {
                    stream::HoldState::mark_held(&mut self.stream_hold, now, rest_len);
                    break;
                }
                stream::ChunkPlan::Release { bytes, cost } => {
                    if bytes == 0 {
                        break;
                    }
                    let chunk = {
                        let front = self
                            .stream_queue
                            .front_mut()
                            .expect("checked non-empty front");
                        let chunk = front.remaining()[..bytes].to_owned();
                        front.offset += bytes;
                        if front.offset >= front.text.len() {
                            self.stream_queue.pop_front();
                        }
                        chunk
                    };
                    stream::HoldState::on_release(&mut self.stream_hold, bytes, &chunk);
                    self.stream_bytes = self.stream_bytes.saturating_sub(bytes);
                    self.stream_budget -= cost;
                    self.apply_delta(turn, id, kind, &chunk, is_finished);
                    released = true;
                }
            }
        }
        if released {
            self.arm_smooth_follow();
        }
        if self.stream_queue.is_empty() {
            self.stream_last_tick = None;
            self.stream_budget = 0.0;
            self.stream_hold = None;
        }
        released
    }

    fn flush_stream(&mut self, finished_turn: Option<&TurnKey>) -> bool {
        if self.stream_queue.is_empty() {
            self.stream_last_tick = None;
            self.stream_budget = 0.0;
            self.stream_hold = None;
            return false;
        }
        while let Some(front) = self.stream_queue.pop_front() {
            let rest = front.remaining();
            let is_finished = finished_turn == Some(&front.turn);
            self.apply_delta(
                front.turn.clone(),
                front.id.clone(),
                front.kind,
                rest,
                is_finished,
            );
        }
        self.stream_bytes = 0;
        self.stream_last_tick = None;
        self.stream_budget = 0.0;
        self.stream_hold = None;
        true
    }

    fn flush_stream_matching(
        &mut self,
        mut predicate: impl FnMut(&BufferedDelta) -> bool,
        finished_turn: Option<&TurnKey>,
    ) {
        if self.stream_queue.is_empty() {
            return;
        }
        let mut flushed_any = false;
        let mut kept = VecDeque::with_capacity(self.stream_queue.len());
        while let Some(entry) = self.stream_queue.pop_front() {
            if predicate(&entry) {
                flushed_any = true;
                let rest = entry.remaining();
                self.stream_bytes = self.stream_bytes.saturating_sub(rest.len());
                let is_finished = finished_turn == Some(&entry.turn);
                self.apply_delta(
                    entry.turn.clone(),
                    entry.id.clone(),
                    entry.kind,
                    rest,
                    is_finished,
                );
            } else {
                kept.push_back(entry);
            }
        }
        self.stream_queue = kept;
        if flushed_any || self.stream_queue.is_empty() {
            self.stream_hold = None;
        }
        if self.stream_queue.is_empty() {
            self.stream_last_tick = None;
            self.stream_budget = 0.0;
        }
    }

    fn reconcile_buffered_item(&mut self, turn: &TurnKey, item: &mut Item) -> bool {
        if !matches!(
            item.kind,
            ItemKind::Message | ItemKind::Commentary | ItemKind::Plan
        ) {
            return false;
        }
        let has_buffered = self
            .stream_queue
            .iter()
            .any(|entry| entry.turn == *turn && entry.id == item.id);
        if !has_buffered {
            return false;
        }
        if item.text.is_empty() {
            return true;
        }
        let revealed = self
            .indices
            .get(&(turn.clone(), item.id.clone()))
            .and_then(|&ordinal| self.cards.get(ordinal.saturating_sub(self.first)))
            .map(|card| card.item.text.as_str())
            .unwrap_or_default();
        self.stream_hold = None;
        if let Some(suffix) = item.text.strip_prefix(revealed) {
            let kind = match item.kind {
                ItemKind::Commentary => DeltaKind::Commentary,
                ItemKind::Plan => DeltaKind::Plan,
                _ => DeltaKind::Message,
            };
            let suffix = suffix.to_owned();
            let mut kept = VecDeque::with_capacity(self.stream_queue.len());
            while let Some(entry) = self.stream_queue.pop_front() {
                if entry.turn == *turn && entry.id == item.id {
                    self.stream_bytes = self.stream_bytes.saturating_sub(entry.remaining_len());
                } else {
                    kept.push_back(entry);
                }
            }
            self.stream_queue = kept;
            if !suffix.is_empty() {
                self.enqueue_delta(turn.clone(), item.id.clone(), kind, suffix);
            }
            item.text.clear();
            true
        } else {
            let mut kept = VecDeque::with_capacity(self.stream_queue.len());
            while let Some(entry) = self.stream_queue.pop_front() {
                if entry.turn == *turn && entry.id == item.id {
                    self.stream_bytes = self.stream_bytes.saturating_sub(entry.remaining_len());
                } else {
                    kept.push_back(entry);
                }
            }
            self.stream_queue = kept;
            false
        }
    }

    fn push(&mut self, card: Card) {
        if self.cards.len() == MAX_CARDS {
            self.pop_front();
        }
        self.bytes += card.item.text.len() + card.item.output.len();
        self.indices.insert(
            (card.turn.clone(), card.item.id.clone()),
            self.first + self.cards.len(),
        );
        self.cards.push_back(card);
    }

    fn prepend(&mut self, turns: Vec<winc_agent::Turn>) -> bool {
        for turn in turns.into_iter().rev() {
            for item in turn.items.into_iter().rev() {
                let key = (turn.key.clone(), item.id.clone());
                if self.indices.contains_key(&key) {
                    continue;
                }
                let bytes = item.text.len() + item.output.len();
                if self.cards.len() >= MAX_CARDS || self.bytes + bytes > MAX_TRANSCRIPT_BYTES {
                    return false;
                }
                self.first -= 1;
                self.bytes += bytes;
                self.indices.insert(key, self.first);
                let mut card =
                    Card::new(turn.key.clone(), item, turn.status != TurnStatus::Running);
                card.turn_finished = turn.status != TurnStatus::Running;
                self.cards.push_front(card);
            }
        }
        true
    }

    fn update(
        &mut self,
        turn: TurnKey,
        id: String,
        kind: ItemKind,
        update: impl FnOnce(&mut Card),
    ) {
        let key = (turn, id);
        let ordinal = match self.indices.get(&key) {
            Some(&ordinal) => ordinal,
            None => {
                self.unread |= self.anchor.is_some();
                self.push(Card::new(
                    key.0,
                    Item {
                        id: key.1,
                        kind,
                        text: String::new(),
                        output: String::new(),
                        status: String::new(),
                        files: Vec::new(),
                        file_stats: Vec::new(),
                    },
                    false,
                ));
                self.first + self.cards.len() - 1
            }
        };
        let card = &mut self.cards[ordinal - self.first];
        if card.message_time.is_none() && matches!(kind, ItemKind::User | ItemKind::Message) {
            let (_, _, _, hour, minute, _) = crate::system::local_time();
            card.message_time = Some((hour, minute));
            card.dirty = true;
        }
        self.bytes -= card.item.text.len() + card.item.output.len();
        update(card);
        self.bytes += card.item.text.len() + card.item.output.len();
    }

    fn card_mut(&mut self, ordinal: usize) -> Option<&mut Card> {
        self.cards.get_mut(ordinal.checked_sub(self.first)?)
    }

    pub(crate) fn scroll(&mut self, pixels: f32, viewport: f32) {
        let Some(last) = self.cards.len().checked_sub(1) else {
            return;
        };
        let (bottom, bottom_offset) = self.bottom(viewport);
        let (mut row, mut offset) = self
            .anchor
            .or(self.follow_pos)
            .map_or((bottom, bottom_offset), |(row, offset)| {
                (row.saturating_sub(self.first).min(last), offset)
            });
        offset += pixels;
        while offset < 0.0 && row > 0 {
            row -= 1;
            offset += self.cards[row].display_height();
        }
        while row < last && offset >= self.cards[row].display_height() {
            offset -= self.cards[row].display_height();
            row += 1;
        }
        if (bottom == 0 && bottom_offset == 0.0)
            || pixels > 0.0 && (row > bottom || (row == bottom && offset >= bottom_offset - 1.0))
        {
            self.follow();
        } else {
            self.reset_follow_state();
            self.flush_stream(None);
            self.anchor = Some((self.first + row, offset.max(0.0)));
        }
    }

    pub(crate) fn bottom(&self, viewport: f32) -> (usize, f32) {
        let mut remaining = viewport;
        for (i, card) in self.cards.iter().enumerate().rev() {
            remaining -= card.display_height();
            if remaining <= 0.0 {
                return (i, -remaining);
            }
        }
        (0, 0.0)
    }

    pub(crate) fn follow(&mut self) {
        self.anchor = None;
        self.unread = false;
        self.reset_follow_state();
        self.flush_stream(None);
    }
}

enum TurnTiming {
    Running(Instant),
    Finished(Duration),
}

#[derive(Clone)]
pub(crate) struct QueuedMessage {
    pub(crate) text: String,
    attachments: Vec<std::rc::Rc<editor::Attachment>>,
    images: Vec<std::rc::Rc<DraftImage>>,
}

#[derive(Default)]
struct PendingRestore {
    mode: Option<String>,
    awaiting_mode: Option<String>,
    mode_request: Option<u64>,
    model: Option<String>,
    effort: Option<String>,
    awaiting_model: Option<String>,
    model_request: Option<u64>,
    awaiting_effort: Option<String>,
    effort_request: Option<u64>,
    send_after_restore: bool,
}

impl PendingRestore {
    fn has_pending_work(&self) -> bool {
        self.mode.is_some()
            || self.model.is_some()
            || self.awaiting_model.is_some()
            || self.effort.is_some()
    }
}

#[derive(Clone, Copy)]
struct Opening {
    request: u64,
    send: bool,
    is_new: bool,
}

struct WorkspacePrompt {
    scroll: usize,
}

struct Conversation {
    queue: VecDeque<QueuedMessage>,
    editing: Option<(usize, QueuedMessage)>,
    session: Session,
    transcript: Transcript,
    running: Option<TurnKey>,
    timing: Option<TurnTiming>,
    send_request: Option<Submission>,
    stop_request: Option<u64>,
    status: Option<TurnStatus>,
    tokens: (u64, u64, Option<u64>),
    draft: TextField,
    attachments: Vec<std::rc::Rc<editor::Attachment>>,
    images: Vec<std::rc::Rc<DraftImage>>,
    plan_mode: bool,
    model: Option<String>,
    effort: Option<String>,
    loaded: bool,
    older_cursor: Option<String>,
    older_request: Option<u64>,
    finished: Option<TurnKey>,
    changes: BTreeMap<PathBuf, editor::Change>,
    change_turn: Option<TurnKey>,
    turn_changes: HashMap<TurnKey, BTreeMap<PathBuf, editor::Change>>,
    turn_change_order: VecDeque<TurnKey>,
    turn_checkpoints: HashMap<TurnKey, TurnCheckpoint>,
    turn_checkpoint_order: VecDeque<TurnKey>,
    compact_request: Option<u64>,
    modes: Vec<ModeOption>,
    mode: Option<String>,
    commands: Vec<SlashCommand>,
    cost: Option<(f64, String)>,
    pending_restore: PendingRestore,
}

impl Conversation {
    fn new(session: Session) -> Self {
        Self {
            session,
            transcript: Transcript::default(),
            queue: VecDeque::new(),
            editing: None,
            running: None,
            timing: None,
            send_request: None,
            stop_request: None,
            status: None,
            tokens: (0, 0, None),
            draft: TextField::multiline(),
            attachments: Vec::new(),
            images: Vec::new(),
            plan_mode: false,
            model: None,
            effort: None,
            loaded: true,
            older_cursor: None,
            older_request: None,
            finished: None,
            changes: BTreeMap::new(),
            change_turn: None,
            turn_changes: HashMap::new(),
            turn_change_order: VecDeque::new(),
            turn_checkpoints: HashMap::new(),
            turn_checkpoint_order: VecDeque::new(),
            compact_request: None,
            modes: Vec::new(),
            mode: None,
            commands: Vec::new(),
            cost: None,
            pending_restore: PendingRestore::default(),
        }
    }

    fn finish_timing(&mut self) {
        if let Some(TurnTiming::Running(start)) = self.timing {
            self.timing = Some(TurnTiming::Finished(start.elapsed()));
        }
    }

    fn flush_stream(&mut self) -> bool {
        self.transcript.flush_stream(self.finished.as_ref())
    }

    fn advance_stream(&mut self, now: Instant) -> bool {
        self.transcript.advance_stream(now, self.finished.as_ref())
    }
}

pub(crate) struct ElicitationDraft {
    pub(crate) request: Elicitation,
    pub(crate) single: Vec<Option<String>>,
    pub(crate) multi: Vec<Vec<String>>,
    pub(crate) bools: Vec<bool>,
    pub(crate) texts: Vec<TextField>,
    pub(crate) focused_field: Option<usize>,
}

impl ElicitationDraft {
    fn new(request: Elicitation) -> Self {
        let mut single = Vec::with_capacity(request.fields.len());
        let mut multi = Vec::with_capacity(request.fields.len());
        let mut bools = Vec::with_capacity(request.fields.len());
        let mut texts = Vec::with_capacity(request.fields.len());
        for field in &request.fields {
            single.push(match &field.kind {
                ElicitationFieldKind::SingleSelect(_) => field.default_text.clone(),
                _ => None,
            });
            multi.push(field.default_values.clone());
            bools.push(field.default_bool.unwrap_or(false));
            let mut input = TextField::default();
            if matches!(
                field.kind,
                ElicitationFieldKind::Text | ElicitationFieldKind::Number { .. }
            ) && let Some(default) = &field.default_text
            {
                input.set_text(default);
            }
            texts.push(input);
        }
        Self {
            request,
            single,
            multi,
            bools,
            texts,
            focused_field: None,
        }
    }

    fn paired_other_index(&self, field_index: usize) -> Option<usize> {
        let name = &self.request.fields.get(field_index)?.name;
        let other = format!("{name}_other");
        self.request.fields.iter().position(|field| {
            field.name == other && matches!(field.kind, ElicitationFieldKind::Text)
        })
    }

    fn paired_select_index(&self, other_index: usize) -> Option<usize> {
        let base = self
            .request
            .fields
            .get(other_index)?
            .name
            .strip_suffix("_other")?;
        self.request.fields.iter().position(|field| {
            field.name == base
                && matches!(
                    field.kind,
                    ElicitationFieldKind::SingleSelect(_) | ElicitationFieldKind::MultiSelect(_)
                )
        })
    }

    pub(crate) fn select_single(&mut self, field_index: usize, value: String) {
        if let Some(slot) = self.single.get_mut(field_index) {
            *slot = Some(value);
            if let Some(other) = self.paired_other_index(field_index) {
                self.texts[other].set_text("");
                if self.focused_field == Some(other) {
                    self.focused_field = None;
                }
            }
        }
    }

    pub(crate) fn toggle_multi(&mut self, field_index: usize, value: String) {
        if let Some(list) = self.multi.get_mut(field_index) {
            if let Some(pos) = list.iter().position(|item| item == &value) {
                list.remove(pos);
            } else {
                list.push(value);
            }
        }
    }

    pub(crate) fn toggle_bool(&mut self, field_index: usize) {
        if let Some(flag) = self.bools.get_mut(field_index) {
            *flag = !*flag;
        }
    }

    pub(crate) fn sync_other_text(&mut self) {
        let Some(index) = self.focused_field else {
            return;
        };
        if !self.texts[index].text().trim().is_empty()
            && let Some(select_idx) = self.paired_select_index(index)
            && matches!(
                self.request.fields[select_idx].kind,
                ElicitationFieldKind::SingleSelect(_)
            )
        {
            self.single[select_idx] = None;
        }
    }

    pub(crate) fn can_submit(&self) -> bool {
        self.build_accept().is_some()
    }

    pub(crate) fn build_accept(&self) -> Option<Vec<(String, ElicitationValue)>> {
        let mut out = Vec::new();
        for (index, field) in self.request.fields.iter().enumerate() {
            let has_other = self
                .paired_other_index(index)
                .is_some_and(|other| !self.texts[other].text().trim().is_empty());
            match &field.kind {
                ElicitationFieldKind::SingleSelect(_) => {
                    if let Some(value) = &self.single[index] {
                        out.push((field.name.clone(), ElicitationValue::String(value.clone())));
                    } else if field.required && !has_other {
                        return None;
                    }
                }
                ElicitationFieldKind::MultiSelect(_) => {
                    if !self.multi[index].is_empty() {
                        out.push((
                            field.name.clone(),
                            ElicitationValue::Strings(self.multi[index].clone()),
                        ));
                    } else if field.required && !has_other {
                        return None;
                    }
                }
                ElicitationFieldKind::Boolean => {
                    out.push((
                        field.name.clone(),
                        ElicitationValue::Bool(self.bools[index]),
                    ));
                }
                ElicitationFieldKind::Text => {
                    let text = self.texts[index].text().trim();
                    if !text.is_empty() {
                        out.push((
                            field.name.clone(),
                            ElicitationValue::String(text.to_owned()),
                        ));
                    } else if field.required {
                        return None;
                    }
                }
                ElicitationFieldKind::Number { integer } => {
                    let text = self.texts[index].text().trim();
                    if text.is_empty() {
                        if field.required {
                            return None;
                        }
                    } else if *integer {
                        let parsed = text.parse::<i64>().ok()?;
                        out.push((field.name.clone(), ElicitationValue::Integer(parsed)));
                    } else {
                        let parsed = text.parse::<f64>().ok().filter(|n| n.is_finite())?;
                        out.push((field.name.clone(), ElicitationValue::Number(parsed)));
                    }
                }
            }
        }
        Some(out)
    }
}

#[derive(Clone)]
pub(crate) enum Hit {
    ChooseBackend(Backend),
    Split,
    Maximize,
    New,
    Close,
    Send,
    QueueEdit(usize),
    QueueDelete(usize),
    QueueSend(usize),
    Stop,
    Retry,
    CopyMessage(usize),
    CopyCode(std::sync::Arc<str>),
    Follow,
    Complete(usize),
    CopyApproval,
    Expand(usize),
    ToggleProcess(usize),
    ScrollTable(usize, usize, usize, f32),
    Decide(u64, ApprovalDecision),
    Detach(usize),
    RemoveImage(usize),
    StartReview(winc_agent::ReviewTarget),
    Compact,
    RevertAll,
    RevertFile(PathBuf),
    WorkspacePromptConfirm,
    WorkspacePromptCancel,
    HistorySearchFocus,
    HistorySearchClear,
    HistoryRenameFocus,
    StartRenameSession(String),
    ArchiveSession(String),
    ForkSession(String),
    TogglePermissions,
    SetPermissions(PermissionMode),
    SetMode(String),
    ToggleWorktrees,
    SelectWorktree(Option<PathBuf>),
    CreateWorktree,
    ElicitSelect(usize, String),
    ElicitToggle(usize, String),
    ElicitBool(usize),
    ElicitFocusField(usize),
    ElicitSubmit,
    ElicitDecline,
    ElicitCancel,
    Show(Tab),
    ChooseSession(String),
    ChooseModel(String),
    ChooseEffort(String),
    More,
    Older,
    SwitchProject,
    Open(Link, bool),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Connection {
    Connecting,
    Ready,
    Login,
    Unavailable,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct PanelRects {
    pub(crate) body: Rect,
    pub(crate) divider: Rect,
}

pub(crate) enum WorktreeOutcome {
    Listed {
        repo: PathBuf,
        worktrees: Result<Vec<winc_editor::git::Worktree>, ()>,
    },
    Created {
        repo: PathBuf,
        pane_right: bool,
        result: Result<(PathBuf, Vec<winc_editor::git::Worktree>), String>,
    },
}

pub(crate) struct WorktreeChannel {
    sender: mpsc::Sender<WorktreeOutcome>,
    receiver: mpsc::Receiver<WorktreeOutcome>,
}

impl Default for WorktreeChannel {
    fn default() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self { sender, receiver }
    }
}

pub(crate) struct Panel {
    pub(crate) rate_limits: Vec<winc_agent::RateLimitWindow>,
    pub(crate) account_tier: Option<String>,
    rate_limits_request: Option<u64>,
    rate_limits_refresh: Option<Instant>,
    pub(crate) shown: bool,
    pub(crate) maximized: bool,
    pub(crate) rects: PanelRects,
    pub(crate) width: f32,
    pub(crate) field: TextField,
    pub(crate) completion: composer::Completion,
    pub(crate) connection: Connection,
    pub(crate) error: Option<String>,
    pub(crate) root: Option<PathBuf>,
    pub(crate) workspace_root: Option<PathBuf>,
    pub(crate) git_repo: Option<PathBuf>,
    pub(crate) selected_worktree: Option<PathBuf>,
    pub(crate) worktrees: Vec<winc_editor::git::Worktree>,
    pub(crate) worktree_open: bool,
    pub(crate) worktree_creating: bool,
    workspace_prompt_required: bool,
    workspace_prompt: Option<WorkspacePrompt>,
    pub(crate) standalone: bool,
    pub(crate) hits: Vec<(Rect, Hit)>,
    pub(crate) viewport: Rect,
    pub(crate) queue_viewport: Rect,
    pub(crate) queue_scroll: f32,
    pub(crate) text_hits: Vec<TextHit>,
    pub(crate) selection: Option<TextSelection>,
    pub(crate) scroll: f32,
    pub(crate) max_scroll: f32,
    pub(crate) workspace_parallel: bool,
    pub(crate) attachments: Vec<std::rc::Rc<editor::Attachment>>,
    pub(crate) images: Vec<std::rc::Rc<DraftImage>>,
    pub(crate) history_ui: management::HistoryState,
    pub(crate) capabilities: winc_agent::Capabilities,
    default_plan_mode: bool,
    previous_non_plan_mode: Option<String>,
    pub(crate) tab: Tab,
    pub(crate) permissions: PermissionMode,
    pub(crate) permissions_open: bool,
    catalog: Catalog,
    default_model: Option<String>,
    default_effort: Option<String>,
    saved_preferences: winc_config::AgentPreferences,
    preferences_dirty: bool,
    pub(crate) backend: Backend,
    parked_backends: HashMap<Backend, Box<Panel>>,
    provider: Option<Box<dyn AgentProvider>>,
    accepts_images: bool,
    conversations: HashMap<String, Conversation>,
    selected: Option<String>,
    opening: Option<Opening>,
    approvals: Vec<Approval>,
    elicitations: Vec<ElicitationDraft>,
    scrollbar: scrollbar::ScrollbarReveal,
    timer_wake: Option<Instant>,
}

impl Panel {
    fn new() -> Self {
        Self {
            shown: true,
            rate_limits: Vec::new(),
            account_tier: None,
            rate_limits_request: None,
            rate_limits_refresh: None,
            maximized: false,
            rects: PanelRects::default(),
            width: f32::INFINITY,
            field: TextField::multiline(),
            completion: composer::Completion::default(),
            connection: Connection::Unavailable,
            error: None,
            root: None,
            workspace_root: None,
            git_repo: None,
            selected_worktree: None,
            worktrees: Vec::new(),
            worktree_open: false,
            worktree_creating: false,
            workspace_prompt_required: false,
            workspace_prompt: None,
            standalone: false,
            hits: Vec::new(),
            viewport: Rect::default(),
            queue_viewport: Rect::default(),
            queue_scroll: 0.0,
            text_hits: Vec::new(),
            selection: None,
            scroll: 0.0,
            max_scroll: 0.0,
            workspace_parallel: false,
            attachments: Vec::new(),
            images: Vec::new(),
            history_ui: management::HistoryState::default(),
            capabilities: winc_agent::Capabilities::default(),
            default_plan_mode: false,
            previous_non_plan_mode: None,
            tab: Tab::Chat,
            permissions: PermissionMode::Ask,
            permissions_open: false,
            catalog: Catalog::default(),
            default_model: None,
            default_effort: None,
            saved_preferences: winc_config::AgentPreferences::default(),
            preferences_dirty: false,
            backend: Backend::default(),
            parked_backends: HashMap::new(),
            provider: None,
            accepts_images: true,
            conversations: HashMap::new(),
            selected: None,
            opening: None,
            approvals: Vec::new(),
            elicitations: Vec::new(),
            scrollbar: scrollbar::ScrollbarReveal::default(),
            timer_wake: None,
        }
    }

    pub(super) fn reveal_scrollbar(&mut self, now: Instant, animate: bool) {
        self.scrollbar.on_scroll(now, animate);
    }

    pub(crate) fn hide_scrollbar(&mut self) {
        self.scrollbar.hide();
    }

    pub(crate) fn scrollbar_opacity(&mut self, animate: bool) -> f32 {
        self.scrollbar.opacity_at(Instant::now(), animate)
    }

    fn scrollbar_animating(&self, now: Instant) -> bool {
        self.scrollbar.animating_at(now)
    }

    pub(crate) fn workspace_prompt_open(&self) -> bool {
        self.workspace_prompt.is_some()
    }

    pub(crate) fn workspace_prompt_can_confirm(&self) -> bool {
        self.workspace_prompt.is_some() && self.can_send()
    }

    pub(crate) fn workspace_prompt_scroll(&self) -> usize {
        self.workspace_prompt
            .as_ref()
            .map_or(0, |prompt| prompt.scroll)
    }

    pub(crate) fn scroll_workspace_prompt(&mut self, pixels: f32) -> bool {
        const VISIBLE_ROWS: usize = 6;
        let max = (self.worktree_entries().len() + usize::from(self.has_git_worktree_control()))
            .saturating_sub(VISIBLE_ROWS);
        let Some(prompt) = &mut self.workspace_prompt else {
            return false;
        };
        if pixels < 0.0 {
            prompt.scroll = (prompt.scroll + 1).min(max);
        } else if pixels > 0.0 {
            prompt.scroll = prompt.scroll.saturating_sub(1);
        }
        true
    }

    pub(crate) fn cancel_workspace_prompt(&mut self) -> bool {
        self.workspace_prompt.take().is_some()
    }

    pub(crate) fn confirm_workspace_prompt(&mut self) -> bool {
        if !self.workspace_prompt_can_confirm() {
            return false;
        }
        let Some(_) = self.workspace_prompt.take() else {
            return false;
        };
        self.workspace_prompt_required = false;
        self.send();
        true
    }

    fn needs_workspace_prompt(&self) -> bool {
        if !self.workspace_prompt_required {
            return false;
        }
        if self
            .current()
            .is_some_and(|session| !session.transcript.cards.is_empty())
        {
            return false;
        }
        let Some(main_root) = self.workspace_root.as_deref() else {
            return true;
        };
        if self
            .selected_worktree
            .as_deref()
            .is_some_and(|root| root != main_root)
        {
            return false;
        }
        self.current()
            .map(|session| session.session.cwd.as_path())
            .filter(|root| !root.as_os_str().is_empty())
            .is_none_or(|root| root == main_root)
    }

    pub(super) fn apply_saved_preferences(&mut self, state: &winc_config::State) {
        let prefs = state
            .agent_preferences
            .get(self.backend.key())
            .cloned()
            .unwrap_or_default();
        self.saved_preferences = prefs.clone();
        self.default_model = prefs.model;
        self.default_effort = prefs.effort;
        self.preferences_dirty = false;
    }

    pub(super) fn update_saved_preferences(
        &mut self,
        update: impl FnOnce(&mut winc_config::AgentPreferences),
    ) {
        let mut next = self.saved_preferences.clone();
        update(&mut next);
        if next != self.saved_preferences {
            self.saved_preferences = next;
            self.preferences_dirty = true;
        }
    }

    pub(super) fn remember_active_preferences(&mut self) {
        let Some(conv) = self.current() else {
            return;
        };
        let mode = conv.mode.clone();
        let mut model = conv.model.clone();
        let mut effort = conv.effort.clone();
        if self.backend == Backend::Codex
            && !self.catalog.models.is_empty()
            && self.catalog.model_cursor.is_none()
        {
            model = sessions::resolve_model(
                &self.catalog.models,
                model.as_deref(),
                self.default_model.as_deref(),
            )
            .map(|m| m.id.clone());
            effort = sessions::resolve_effort(
                &self.catalog.models,
                conv.model.as_deref(),
                effort.as_deref(),
                self.default_model.as_deref(),
                self.default_effort.as_deref(),
            )
            .map(str::to_owned);
        }
        if let Some(m) = &model {
            self.default_model = Some(m.clone());
            self.default_effort.clone_from(&effort);
        }
        self.update_saved_preferences(|prefs| {
            if let Some(mode) = mode {
                prefs.mode = Some(mode);
            }
            if let Some(model) = model {
                prefs.model = Some(model);
                prefs.effort = effort;
            }
        });
    }

    pub(crate) fn modes(&self) -> &[ModeOption] {
        self.current()
            .map_or(&[], |session| session.modes.as_slice())
    }

    pub(crate) fn commands(&self) -> &[SlashCommand] {
        self.current()
            .map_or(&[], |session| session.commands.as_slice())
    }

    pub(crate) fn current_mode(&self) -> Option<&ModeOption> {
        let session = self.current()?;
        let chosen = session.mode.as_deref();
        session
            .modes
            .iter()
            .find(|mode| Some(mode.id.as_str()) == chosen)
            .or_else(|| session.modes.first())
    }

    pub(crate) fn has_permission_control(&self) -> bool {
        self.backend == Backend::Codex || !self.modes().is_empty()
    }

    pub(crate) fn has_model_control(&self) -> bool {
        self.backend == Backend::Codex || !self.models().is_empty()
    }

    pub(crate) fn has_git_worktree_control(&self) -> bool {
        !self.standalone && self.git_repo.is_some()
    }

    pub(crate) fn worktree_label(&self) -> std::borrow::Cow<'static, str> {
        if self.worktree_creating {
            return std::borrow::Cow::Borrowed(t!("agent-worktree-creating"));
        }
        let Some(selected) = self.selected_worktree.as_deref() else {
            return std::borrow::Cow::Borrowed(t!("agent-worktree-local"));
        };
        if let Some(index) = self.worktrees.iter().position(|w| w.path == selected) {
            if index == 0 {
                return std::borrow::Cow::Borrowed(t!("agent-worktree-main"));
            }
            return std::borrow::Cow::Owned(winc_editor::git::repo_name(
                &self.worktrees[index].path,
            ));
        }
        std::borrow::Cow::Owned(winc_editor::git::repo_name(selected))
    }

    pub(crate) fn worktree_local_detail(&self) -> std::borrow::Cow<'static, str> {
        let local = self.workspace_root.as_deref().or(self.git_repo.as_deref());
        if let Some(local) = local
            && let Some(wt) = self.worktrees.iter().find(|w| w.path == local)
            && let Some(detail) = worktree_head_label(wt)
        {
            return std::borrow::Cow::Owned(detail);
        }
        std::borrow::Cow::Borrowed(t!("agent-worktree-local-detail"))
    }

    pub(crate) fn worktree_entries(&self) -> Vec<(String, String, bool, Option<PathBuf>)> {
        let mut entries = vec![(
            t!("agent-worktree-local").to_owned(),
            self.worktree_local_detail().into_owned(),
            self.selected_worktree.is_none(),
            None,
        )];
        let mut selected_listed = self.selected_worktree.is_none();
        for (index, wt) in self.worktrees.iter().enumerate() {
            if wt.head.is_none() || wt.prunable {
                continue;
            }
            if self.workspace_root.as_deref() == Some(wt.path.as_path())
                || self.git_repo.as_deref() == Some(wt.path.as_path())
            {
                continue;
            }
            let name = if index == 0 {
                t!("agent-worktree-main").to_owned()
            } else {
                winc_editor::git::repo_name(&wt.path)
            };
            let detail = worktree_head_label(wt).unwrap_or_default();
            let selected = self.selected_worktree.as_deref() == Some(wt.path.as_path());
            selected_listed |= selected;
            entries.push((name, detail, selected, Some(wt.path.clone())));
        }
        if !selected_listed && let Some(path) = &self.selected_worktree {
            entries.push((
                winc_editor::git::repo_name(path),
                String::new(),
                true,
                Some(path.clone()),
            ));
        }
        entries
    }

    pub(crate) fn cost_summary(&self) -> Option<String> {
        let (amount, currency) = self.current()?.cost.as_ref()?;
        if currency.eq_ignore_ascii_case("USD") {
            Some(format!("${amount:.2}"))
        } else {
            Some(format!("{amount:.2} {currency}"))
        }
    }

    pub(crate) fn elicitation(&self) -> Option<&ElicitationDraft> {
        self.elicitations
            .iter()
            .find(|draft| Some(&draft.request.session) == self.selected.as_ref())
    }

    pub(crate) fn elicitation_mut(&mut self) -> Option<&mut ElicitationDraft> {
        let selected = self.selected.as_ref()?;
        self.elicitations
            .iter_mut()
            .find(|draft| &draft.request.session == selected)
    }

    pub(crate) fn elicitation_field_focused(&self) -> bool {
        self.tab == Tab::Chat
            && self.approval().is_none()
            && self
                .elicitation()
                .is_some_and(|draft| draft.focused_field.is_some())
    }

    pub(crate) fn active_field_mut(&mut self) -> &mut TextField {
        if self.history_field_focused() {
            return self
                .history_active_field_mut()
                .expect("focused history field");
        }
        if self.tab == Tab::Chat && self.approval().is_none() {
            let selected = self.selected.as_ref();
            if let Some(index) = self.elicitations.iter().position(|draft| {
                Some(&draft.request.session) == selected && draft.focused_field.is_some()
            }) && let Some(field_idx) = self.elicitations[index].focused_field
                && field_idx < self.elicitations[index].texts.len()
            {
                return &mut self.elicitations[index].texts[field_idx];
            }
        }
        &mut self.field
    }

    pub(crate) fn submit_elicitation(&mut self) {
        let Some(draft) = self.elicitation() else {
            return;
        };
        let id = draft.request.id;
        let Some(values) = draft.build_accept() else {
            return;
        };
        self.submit(Command::AnswerElicitation {
            elicitation: id,
            response: ElicitationResponse::Accept(values),
        });
    }

    fn respond_elicitation(&mut self, response: ElicitationResponse) {
        let Some(id) = self.elicitation().map(|draft| draft.request.id) else {
            return;
        };
        self.submit(Command::AnswerElicitation {
            elicitation: id,
            response,
        });
    }

    pub(crate) fn supports_steer(&self) -> bool {
        self.backend == Backend::Codex
    }

    fn current(&self) -> Option<&Conversation> {
        self.conversations.get(self.selected.as_deref()?)
    }

    fn current_mut(&mut self) -> Option<&mut Conversation> {
        self.conversations.get_mut(self.selected.as_deref()?)
    }

    pub(crate) fn transcript(&mut self) -> Option<&mut Transcript> {
        self.current_mut().map(|session| &mut session.transcript)
    }

    pub(crate) fn session_title(&self) -> Option<&str> {
        self.current()
            .map(|session| session.session.title.as_str())
            .filter(|title| !title.is_empty())
    }

    pub(crate) fn changes(&self) -> Option<&BTreeMap<PathBuf, editor::Change>> {
        self.current().map(|session| &session.changes)
    }

    pub(crate) fn busy(&self) -> bool {
        self.current()
            .is_some_and(|s| s.running.is_some() || s.send_request.is_some())
    }

    pub(crate) fn thinking(&self) -> bool {
        let Some(session) = self.current() else {
            return false;
        };
        let Some(turn) = &session.running else {
            return session
                .send_request
                .as_ref()
                .is_some_and(|request| !request.steer);
        };
        if session.transcript.has_buffered_message(turn) {
            return false;
        }
        !session.transcript.cards.iter().rev().any(|card| {
            &card.turn == turn
                && match card.item.kind {
                    ItemKind::User => false,
                    ItemKind::Message => !card.item.text.trim().is_empty(),
                    _ => true,
                }
        })
    }

    pub(crate) fn turn_elapsed(&self) -> Option<Duration> {
        match self.current()?.timing.as_ref()? {
            TurnTiming::Running(start) => Some(start.elapsed()),
            TurnTiming::Finished(elapsed) => Some(*elapsed),
        }
    }

    pub(crate) fn any_active(&self) -> bool {
        self.conversations
            .values()
            .any(|s| s.running.is_some() || s.send_request.is_some())
            || self.opening.is_some()
            || !self.approvals.is_empty()
            || !self.elicitations.is_empty()
    }

    pub(crate) fn backend_switch_blocked(&self) -> bool {
        let initializing_new_session = self.opening.is_some_and(|opening| opening.is_new)
            && self
                .conversations
                .values()
                .all(|session| session.running.is_none() && session.send_request.is_none())
            && self.approvals.is_empty()
            && self.elicitations.is_empty();
        self.any_active() && !initializing_new_session
    }

    pub(crate) fn can_send(&self) -> bool {
        self.connection == Connection::Ready
            && self.catalog_ready()
            && self.opening.is_none()
            && self.approval().is_none()
            && self.elicitation().is_none()
            && self.current().is_none_or(|session| {
                session.send_request.is_none()
                    && session.stop_request.is_none()
                    && !session.pending_restore.send_after_restore
            })
            && self.current().is_none_or(|session| session.loaded)
            && (!self.field.text().trim().is_empty()
                || !self.attachments.is_empty()
                || !self.images.is_empty())
    }

    pub(crate) fn can_stop(&self) -> bool {
        self.current()
            .is_some_and(|s| s.running.is_some() && s.stop_request.is_none())
    }

    pub(crate) fn approval(&self) -> Option<&Approval> {
        self.approvals
            .iter()
            .find(|approval| Some(&approval.turn.session) == self.selected.as_ref())
    }

    pub(crate) fn status(&self) -> &str {
        if let Some(error) = self.error.as_deref() {
            return error;
        }
        match self.connection {
            Connection::Connecting if self.backend != Backend::Codex => {
                t!("agent-backend-connecting")
            }
            Connection::Connecting => t!("agent-connecting"),
            Connection::Login => match self.backend {
                Backend::Codex => t!("agent-login"),
                Backend::Antigravity => t!("agent-antigravity-login"),
                Backend::Claude => t!("agent-backend-login"),
            },
            Connection::Unavailable if self.backend != Backend::Codex => {
                t!("agent-backend-unavailable")
            }
            Connection::Unavailable => t!("agent-unavailable"),
            Connection::Ready if self.approval().is_some() => t!("agent-awaiting"),
            Connection::Ready if self.elicitation().is_some() => t!("agent-awaiting-input"),
            Connection::Ready if self.opening.is_some() => t!("agent-opening"),
            Connection::Ready if self.compacting() => t!("agent-compact-started"),
            Connection::Ready if self.busy() => t!("agent-running"),
            Connection::Ready => match self.current().and_then(|s| s.status) {
                Some(TurnStatus::Interrupted) => t!("agent-interrupted"),
                Some(TurnStatus::Completed) => t!("agent-completed"),
                Some(TurnStatus::Failed) if self.backend != Backend::Codex => {
                    t!("agent-backend-failed")
                }
                Some(TurnStatus::Failed) => t!("agent-failed"),
                Some(TurnStatus::Running) => t!("agent-running"),
                None => t!("agent-ready"),
            },
        }
    }

    fn limit_transcripts(&mut self) {
        const PANEL_BYTES: usize = 32 * 1024 * 1024;
        let mut total = 0;
        for session in self.conversations.values_mut() {
            let chat = &mut session.transcript;
            while chat.bytes > MAX_TRANSCRIPT_BYTES {
                chat.pop_front();
            }
            total += chat.bytes;
        }
        if total > PANEL_BYTES {
            for session in self.conversations.values_mut().filter(|session| {
                self.selected.as_ref() != Some(&session.session.id) && session.running.is_none()
            }) {
                while total > PANEL_BYTES {
                    let Some(card) = session.transcript.pop_front() else {
                        break;
                    };
                    total -= card.item.text.len() + card.item.output.len();
                }
            }
        }
        while total > PANEL_BYTES {
            let Some(session) = self
                .conversations
                .values_mut()
                .max_by_key(|s| s.transcript.cards.len())
            else {
                break;
            };
            let Some(card) = session.transcript.pop_front() else {
                break;
            };
            total -= card.item.text.len() + card.item.output.len();
        }
    }

    fn submit(&mut self, command: Command) -> Option<u64> {
        let Some(provider) = &mut self.provider else {
            return None;
        };
        match provider.submit(command) {
            Ok(id) => {
                self.error = None;
                Some(id)
            }
            Err(error) => {
                self.error = Some(
                    match error {
                        SubmitError::Busy => t!("agent-queue-full"),
                        SubmitError::Disconnected => t!("agent-disconnected"),
                        SubmitError::PromptTooLarge => t!("agent-prompt-too-large"),
                    }
                    .into(),
                );
                None
            }
        }
    }

    pub(super) fn scroll_viewport(&mut self, pixels: f32) {
        if self.tab == Tab::Chat && self.approval().is_none() && self.elicitation().is_none() {
            let viewport = self.viewport.h;
            if let Some(session) = self.current_mut() {
                session.transcript.scroll(pixels, viewport);
                if session.transcript.anchor.is_some() {
                    session.flush_stream();
                }
            }
        } else {
            self.scroll = (self.scroll + pixels).clamp(0.0, self.max_scroll);
        }
    }

    pub(crate) fn older(&self) -> Option<bool> {
        let session = self.current()?;
        session.older_cursor.as_ref()?;
        (session.loaded && session.transcript.cards.len() < MAX_CARDS)
            .then_some(session.older_request.is_none())
    }

    fn load_older(&mut self) {
        if self.older() != Some(true) {
            return;
        }
        let Some(session) = self.current() else {
            return;
        };
        let Some(cursor) = session.older_cursor.clone() else {
            return;
        };
        let command = Command::Older {
            session: session.session.id.clone(),
            cursor,
        };
        if let Some(id) = self.submit(command) {
            let viewport = self.viewport.h;
            let session = self.current_mut().expect("selected session");
            session.older_request = Some(id);
            if session.transcript.anchor.is_none() {
                let (row, offset) = session.transcript.bottom(viewport);
                session.transcript.anchor = Some((session.transcript.first + row, offset));
            }
        }
    }

    fn new_conversation(&mut self, send: bool) {
        self.remember_active_preferences();
        if self.connection == Connection::Ready
            && self.opening.is_none()
            && let Some(id) = self.submit(Command::NewSession)
        {
            self.opening = Some(Opening {
                request: id,
                send,
                is_new: true,
            });
        }
    }

    pub(crate) fn queued(&self) -> impl Iterator<Item = &QueuedMessage> {
        self.current()
            .into_iter()
            .flat_map(|session| session.queue.iter())
    }

    pub(crate) fn editing_queue(&self) -> bool {
        self.current()
            .is_some_and(|session| session.editing.is_some())
    }

    fn draft_message(&self) -> QueuedMessage {
        QueuedMessage {
            text: self.field.text().to_owned(),
            attachments: self.attachments.clone(),
            images: self.images.clone(),
        }
    }

    fn put_draft(&mut self, draft: QueuedMessage) {
        self.field.set_text(&draft.text);
        self.attachments = draft.attachments;
        self.images = draft.images;
    }

    fn enqueue(&mut self) {
        if !self.can_send() {
            return;
        }
        let draft = self.draft_message();
        let Some(session) = self.current_mut() else {
            return;
        };
        if let Some((index, previous)) = session.editing.take() {
            session.queue.insert(index.min(session.queue.len()), draft);
            self.put_draft(previous);
        } else {
            session.queue.push_back(draft);
            self.field.set_text("");
            self.attachments.clear();
            self.images.clear();
        }
    }

    fn send_queued(&mut self, session_id: &str, index: usize, immediate: bool) {
        let Some(session) = self.conversations.get(session_id) else {
            return;
        };
        if self.connection != Connection::Ready
            || !session.loaded
            || session.send_request.is_some()
            || session.stop_request.is_some()
            || self
                .approvals
                .iter()
                .any(|approval| approval.turn.session == session_id)
            || (session.running.is_some() && (!immediate || !self.supports_steer()))
        {
            return;
        }
        let Some(draft) = session.queue.get(index).cloned() else {
            return;
        };
        let mut prompt = draft.text.clone();
        for attachment in &draft.attachments {
            attachment.append_to(&mut prompt);
        }
        let images: Vec<_> = draft.images.iter().map(|image| image.png.clone()).collect();
        let steer = session.running.is_some();
        let command = if let Some(turn) = session.running.clone() {
            Command::Steer {
                turn,
                text: prompt,
                images,
            }
        } else {
            Command::Send {
                session: session_id.to_owned(),
                text: prompt,
                images,
                model: self.model_for(Some(session)).map(|model| model.id.clone()),
                effort: self.effort_for(Some(session)).map(str::to_owned),
                permissions: self.permissions,
                plan_mode: self.capabilities.plan_mode && session.plan_mode,
            }
        };
        if let Some(id) = self.submit(command) {
            let session = self
                .conversations
                .get_mut(session_id)
                .expect("queued session");
            session.queue.remove(index);
            session.send_request = Some(Submission {
                queued: true,
                id,
                steer,
                text: draft.text,
                attachments: draft.attachments,
                images: draft.images,
            });
        }
    }

    fn send(&mut self) {
        if !self.can_send() {
            return;
        }
        if self.workspace_prompt.is_some() {
            return;
        }
        if self.needs_workspace_prompt() {
            self.workspace_prompt = Some(WorkspacePrompt { scroll: 0 });
            return;
        }
        let Some(session) = self.current() else {
            self.new_conversation(true);
            return;
        };
        let text = self.field.text().to_owned();
        let mut prompt = text.clone();
        for attachment in &self.attachments {
            attachment.append_to(&mut prompt);
        }
        if !session.loaded {
            return;
        }
        let attachments = self.attachments.clone();
        let images = self.images.clone();
        let pngs: Vec<_> = images.iter().map(|image| image.png.clone()).collect();
        let steer = session.running.is_some();
        let command = if let Some(turn) = session.running.clone() {
            Command::Steer {
                turn,
                text: prompt,
                images: pngs,
            }
        } else {
            Command::Send {
                session: session.session.id.clone(),
                text: prompt,
                images: pngs,
                model: self.model().map(|model| model.id.clone()),
                effort: self.effort().map(str::to_owned),
                permissions: self.permissions,
                plan_mode: self.capabilities.plan_mode && self.plan_mode(),
            }
        };
        if let Some(id) = self.submit(command) {
            let session = self.current_mut().expect("selected session");
            session.flush_stream();
            session.transcript.reset_follow_state();
            if !steer {
                session.timing = None;
            }
            session.send_request = Some(Submission {
                queued: false,
                id,
                steer,
                text,
                attachments,
                images,
            });
            self.show_tab(Tab::Chat);
        }
    }

    fn acknowledge_submission(&mut self, session_id: &str, request: u64, steer: bool) {
        let Some(session) = self.conversations.get_mut(session_id) else {
            return;
        };
        if !session
            .send_request
            .as_ref()
            .is_some_and(|sent| sent.id == request && sent.steer == steer)
        {
            return;
        }
        let sent = session.send_request.take().expect("matching submission");
        self.seed_title(session_id, &sent.text);
        if sent.queued {
            return;
        }
        let session = self
            .conversations
            .get_mut(session_id)
            .expect("matching session");
        let (field, attachments, images) = if self.selected.as_deref() == Some(session_id) {
            (&mut self.field, &mut self.attachments, &mut self.images)
        } else {
            (
                &mut session.draft,
                &mut session.attachments,
                &mut session.images,
            )
        };
        field.remember_text(&sent.text);
        if field.text() == sent.text {
            field.set_text("");
        }
        attachments.retain(|current| {
            !sent
                .attachments
                .iter()
                .any(|sent| std::rc::Rc::ptr_eq(sent, current))
        });
        images.retain(|current| {
            !sent
                .images
                .iter()
                .any(|sent| std::rc::Rc::ptr_eq(sent, current))
        });
    }

    fn stop(&mut self) {
        let Some(turn) = self.current().and_then(|s| s.running.clone()) else {
            return;
        };
        if self.can_stop()
            && let Some(id) = self.submit(Command::Stop(turn))
        {
            self.current_mut().expect("selected session").stop_request = Some(id);
        }
    }

    fn flush_all_streams(&mut self) {
        for session in self.conversations.values_mut() {
            session.flush_stream();
            session.transcript.reset_follow_state();
        }
    }

    #[cfg(test)]
    fn event(&mut self, event: Event) {
        self.ingest_event(event, false);
    }

    fn completion_notice(&self, event: &Event, pane_focused: bool) -> Option<String> {
        let Event::TurnEnded(turn, TurnStatus::Completed) = event else {
            return None;
        };
        let conversation = self.conversations.get(&turn.session)?;
        if conversation.running.as_ref() != Some(turn)
            || (pane_focused
                && self.shown
                && self.tab == Tab::Chat
                && self.selected.as_deref() == Some(turn.session.as_str()))
        {
            return None;
        }
        let title = conversation.session.title.trim();
        let title = if title.is_empty() {
            winc_agent::prefix(&turn.session, 8)
        } else {
            winc_agent::prefix(title, 160)
        };
        Some(t!("agent-notification-completed-body", session = title))
    }
}

fn append(target: &mut String, text: &str, limit: usize) {
    target.push_str(winc_agent::prefix(text, limit.saturating_sub(target.len())));
}

fn worktree_head_label(wt: &winc_editor::git::Worktree) -> Option<String> {
    match wt.head.as_ref()? {
        winc_editor::git::Head::Branch(name) => Some(name.clone()),
        winc_editor::git::Head::Detached(oid) => {
            Some(t!("agent-worktree-detached", oid = oid.as_str()))
        }
    }
}

fn next_agent_worktree_branch(
    branches: &[winc_editor::git::Branch],
    worktrees: &[winc_editor::git::Worktree],
) -> String {
    let mut index = 1usize;
    loop {
        let candidate = format!("agent-{index}");
        let taken_branch = branches.iter().any(|b| !b.remote && b.name == candidate);
        let taken_tree = worktrees
            .iter()
            .any(|w| w.branch() == Some(candidate.as_str()));
        if !taken_branch && !taken_tree {
            return candidate;
        }
        index += 1;
    }
}

fn failure(backend: Backend, error: Failure) -> String {
    match error {
        Failure::ExecutableNotFound => match backend {
            Backend::Codex => t!("agent-no-executable").into(),
            Backend::Claude => t!("agent-no-claude").into(),
            Backend::Antigravity => t!("agent-no-antigravity").into(),
        },
        Failure::Workspace => t!("agent-no-workspace").into(),
        Failure::Start | Failure::Exited => t!("agent-disconnected").into(),
        Failure::Protocol => t!("agent-protocol").into(),
        Failure::Timeout => t!("agent-timeout").into(),
        Failure::Rejected(code) => t!("agent-rejected", code = code),
    }
}

impl App {
    pub(crate) fn agent_enabled(&self) -> bool {
        self.config.agent_enabled.unwrap_or(true)
    }

    pub(crate) fn agent_writers(&self) -> Option<(&Path, usize)> {
        let panel = self.agent.as_ref()?;
        let root = panel.root.as_deref()?;
        Some((root, panel.writer_count()))
    }

    pub(crate) fn set_agent_parallel(&mut self, parallel: bool) {
        if let Some(panel) = &mut self.agent
            && panel.workspace_parallel != parallel
        {
            panel.workspace_parallel = parallel;
            if panel.shown {
                self.request_redraw();
            }
        }
    }

    pub(super) fn close_agent(&mut self) {
        self.agent.take();
        if self.focus == Focus::Agent {
            self.focus = Focus::Editor;
            self.ime.field_preedit.clear();
        }
    }

    pub(super) fn toggle_agent(&mut self) {
        if !self.agent_enabled() {
            self.flash(t!("agent-disabled"));
            return;
        }
        if let Some(panel) = &mut self.agent
            && panel.shown
        {
            panel.shown = false;
            panel.permissions_open = false;
            panel.worktree_open = false;
            panel.hide_scrollbar();
            panel.flush_all_streams();
            panel.hits.clear();
            if self.focus == Focus::Agent {
                self.focus = Focus::Editor;
                self.ime.field_preedit.clear();
            }
            if panel.any_active() {
                self.flash(t!("agent-continues"));
            } else if panel.backend == Backend::Codex {
                panel.provider = None;
            }
        } else {
            let panel = self.agent.get_or_insert_with(|| Box::new(Panel::new()));
            panel.shown = true;
            panel.permissions = self.state.agent_permissions;
            panel.apply_saved_preferences(&self.state);
            if panel.provider.is_none() {
                self.connect_agent();
            }
            self.focus = Focus::Agent;
            self.reset_blink();
        }
        self.relayout();
        self.request_redraw();
    }

    fn connect_agent(&mut self) {
        self.persist_agent_preferences();
        let workspace_root = self
            .editor
            .workspace
            .as_ref()
            .map(|workspace| workspace.root.clone());
        let standalone = workspace_root.is_none();
        let executable = self.config.agent_executable.as_deref().map(PathBuf::from);
        let known_git_root = self.git.root.clone();
        let known_worktrees = self.git.worktrees.clone();
        let mut refresh_repo = None;
        let Some(panel) = &mut self.agent else { return };
        let standalone_dir = match panel.backend {
            Backend::Codex => "codex-chat",
            Backend::Claude => "claude-chat",
            Backend::Antigravity => "antigravity-chat",
        };
        panel.permissions_open = false;
        panel.worktree_open = false;
        panel.provider = None;
        panel.accepts_images = panel.backend == Backend::Codex;
        panel.capabilities = winc_agent::Capabilities::default();
        panel.connection = Connection::Unavailable;
        if let Some(ws_root) = &workspace_root {
            if winc_backend::is_remote(ws_root) {
                panel.root = None;
                panel.workspace_root = None;
                panel.git_repo = None;
                panel.selected_worktree = None;
                panel.worktrees.clear();
                panel.error = Some(t!("agent-remote").into());
                return;
            }
            if panel.workspace_root.as_ref() != Some(ws_root) {
                panel.selected_worktree = None;
                panel.worktrees.clear();
                panel.worktree_creating = false;
            }
            let git_repo = winc_editor::git::find_root(ws_root);
            if panel.git_repo != git_repo {
                panel.worktrees.clear();
                if let Some(repo) = &git_repo
                    && known_git_root.as_ref() == Some(repo)
                    && !known_worktrees.is_empty()
                {
                    panel.worktrees = known_worktrees;
                }
            }
            panel.workspace_root = Some(ws_root.clone());
            panel.git_repo = git_repo.clone();
            refresh_repo = git_repo;
        } else {
            panel.workspace_root = None;
            panel.git_repo = None;
            panel.selected_worktree = None;
            panel.worktrees.clear();
            panel.worktree_creating = false;
        }
        let target_root = workspace_root
            .as_ref()
            .map(|ws_root| {
                panel
                    .selected_worktree
                    .clone()
                    .unwrap_or_else(|| ws_root.clone())
            })
            .or_else(|| winc_config::config_path().map(|path| path.with_file_name(standalone_dir)));
        let Some(root) = target_root else {
            panel.root = None;
            panel.error = Some(t!("agent-no-workspace").into());
            return;
        };
        if panel.root.as_ref() != Some(&root) || panel.standalone != standalone {
            panel.catalog = Catalog::default();
            panel.conversations.clear();
            panel.selected = None;
            panel.attachments.clear();
            panel.images.clear();
            panel.history_ui = management::HistoryState::default();
            panel.default_model = None;
            panel.default_effort = None;
        }
        panel.apply_saved_preferences(&self.state);
        panel.standalone = standalone;
        panel.root = Some(root.clone());
        panel.error = None;
        if let Some(proxy) = self.link.proxy.clone() {
            let wake = move || {
                let _ = proxy.send_event(UserEvent::Agent);
            };
            let connection = panel.backend.connect(root, standalone, executable, wake);
            match connection {
                Ok(provider) => {
                    panel.provider = Some(provider);
                    panel.connection = Connection::Connecting;
                    panel.error = None;
                    for session in panel.conversations.values_mut() {
                        session.loaded = false;
                        session.older_request = None;
                    }
                    panel.catalog = Catalog::default();
                }
                Err(_) => panel.error = Some(failure(panel.backend, Failure::Start)),
            }
        }
        if refresh_repo.is_some() {
            self.refresh_agent_worktrees();
        }
    }

    pub(super) fn agent_timer_tick(&mut self, now: Instant) -> Option<Instant> {
        let first = self.agent_pane_timer_tick(now);
        let second = if self.agent_peer.is_some() {
            self.swap_agent_panes();
            let wake = self.agent_pane_timer_tick(now);
            self.swap_agent_panes();
            wake
        } else {
            None
        };
        first.into_iter().chain(second).min()
    }

    fn agent_pane_timer_tick(&mut self, now: Instant) -> Option<Instant> {
        let animations_on = self.animations_on();
        let (scrollbar_wake, scrollbar_redraw) = {
            let panel = self.agent.as_mut()?;
            if panel.shown {
                panel.scrollbar.tick(now, animations_on)
            } else {
                panel.scrollbar.hide();
                (None, false)
            }
        };
        if scrollbar_redraw {
            self.request_redraw();
        }
        let panel = self.agent.as_mut()?;
        let quota_wake = if panel.shown
            && panel.connection == Connection::Ready
            && panel.backend == Backend::Codex
        {
            let due = panel.rate_limits_refresh.unwrap_or(now);
            if now >= due {
                if panel.rate_limits_request.is_none() {
                    panel.rate_limits_request = panel.submit(Command::RateLimits);
                }
                panel.rate_limits_refresh = Some(now + Duration::from_secs(60));
            }
            panel.rate_limits_refresh
        } else {
            None
        };
        let process_animating = panel.tab == Tab::Chat
            && panel.approval().is_none()
            && panel
                .current()
                .is_some_and(|session| session.transcript.process_animating);
        let base_wake = quota_wake.into_iter().chain(scrollbar_wake).min();
        if !panel.shown || !(panel.busy() || process_animating || panel.worktree_creating) {
            panel.timer_wake = None;
            return base_wake;
        }
        if let Some(wake) = panel.timer_wake
            && now < wake
        {
            return Some(base_wake.map_or(wake, |base| base.min(wake)));
        }
        let next = now + Duration::from_millis(if process_animating { 16 } else { 33 });
        let redraw = panel.timer_wake.is_some();
        panel.timer_wake = Some(next);
        if redraw {
            self.request_redraw();
        }
        Some(base_wake.map_or(next, |base| base.min(next)))
    }

    pub(super) fn advance_agent_stream(&mut self, now: Instant) {
        let smooth = self.animations_on();
        let advance = |panel: &mut Panel| {
            if !panel.shown || panel.tab != Tab::Chat || !smooth {
                panel.flush_all_streams();
                return;
            }
            let selected = panel.selected.as_deref().map(str::to_owned);
            let mut ready_to_dequeue = Vec::new();
            for (id, session) in &mut panel.conversations {
                let had_pending = session.transcript.has_stream_pending();
                if selected.as_deref() == Some(id.as_str()) {
                    session.advance_stream(now);
                } else {
                    session.flush_stream();
                }
                if had_pending
                    && !session.transcript.has_stream_pending()
                    && !session.queue.is_empty()
                    && session.editing.is_none()
                    && session.running.is_none()
                    && session.status == Some(TurnStatus::Completed)
                {
                    ready_to_dequeue.push(id.clone());
                }
            }
            for id in ready_to_dequeue {
                panel.send_queued(&id, 0, false);
            }
        };
        if let Some(panel) = &mut self.agent {
            advance(panel);
        }
        if self.agent_split
            && let Some(peer) = &mut self.agent_peer
        {
            advance(peer);
        }
    }

    pub(super) fn agent_animating(&self) -> bool {
        if !self.animations_on() {
            return false;
        }
        let now = Instant::now();
        let active = |panel: &Panel| {
            panel.shown
                && (panel.scrollbar_animating(now)
                    || (panel.tab == Tab::Chat
                        && panel.approval().is_none()
                        && panel.elicitation().is_none()
                        && panel.current().is_some_and(|session| {
                            session.transcript.has_stream_pending()
                                || session.transcript.follow_animating
                                || session.transcript.process_animating
                        })))
        };
        self.agent.as_deref().is_some_and(active)
            || (self.agent_split && self.agent_peer.as_deref().is_some_and(active))
    }

    pub(super) fn poll_agent(&mut self) {
        let focused = self.window.focused && self.focus == Focus::Agent && !self.settings.open;
        self.poll_agent_pane(focused);
        if self.agent_peer.is_some() {
            self.swap_agent_panes();
            self.poll_agent_pane(false);
            self.swap_agent_panes();
        }
    }

    fn poll_agent_pane(&mut self, focused: bool) {
        let animations_on = self.animations_on();
        let Some(panel) = &mut self.agent else { return };
        let Some(events) = panel.provider.as_mut().map(|provider| provider.drain()) else {
            return;
        };
        let smooth = animations_on
            && panel.shown
            && panel.tab == Tab::Chat
            && panel.approval().is_none()
            && panel.elicitation().is_none();
        let mut hidden_approval = false;
        let mut touched = Vec::new();
        let mut notices = Vec::new();
        let mut checkpoints = Vec::new();
        for event in events {
            notices.extend(panel.completion_notice(&event, focused));
            hidden_approval |=
                !panel.shown && matches!(event, Event::Approval(_) | Event::Elicitation(_));
            if let Event::TurnStarted(_, turn) = &event
                && !panel.standalone
                && let Some(root) = panel.root.as_ref()
                && !winc_backend::is_remote(root)
                && panel
                    .conversations
                    .get(&turn.session)
                    .is_some_and(|session| !session.turn_checkpoints.contains_key(turn))
            {
                checkpoints.push((root.clone(), turn.clone()));
            }
            if let Event::Item(_, item, true) = &event
                && item.kind == ItemKind::FileChange
            {
                touched.extend(editor::reported_files(panel.root.as_deref(), &item.files));
            }
            panel.ingest_event(event, smooth);
        }
        if !notices.is_empty() {
            let title = t!("agent-notification-completed").to_owned();
            let _ = std::thread::Builder::new()
                .name("agent-notifications".into())
                .spawn(move || {
                    for body in notices {
                        let _ = notify_rust::Notification::new()
                            .appname("Winc")
                            .summary(&title)
                            .body(&body)
                            .show();
                    }
                });
        }
        let queued_sessions: Vec<_> = panel
            .conversations
            .iter()
            .filter(|(_, session)| {
                !session.queue.is_empty()
                    && session.editing.is_none()
                    && session.running.is_none()
                    && !session.transcript.has_stream_pending()
                    && session.status == Some(TurnStatus::Completed)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in queued_sessions {
            panel.send_queued(&id, 0, false);
        }
        panel.limit_transcripts();
        let shown = panel.shown;
        if !shown && !panel.any_active() && panel.backend == Backend::Codex {
            panel.provider = None;
        }
        self.persist_agent_preferences();
        if !touched.is_empty() {
            self.sync_documents(|path| touched.iter().any(|changed| changed == path));
        }
        for (root, turn) in checkpoints {
            self.capture_agent_checkpoint(root, turn);
        }
        if shown {
            self.request_redraw();
        } else if hidden_approval {
            self.flash(t!("agent-hidden-approval"));
        }
    }

    pub(super) fn paste_agent_image(&mut self) -> bool {
        let Some(panel) = &mut self.agent else {
            return false;
        };
        if panel.history_field_focused() || panel.elicitation_field_focused() {
            return false;
        }
        let Some(png) = self.clipboard.png() else {
            return false;
        };
        panel.push_image_bytes(png);
        true
    }

    pub(super) fn agent_send(&mut self) {
        if !self.ime.field_preedit.is_empty() || !self.agent_project_matches() {
            return;
        }
        if self
            .agent
            .as_mut()
            .is_some_and(|panel| panel.confirm_workspace_prompt())
        {
            self.persist_agent_preferences();
            self.request_redraw();
            return;
        }
        if self.try_dispatch_agent_slash() {
            self.request_redraw();
            return;
        }
        let prompt_opened;
        if let Some(panel) = &mut self.agent {
            if panel.can_stop() || panel.editing_queue() {
                panel.enqueue();
            } else {
                panel.send();
            }
            prompt_opened = panel.workspace_prompt_open();
            self.persist_agent_preferences();
            self.request_redraw();
        } else {
            prompt_opened = false;
        }
        if prompt_opened {
            self.refresh_agent_worktrees();
        }
    }

    fn try_dispatch_agent_slash(&mut self) -> bool {
        let Some(panel) = self.agent.as_ref() else {
            return false;
        };
        if panel.editing_queue() || !panel.attachments.is_empty() || !panel.images.is_empty() {
            return false;
        }
        let trimmed = panel.field.text().trim();
        if !trimmed.starts_with('/') {
            return false;
        }
        let (head, rest) = match trimmed.split_once(char::is_whitespace) {
            Some((head, rest)) => (head, rest.trim()),
            None => (trimmed, ""),
        };
        let command = head.to_ascii_lowercase();
        let ready = panel.connection == Connection::Ready;
        match command.as_str() {
            "/new" if rest.is_empty() && ready && panel.opening.is_none() => {
                let panel = self.agent.as_mut().expect("active agent");
                panel.field.set_text("");
                panel.completion = composer::Completion::default();
                panel.new_conversation(false);
                true
            }
            "/resume" if rest.is_empty() && ready => {
                let panel = self.agent.as_mut().expect("active agent");
                panel.field.set_text("");
                panel.completion = composer::Completion::default();
                panel.show_tab(Tab::History);
                true
            }
            "/diff" if rest.is_empty() && panel.current().is_some() => {
                let panel = self.agent.as_mut().expect("active agent");
                panel.field.set_text("");
                panel.completion = composer::Completion::default();
                panel.show_tab(Tab::Changes);
                true
            }
            "/model" if rest.is_empty() && !panel.models().is_empty() => {
                let panel = self.agent.as_mut().expect("active agent");
                panel.field.set_text("");
                panel.completion = composer::Completion::default();
                panel.show_tab(Tab::Models);
                true
            }
            "/compact" if rest.is_empty() && panel.can_compact() => {
                let panel = self.agent.as_mut().expect("active agent");
                panel.field.set_text("");
                panel.completion = composer::Completion::default();
                if panel.compact_session() {
                    self.flash(t!("agent-compact-started"));
                }
                true
            }
            "/fork" if rest.is_empty() && panel.can_fork() && panel.selected.is_some() => {
                let panel = self.agent.as_mut().expect("active agent");
                panel.field.set_text("");
                panel.completion = composer::Completion::default();
                panel.fork_current_session();
                true
            }
            "/plan" if panel.has_plan_control() => {
                if rest.is_empty() {
                    let panel = self.agent.as_mut().expect("active agent");
                    panel.field.set_text("");
                    panel.completion = composer::Completion::default();
                    if panel.toggle_plan_mode() {
                        let label = if panel.plan_mode() {
                            t!("agent-plan-mode-on")
                        } else {
                            t!("agent-plan-mode-off")
                        };
                        self.flash(label);
                    }
                    true
                } else {
                    let rest = rest.to_owned();
                    let panel = self.agent.as_mut().expect("active agent");
                    panel.set_plan_mode(true);
                    panel.field.set_text(&rest);
                    panel.field.set_caret(rest.len(), false);
                    panel.completion = composer::Completion::default();
                    false
                }
            }
            "/review" if panel.can_review() => {
                let branches = self.agent_review_branches(panel);
                let target = if rest.is_empty() {
                    winc_agent::ReviewTarget::UncommittedChanges
                } else if let Some(branch) = rest
                    .strip_prefix("base ")
                    .or_else(|| rest.strip_prefix("--base "))
                    .map(str::trim)
                    .filter(|b| !b.is_empty())
                {
                    winc_agent::ReviewTarget::BaseBranch(branch.to_owned())
                } else if branches.iter().any(|branch| branch == rest) {
                    winc_agent::ReviewTarget::BaseBranch(rest.to_owned())
                } else {
                    winc_agent::ReviewTarget::Custom(rest.to_owned())
                };
                let panel = self.agent.as_mut().expect("active agent");
                panel.field.set_text("");
                panel.completion = composer::Completion::default();
                panel.start_review(target);
                true
            }
            _ => false,
        }
    }

    fn agent_project_matches(&mut self) -> bool {
        let matches = self
            .agent
            .as_ref()
            .is_some_and(|panel| self.agent_matches_workspace(panel));
        if !matches {
            self.flash(t!("agent-project-changed"));
        }
        matches
    }

    pub(crate) fn agent_matches_workspace(&self, panel: &Panel) -> bool {
        match &self.editor.workspace {
            None => panel.standalone,
            Some(workspace) => {
                !panel.standalone
                    && panel.workspace_root.as_ref().or(panel.root.as_ref())
                        == Some(&workspace.root)
            }
        }
    }

    pub(crate) fn agent_rects(&self) -> PanelRects {
        self.agent
            .as_ref()
            .filter(|panel| panel.shown)
            .map_or(PanelRects::default(), |panel| panel.rects)
    }

    pub(super) fn agent_caption_controls(&self) -> impl Iterator<Item = Rect> + '_ {
        self.agent
            .iter()
            .chain(self.agent_peer.iter().filter(|_| self.agent_split))
            .filter(|panel| panel.shown && panel.rects.body.w > 0.0)
            .flat_map(|panel| {
                std::iter::once(panel.rects.divider).chain(panel.hits.iter().map(|(rect, _)| *rect))
            })
            .filter(|rect| rect.y < TOP_BAR_END)
    }

    pub(super) fn layout_agent(&mut self) {
        let available_width = self.agent_available_width();
        let git_full = self.git.panel.full && self.git_panel_shown();
        let Some(panel) = self.agent.as_mut().filter(|panel| panel.shown) else {
            return;
        };
        panel.rects = PanelRects::default();
        if git_full || !self.config.agent_enabled.unwrap_or(true) {
            return;
        }
        let layout = &mut self.layout;
        if panel.maximized {
            panel.rects.body = Rect::new(
                layout.editor.x,
                layout.top_bar.y,
                layout.editor.w,
                layout.editor.bottom() - layout.top_bar.y,
            );
            return;
        }
        let right = layout.editor.right();
        let max_width = (available_width * 0.8).floor();
        let preferred_width = if panel.width.is_finite() {
            panel.width
        } else {
            available_width * 0.5
        };
        let w = preferred_width.min(max_width).round();
        let left = right - w;
        let end = left - ISLAND_GAP;
        let top = layout.top_bar.y;
        let height = layout.editor.bottom() - top;
        panel.rects.body = Rect::new(left, top, w, height);
        let divider_top = layout.top_bar.y;
        panel.rects.divider = Rect::new(
            end,
            divider_top,
            ISLAND_GAP,
            layout.editor.bottom() - divider_top,
        );
        layout.editor.w = (end - layout.editor.x).max(0.0);
        layout.top_bar.w = (end - layout.top_bar.x).max(0.0);
        layout.tabs.w = layout.tabs.w.min((end - 8.0 - layout.tabs.x).max(0.0));
        layout.text.w = (end - layout.text.x).max(0.0);
        layout.search.w = layout.search.w.min((layout.editor.w - 48.0).max(0.0));
        if layout.search.h > 0.0 {
            layout.search.x = (end - layout.search.w - 18.0).max(layout.editor.x);
        }
        layout.picker.w = layout.picker.w.min((layout.editor.w - 48.0).max(0.0));
        if layout.picker.h > 0.0 {
            layout.picker.x = (layout.editor.x + (layout.editor.w - layout.picker.w) * 0.5).round();
        }
    }

    pub(in crate::app) fn agent_click(&mut self, x: f32, y: f32) -> bool {
        self.focus_agent_pane_at(x, y);
        let rects = self.agent_rects();
        if rects.divider.contains(x, y) {
            self.pointer.drag = Drag::AgentDivider {
                grab: x - rects.body.x,
            };
            return true;
        }
        if !rects.body.contains(x, y)
            || self.window_control_at(x, y).is_some()
            || self.resize_edge_at(x, y).is_some()
        {
            if let Some(panel) = &mut self.agent {
                let prompt_closed = panel.cancel_workspace_prompt();
                let overlay_closed = std::mem::take(&mut panel.permissions_open)
                    || std::mem::take(&mut panel.worktree_open);
                if prompt_closed || overlay_closed {
                    self.request_redraw();
                }
            }
            return false;
        }
        let Some(panel) = &mut self.agent else {
            return false;
        };
        if panel.workspace_prompt_open() {
            let hit = panel.hits.iter().find_map(|(rect, hit)| {
                if !rect.contains(x, y) {
                    return None;
                }
                match hit {
                    Hit::SelectWorktree(target) => Some(Hit::SelectWorktree(target.clone())),
                    Hit::CreateWorktree => Some(Hit::CreateWorktree),
                    Hit::WorkspacePromptConfirm => Some(Hit::WorkspacePromptConfirm),
                    Hit::WorkspacePromptCancel => Some(Hit::WorkspacePromptCancel),
                    _ => None,
                }
            });
            match hit {
                Some(Hit::SelectWorktree(target)) => self.choose_agent_worktree(target),
                Some(Hit::CreateWorktree) => self.create_agent_worktree(),
                Some(Hit::WorkspacePromptConfirm) => {
                    if panel.confirm_workspace_prompt() {
                        self.persist_agent_preferences();
                    }
                }
                Some(Hit::WorkspacePromptCancel) | None => {
                    panel.cancel_workspace_prompt();
                }
                _ => {}
            }
            self.request_redraw();
            return true;
        }
        if panel.permissions_open {
            panel.permissions_open = false;
            if let Some(hit) = panel.hits.iter().find_map(|(rect, hit)| match hit {
                Hit::SetPermissions(mode) if rect.contains(x, y) => {
                    Some(Hit::SetPermissions(*mode))
                }
                Hit::SetMode(mode) if rect.contains(x, y) => Some(Hit::SetMode(mode.clone())),
                _ => None,
            }) {
                match hit {
                    Hit::SetPermissions(mode) => {
                        panel.permissions = mode;
                        self.update_state(move |state| state.agent_permissions = mode);
                    }
                    Hit::SetMode(mode) => {
                        panel.choose_mode(mode);
                        self.persist_agent_preferences();
                    }
                    _ => {}
                }
            }
            self.request_redraw();
            return true;
        }
        if panel.worktree_open {
            panel.worktree_open = false;
            if let Some(hit) = panel.hits.iter().find_map(|(rect, hit)| match hit {
                Hit::SelectWorktree(target) if rect.contains(x, y) => {
                    Some(Hit::SelectWorktree(target.clone()))
                }
                Hit::CreateWorktree if rect.contains(x, y) => Some(Hit::CreateWorktree),
                _ => None,
            }) {
                match hit {
                    Hit::SelectWorktree(target) => self.choose_agent_worktree(target),
                    Hit::CreateWorktree => self.create_agent_worktree(),
                    _ => {}
                }
            }
            self.request_redraw();
            return true;
        }
        if panel.field.view.area.contains(x, y) {
            panel.clear_history_focus();
            if let Some(elicit) = panel.elicitation_mut() {
                elicit.focused_field = None;
            }
            panel.selection = None;
            self.focus = Focus::Agent;
            self.click_field(x, y);
        } else if let Some(hit) = panel
            .hits
            .iter()
            .find_map(|(rect, hit)| rect.contains(x, y).then(|| hit.clone()))
        {
            if !matches!(
                hit,
                Hit::HistorySearchFocus | Hit::HistoryRenameFocus | Hit::StartRenameSession(_)
            ) {
                panel.clear_history_focus();
            }
            match hit {
                Hit::New => {
                    if self.agent_project_matches() {
                        self.agent
                            .as_mut()
                            .expect("panel in hit area")
                            .new_conversation(false);
                    }
                }
                Hit::Close => self.toggle_agent(),
                Hit::Split => self.toggle_agent_split(),
                Hit::Maximize => {
                    panel.maximized = !panel.maximized;
                    self.relayout();
                    self.request_redraw();
                }
                Hit::Send => self.agent_send(),
                Hit::QueueDelete(index) => {
                    if let Some(session) = panel.current_mut() {
                        session.queue.remove(index);
                    }
                }
                Hit::QueueSend(index) => {
                    if let Some(id) = panel.selected.clone() {
                        panel.send_queued(&id, index, true);
                    }
                }
                Hit::QueueEdit(index) => {
                    if !panel.editing_queue() {
                        let previous = panel.draft_message();
                        if let Some(session) = panel.current_mut()
                            && let Some(draft) = session.queue.remove(index)
                        {
                            session.editing = Some((index, previous));
                            panel.put_draft(draft);
                            self.focus = Focus::Agent;
                        }
                    }
                }
                Hit::Complete(index) => self.agent_complete(index),
                Hit::Stop => panel.stop(),
                Hit::Retry => {
                    if panel.connection != Connection::Connecting && !panel.any_active() {
                        self.connect_agent();
                    }
                }
                Hit::CopyMessage(index) => {
                    if let Some(chat) = panel.transcript()
                        && let Some(local) = index.checked_sub(chat.first)
                        && let Some(card) = chat.cards.get(local)
                    {
                        let text = chat.full_card_text(card);
                        self.set_clipboard(text, false);
                    }
                }
                Hit::CopyCode(text) => self.set_clipboard(text.to_string(), false),
                Hit::Follow => {
                    if let Some(session) = panel.current_mut() {
                        session.flush_stream();
                        session.transcript.follow();
                    }
                }
                Hit::CopyApproval => {
                    if let Some(approval) = panel.approval() {
                        let text = approval.details.clone();
                        self.set_clipboard(text, false);
                    }
                }
                Hit::Expand(index) => {
                    if let Some(card) = panel.transcript().and_then(|chat| chat.card_mut(index)) {
                        card.expanded = !card.expanded;
                    }
                }
                Hit::ToggleProcess(index) => {
                    panel.selection = None;
                    if let Some(card) = panel.transcript().and_then(|chat| chat.card_mut(index))
                        && let Some(summary) = card.process_summary
                    {
                        card.process_expanded = Some(!summary.expanded);
                    }
                }
                Hit::ScrollTable(card, section, table, pixels) => {
                    if let Some(layout) = panel
                        .transcript()
                        .and_then(|chat| chat.card_mut(card))
                        .and_then(|card| card.layout.as_mut())
                    {
                        layout.scroll_table(section, table, pixels);
                    }
                }
                Hit::Detach(index) => panel.remove_attachment(index),
                Hit::RemoveImage(index) => panel.remove_image(index),
                Hit::StartReview(target) => {
                    panel.start_review(target);
                }
                Hit::Compact => {
                    if panel.compact_session() {
                        self.flash(t!("agent-compact-started"));
                    }
                }
                Hit::RevertAll => self.agent_revert_all(),
                Hit::RevertFile(path) => {
                    let turn = panel.current().and_then(|s| s.change_turn.clone());
                    self.agent_revert_files(vec![path], turn);
                }
                Hit::HistorySearchFocus => {
                    panel.focus_history_filter();
                    self.focus = Focus::Agent;
                    self.click_field(x, y);
                }
                Hit::HistorySearchClear => {
                    panel.clear_history_filter();
                    self.focus = Focus::Agent;
                }
                Hit::HistoryRenameFocus => {
                    self.focus = Focus::Agent;
                    self.click_field(x, y);
                }
                Hit::StartRenameSession(id) => {
                    panel.start_rename_session(id);
                    self.focus = Focus::Agent;
                }
                Hit::ArchiveSession(id) => {
                    if panel.pending(&id) {
                        self.flash(t!("agent-archive-busy"));
                    } else {
                        panel.archive_session(id);
                    }
                }
                Hit::ForkSession(id) => {
                    panel.fork_session(id);
                }
                Hit::TogglePermissions => {
                    panel.worktree_open = false;
                    panel.permissions_open = true;
                    self.focus = Focus::Agent;
                }
                Hit::SetPermissions(_) | Hit::SetMode(_) => {}
                Hit::ToggleWorktrees => {
                    panel.permissions_open = false;
                    panel.worktree_open = true;
                    self.focus = Focus::Agent;
                    self.refresh_agent_worktrees();
                }
                Hit::SelectWorktree(target) => self.choose_agent_worktree(target),
                Hit::CreateWorktree => self.create_agent_worktree(),
                Hit::ElicitSelect(field, value) => {
                    if let Some(elicit) = panel.elicitation_mut() {
                        elicit.select_single(field, value);
                    }
                }
                Hit::ElicitToggle(field, value) => {
                    if let Some(elicit) = panel.elicitation_mut() {
                        elicit.toggle_multi(field, value);
                    }
                }
                Hit::ElicitBool(field) => {
                    if let Some(elicit) = panel.elicitation_mut() {
                        elicit.toggle_bool(field);
                    }
                }
                Hit::ElicitFocusField(field) => {
                    if let Some(elicit) = panel.elicitation_mut()
                        && field < elicit.texts.len()
                    {
                        elicit.focused_field = Some(field);
                        self.focus = Focus::Agent;
                        self.click_field(x, y);
                    }
                }
                Hit::ElicitSubmit => panel.submit_elicitation(),
                Hit::ElicitDecline => panel.respond_elicitation(ElicitationResponse::Decline),
                Hit::ElicitCancel => panel.respond_elicitation(ElicitationResponse::Cancel),
                Hit::ChooseBackend(backend) => self.choose_agent_backend(backend),
                Hit::Show(tab) => panel.show_tab(if panel.tab == tab { Tab::Chat } else { tab }),
                Hit::ChooseSession(id) => panel.choose(id),
                Hit::ChooseModel(id) => panel.choose_model(id),
                Hit::ChooseEffort(effort) => panel.choose_effort(effort),
                Hit::More => panel.next_page(),
                Hit::Older => panel.load_older(),
                Hit::WorkspacePromptConfirm | Hit::WorkspacePromptCancel => {}
                Hit::SwitchProject => {
                    if !panel.any_active() {
                        self.connect_agent();
                    }
                }
                Hit::Open(link, diff) => self.agent_open_link(link, diff),
                Hit::Decide(approval, decision) => {
                    panel.submit(Command::Approve { approval, decision });
                }
            }
            self.persist_agent_preferences();
        } else if y < TOP_BAR_END {
            return false;
        } else if let Some((card, point, words, paragraphs, section_len)) = panel
            .text_hits
            .iter()
            .find(|hit| hit.rect.contains(x, y))
            .map(|hit| {
                (
                    hit.card,
                    hit.position(x),
                    hit.words.clone(),
                    hit.paragraphs.clone(),
                    hit.section_len,
                )
            })
        {
            let clicks = self.click_count(x, y);
            let (anchor, head) =
                expanded_text_selection(point, clicks, &words, &paragraphs, section_len);
            let panel = self.agent.as_mut().expect("agent hit area");
            panel.selection = Some(TextSelection { card, anchor, head });
            self.focus = Focus::Agent;
            self.pointer.drag = if clicks == 1 {
                Drag::AgentText
            } else {
                Drag::None
            };
        } else {
            panel.clear_history_focus();
            panel.selection = None;
        }
        self.request_redraw();
        true
    }

    pub(in crate::app) fn drag_agent_text(&mut self, x: f32, y: f32) {
        let Some(panel) = &mut self.agent else { return };
        let Some(selection) = &mut panel.selection else {
            return;
        };
        let distance = |value: f32, start: f32, end: f32| (start - value).max(value - end).max(0.0);
        if let Some(hit) = panel
            .text_hits
            .iter()
            .filter(|hit| hit.card == selection.card)
            .min_by(|a, b| {
                let score = |hit: &TextHit| {
                    (
                        (y - hit.rect.y - hit.rect.h * 0.5).abs(),
                        distance(x, hit.rect.x, hit.rect.right()),
                    )
                };
                let a = score(a);
                let b = score(b);
                a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
            })
        {
            selection.head = hit.position(x);
            self.request_redraw();
        }
    }

    pub(super) fn copy_agent_text(&mut self) -> bool {
        let Some(panel) = &mut self.agent else {
            return false;
        };
        let Some(selection) = panel.selection.filter(|s| s.anchor != s.head) else {
            return false;
        };
        let Some(layout) = panel
            .transcript()
            .and_then(|chat| chat.card_mut(selection.card))
            .and_then(|card| card.layout.as_ref())
        else {
            return false;
        };
        let text = layout.selected_text(selection);
        if text.is_empty() {
            return false;
        }
        self.set_clipboard(text, false);
        true
    }

    pub(in crate::app) fn resize_agent(&mut self, x: f32, grab: f32) {
        let max_width = (self.agent_available_width() * 0.8).floor();
        if let Some(panel) = &mut self.agent {
            panel.width =
                (panel.rects.body.right() - x + grab).clamp(MIN_WIDTH.min(max_width), max_width);
            self.relayout();
            self.request_redraw();
        }
    }

    fn agent_available_width(&self) -> f32 {
        let left = (self.layout.sidebar.right() + ISLAND_GAP).max(ISLAND_MARGIN);
        (self.layout.window.right() - ISLAND_MARGIN - left).max(0.0)
    }

    pub(in crate::app) fn sync_agent_preferences(&mut self) {
        let sync_panel = |panel: &mut Panel, state: &winc_config::State| {
            if !panel.preferences_dirty {
                panel.apply_saved_preferences(state);
            }
            for parked in panel.parked_backends.values_mut() {
                if !parked.preferences_dirty {
                    parked.apply_saved_preferences(state);
                }
            }
        };
        if let Some(panel) = &mut self.agent {
            sync_panel(panel, &self.state);
        }
        if let Some(peer) = &mut self.agent_peer {
            sync_panel(peer, &self.state);
        }
    }

    pub(in crate::app) fn persist_agent_preferences(&mut self) {
        let mut updates = Vec::new();
        let collect =
            |panel: &mut Panel, updates: &mut Vec<(String, winc_config::AgentPreferences)>| {
                if std::mem::take(&mut panel.preferences_dirty) {
                    updates.push((
                        panel.backend.key().to_owned(),
                        panel.saved_preferences.clone(),
                    ));
                }
                for parked in panel.parked_backends.values_mut() {
                    if std::mem::take(&mut parked.preferences_dirty) {
                        updates.push((
                            parked.backend.key().to_owned(),
                            parked.saved_preferences.clone(),
                        ));
                    }
                }
            };
        if let Some(panel) = &mut self.agent {
            collect(panel, &mut updates);
        }
        if let Some(peer) = &mut self.agent_peer {
            collect(peer, &mut updates);
        }
        if updates.is_empty() {
            return;
        }
        self.update_state(move |state| {
            for (key, prefs) in updates {
                if prefs.is_empty() {
                    state.agent_preferences.remove(&key);
                } else {
                    state.agent_preferences.insert(key, prefs);
                }
            }
        });
        self.sync_agent_preferences();
    }

    fn choose_agent_backend(&mut self, backend: Backend) {
        self.persist_agent_preferences();
        let Some(panel) = self.agent.as_mut() else {
            return;
        };
        if panel.backend == backend {
            panel.show_tab(Tab::Chat);
            return;
        }
        if panel.backend_switch_blocked() {
            return;
        }

        let mut parked = std::mem::take(&mut panel.parked_backends);
        let mut next = parked.remove(&backend).unwrap_or_else(|| {
            let mut next = Box::new(Panel::new());
            next.backend = backend;
            next
        });
        next.permissions = self.state.agent_permissions;
        next.apply_saved_preferences(&self.state);
        next.rects = panel.rects;
        next.shown = panel.shown;
        next.width = panel.width;
        next.maximized = panel.maximized;
        next.workspace_root = panel.workspace_root.clone();
        next.git_repo = panel.git_repo.clone();
        next.selected_worktree = panel.selected_worktree.clone();
        next.worktrees = panel.worktrees.clone();
        next.worktree_creating = panel.worktree_creating;
        next.worktree_open = false;
        next.show_tab(Tab::Chat);
        panel.show_tab(Tab::Chat);
        let old = std::mem::replace(panel, next);
        parked.insert(old.backend, old);
        panel.parked_backends = parked;
        let expected_root = panel
            .selected_worktree
            .as_ref()
            .or(panel.workspace_root.as_ref());
        let reconnect =
            panel.provider.is_none() || (!panel.standalone && panel.root.as_ref() != expected_root);
        if reconnect
            || !self
                .agent
                .as_ref()
                .is_some_and(|panel| self.agent_matches_workspace(panel))
        {
            self.connect_agent();
        } else {
            self.poll_agent();
        }
        self.request_redraw();
    }

    pub(super) fn refresh_agent_worktrees(&mut self) {
        let Some(repo) = self.agent.as_ref().and_then(|panel| panel.git_repo.clone()) else {
            return;
        };
        if self.link.proxy.is_none() && self.git.tool.get().is_none() {
            // In unit tests without a running event loop, only spawn git if a tool was explicitly
            // configured or avoid slowing down unrelated snapshot tests.
            return;
        }
        let sender = self.agent_worktrees.sender.clone();
        self.spawn_git(UserEvent::AgentWorktrees, move |tool| {
            let worktrees = match tool {
                Ok(git) if git.reaches(&repo) => {
                    let cancel = winc_editor::format::Cancel::default();
                    Ok(git.worktrees(&repo, &cancel).unwrap_or_default())
                }
                _ => Err(()),
            };
            let _ = sender.send(WorktreeOutcome::Listed { repo, worktrees });
        });
    }

    pub(crate) fn choose_agent_worktree(&mut self, target: Option<PathBuf>) {
        let Some(panel) = self.agent.as_mut() else {
            return;
        };
        if panel.selected_worktree == target {
            return;
        }
        if panel.any_active() {
            self.flash(t!("agent-worktree-busy"));
            return;
        }
        panel.selected_worktree = target;
        panel.worktree_open = false;
        self.connect_agent();
        self.request_redraw();
    }

    fn create_agent_worktree(&mut self) {
        let Some(panel) = self.agent.as_mut() else {
            return;
        };
        if panel.worktree_creating {
            return;
        }
        if panel.any_active() {
            self.flash(t!("agent-worktree-busy"));
            return;
        }
        let Some(repo) = panel.git_repo.clone() else {
            return;
        };
        panel.worktree_creating = true;
        panel.worktree_open = false;
        let pane_right = self.agent_focus_right;
        let sender = self.agent_worktrees.sender.clone();
        let worktree_root = self.config.git_worktree_root.clone();
        let copy_globs = self.config.git_worktree_copy.clone();
        let trusted_fp = self.state.trusted_repo(&repo);
        self.spawn_git(UserEvent::AgentWorktrees, move |tool| {
            let result = (|| -> Result<(PathBuf, Vec<winc_editor::git::Worktree>), String> {
                let git = tool.map_err(|e| e.to_string())?;
                if !git.reaches(&repo) {
                    return Err(winc_editor::git::Unavailable::NotInstalled.to_string());
                }
                if let Some(fp) = trusted_fp {
                    git.trust(&repo, fp);
                }
                let cancel = winc_editor::format::Cancel::default();
                let existing = git.worktrees(&repo, &cancel).unwrap_or_default();
                let branches = git.branches(&repo, &cancel).unwrap_or_default();
                let main = existing
                    .first()
                    .map(|w| w.path.as_path())
                    .unwrap_or(repo.as_path());
                let branch = next_agent_worktree_branch(&branches, &existing);
                let home = winc_editor::wsl::home_dir(main);
                let dir = winc_editor::git::worktree_dir(
                    main,
                    worktree_root.as_deref(),
                    home.as_deref(),
                    &branch,
                );
                let target = winc_editor::host::arg(&repo, &dir);
                git.operate(
                    &repo,
                    &[
                        "worktree",
                        "add",
                        "-b",
                        &branch,
                        "--end-of-options",
                        &target,
                    ],
                )?;
                let _ = git.copy_ignored(&repo, &dir, &copy_globs, &cancel);
                let refreshed = git.worktrees(&repo, &cancel).unwrap_or_default();
                let dir = winc_config::files::canonicalize(&dir).unwrap_or(dir);
                let path = refreshed
                    .iter()
                    .find(|w| w.branch() == Some(branch.as_str()))
                    .map(|w| w.path.clone())
                    .unwrap_or(dir);
                Ok((path, refreshed))
            })();
            let _ = sender.send(WorktreeOutcome::Created {
                repo,
                pane_right,
                result,
            });
        });
        self.request_redraw();
    }

    pub(in crate::app) fn poll_agent_worktrees(&mut self) {
        let mut outcomes = Vec::new();
        while let Ok(outcome) = self.agent_worktrees.receiver.try_recv() {
            outcomes.push(outcome);
        }
        if outcomes.is_empty() {
            return;
        }
        let apply_list =
            |panel: &mut Panel,
             repo: &Path,
             worktrees: &Result<Vec<winc_editor::git::Worktree>, ()>| {
                if panel.git_repo.as_deref() == Some(repo) {
                    match worktrees {
                        Ok(list) => panel.worktrees = list.clone(),
                        Err(()) => {
                            panel.git_repo = None;
                            panel.selected_worktree = None;
                            panel.worktrees.clear();
                            panel.worktree_open = false;
                            panel.worktree_creating = false;
                        }
                    }
                }
                for parked in panel.parked_backends.values_mut() {
                    if parked.git_repo.as_deref() == Some(repo) {
                        match worktrees {
                            Ok(list) => parked.worktrees = list.clone(),
                            Err(()) => {
                                parked.git_repo = None;
                                parked.selected_worktree = None;
                                parked.worktrees.clear();
                            }
                        }
                    }
                }
            };
        for outcome in outcomes {
            match outcome {
                WorktreeOutcome::Listed { repo, worktrees } => {
                    if let Some(panel) = &mut self.agent {
                        apply_list(panel, &repo, &worktrees);
                    }
                    if let Some(peer) = &mut self.agent_peer {
                        apply_list(peer, &repo, &worktrees);
                    }
                }
                WorktreeOutcome::Created {
                    repo,
                    pane_right,
                    result,
                } => {
                    let is_focused = pane_right == self.agent_focus_right;
                    if !is_focused && self.agent_peer.is_some() {
                        self.swap_agent_panes();
                    }
                    if let Some(panel) = &mut self.agent {
                        panel.worktree_creating = false;
                    }
                    match result {
                        Ok((path, list)) => {
                            let ok_list = Ok(list);
                            if let Some(panel) = &mut self.agent {
                                apply_list(panel, &repo, &ok_list);
                            }
                            if let Some(peer) = &mut self.agent_peer {
                                apply_list(peer, &repo, &ok_list);
                            }
                            if self.agent.as_ref().and_then(|p| p.git_repo.as_deref())
                                == Some(repo.as_path())
                            {
                                self.choose_agent_worktree(Some(path));
                            }
                            if self.git.root.as_deref() == Some(repo.as_path()) {
                                self.git_refresh();
                            }
                        }
                        Err(error) => {
                            let message =
                                t!("agent-worktree-create-failed", error = error.as_str());
                            self.flash(message);
                        }
                    }
                    if !is_focused && self.agent_peer.is_some() {
                        self.swap_agent_panes();
                    }
                }
            }
        }
        self.request_redraw();
    }

    fn swap_agent_panes(&mut self) {
        if let (Some(active), Some(peer)) = (&mut self.agent, &mut self.agent_peer) {
            peer.rects = active.rects;
            peer.shown = active.shown;
            peer.width = active.width;
            peer.maximized = active.maximized;
        }
        std::mem::swap(&mut self.agent, &mut self.agent_peer);
        self.agent_focus_right = !self.agent_focus_right;
    }

    fn toggle_agent_split(&mut self) {
        if self.agent_split
            && let Some(panel) = &mut self.agent
        {
            panel.width = ((panel.rects.body.w - 1.0) * 0.5).max(0.0).round();
            panel.maximized = false;
        }
        if self.agent_peer.is_none() {
            let mut peer = Box::new(Panel::new());
            if let Some(active) = &self.agent {
                peer.permissions = active.permissions;
                peer.backend = active.backend;
            }
            peer.workspace_prompt_required = true;
            peer.apply_saved_preferences(&self.state);
            self.agent_peer = Some(peer);
            self.swap_agent_panes();
            self.connect_agent();
            self.swap_agent_panes();
        }
        self.agent_split = !self.agent_split;
        self.relayout();
        self.request_redraw();
    }

    fn focus_agent_pane_at(&mut self, x: f32, y: f32) {
        let body = self.agent_rects().body;
        if self.agent_split
            && body.contains(x, y)
            && (x >= body.x + body.w * 0.5) != self.agent_focus_right
        {
            self.swap_agent_panes();
            self.focus = Focus::Agent;
            self.request_redraw();
        }
    }

    pub(in crate::app) fn scroll_agent(&mut self, x: f32, y: f32, pixels: f32) -> bool {
        self.focus_agent_pane_at(x, y);
        if !self.agent_rects().body.contains(x, y) {
            return false;
        }
        let animations_on = self.animations_on();
        if let Some(panel) = &mut self.agent {
            if panel.workspace_prompt_open() {
                panel.scroll_workspace_prompt(pixels);
                self.request_redraw();
                return true;
            }
            if panel.queue_viewport.contains(x, y) {
                panel.queue_scroll = (panel.queue_scroll + pixels).max(0.0);
            } else if panel.field.view.area.contains(x, y) {
                panel.field.wheel_scroll(pixels);
            } else if panel.viewport.contains(x, y) {
                panel.scroll_viewport(pixels);
                if pixels != 0.0 {
                    panel.reveal_scrollbar(Instant::now(), animations_on);
                }
            }
            self.request_redraw();
        }
        true
    }
}
