use super::*;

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
    pub(crate) process_collapse: Option<super::animation::Clock>,
    pub(crate) process_expanded: Option<bool>,
    pub(crate) turn_finished: bool,
    pub(crate) turn_elapsed: Option<Duration>,
    pub(crate) dirty: bool,
    pub(crate) layout: Option<crate::view::agent::CardLayout>,
}

impl Card {
    pub(crate) fn new(turn: TurnKey, item: Item, done: bool) -> Self {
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

    pub(crate) fn is_process(&self) -> bool {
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
    pub(crate) png: std::sync::Arc<[u8]>,
    pub(crate) preview: winc_preview::image::Pixels,
}

pub(crate) struct Submission {
    pub(crate) queued: bool,
    pub(crate) id: u64,
    pub(crate) steer: bool,
    pub(crate) text: String,
    pub(crate) attachments: Vec<std::rc::Rc<editor::Attachment>>,
    pub(crate) images: Vec<std::rc::Rc<DraftImage>>,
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
    pub(crate) fn position(&self, x: f32) -> TextPoint {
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

pub(crate) fn expanded_text_selection(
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
                point.offset.checked_sub(1).and_then(|at| {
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

pub(crate) struct BufferedDelta {
    pub(crate) turn: TurnKey,
    pub(crate) id: String,
    pub(crate) kind: DeltaKind,
    pub(crate) text: String,
    pub(crate) offset: usize,
}

impl BufferedDelta {
    pub(crate) fn remaining(&self) -> &str {
        &self.text[self.offset..]
    }

    pub(crate) fn remaining_len(&self) -> usize {
        self.text.len().saturating_sub(self.offset)
    }
}

pub(crate) struct Transcript {
    pub(crate) cards: VecDeque<Card>,
    pub(crate) indices: HashMap<(TurnKey, String), usize>,
    pub(crate) bytes: usize,
    pub(crate) first: usize,
    pub(crate) anchor: Option<(usize, f32)>,
    pub(crate) follow_pos: Option<(usize, f32)>,
    pub(crate) follow_layout: Option<(f32, f32)>,
    pub(crate) follow_last_tick: Option<Instant>,
    pub(crate) follow_smooth: bool,
    pub(crate) follow_animating: bool,
    pub(crate) unread: bool,
    pub(crate) laid: std::ops::Range<usize>,
    pub(crate) process_animating: bool,
    pub(crate) stream_queue: VecDeque<BufferedDelta>,
    pub(crate) stream_bytes: usize,
    pub(crate) stream_last_tick: Option<Instant>,
    pub(crate) stream_budget: f32,
    pub(crate) stream_hold: Option<stream::HoldState>,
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

    pub(crate) fn pop_front(&mut self) -> Option<Card> {
        let card = self.cards.pop_front()?;
        self.first += 1;
        self.bytes -= card.item.text.len() + card.item.output.len();
        self.indices
            .remove(&(card.turn.clone(), card.item.id.clone()));
        Some(card)
    }

    pub(crate) fn clear(&mut self) {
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

    pub(crate) fn has_buffered_message(&self, turn: &TurnKey) -> bool {
        self.stream_queue.iter().any(|entry| {
            &entry.turn == turn
                && match entry.kind {
                    DeltaKind::Message => !entry.remaining().trim().is_empty(),
                    DeltaKind::Commentary | DeltaKind::Plan | DeltaKind::Output => true,
                }
        })
    }

    pub(crate) fn full_card_text(&self, card: &Card) -> String {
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

    pub(crate) fn apply_delta(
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

    pub(crate) fn enqueue_delta(
        &mut self,
        turn: TurnKey,
        id: String,
        kind: DeltaKind,
        text: String,
    ) {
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

    pub(crate) fn stream_backlog_cols(&self) -> f32 {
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

    pub(crate) fn advance_stream(&mut self, now: Instant, finished_turn: Option<&TurnKey>) -> bool {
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

    pub(crate) fn flush_stream(&mut self, finished_turn: Option<&TurnKey>) -> bool {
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

    pub(crate) fn flush_stream_matching(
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

    pub(crate) fn reconcile_buffered_item(&mut self, turn: &TurnKey, item: &mut Item) -> bool {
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

    pub(crate) fn push(&mut self, card: Card) {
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

    pub(crate) fn prepend(&mut self, turns: Vec<winc_agent::Turn>) -> bool {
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

    pub(crate) fn update(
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

    pub(crate) fn card_mut(&mut self, ordinal: usize) -> Option<&mut Card> {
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
