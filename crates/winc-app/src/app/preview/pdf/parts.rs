//! 整页位图按内存上限缩小，另以显示分辨率绘制视口附近的部分。

use super::*;
use cpui_render::Frame;
use winc_preview::pdf::MAX_SIDE;

/// 整页位图和局部位图各自的像素数上限，约占 68 MB。
const MAX_PAGE_PIXELS: f64 = 17_000_000.0;

/// 按原比例取两个边长和像素总数都在上限内的最大整页尺寸。
pub(crate) fn bitmap_size(width: u32, height: u32) -> (u32, u32) {
    let (w, h) = (f64::from(width), f64::from(height));
    if width.max(height) <= MAX_SIDE && w * h <= MAX_PAGE_PIXELS {
        return (width, height);
    }
    let scale = (MAX_PAGE_PIXELS / (w * h))
        .sqrt()
        .min(f64::from(MAX_SIDE) / w.max(h));
    (
        (w * scale).floor().max(1.) as u32,
        (h * scale).floor().max(1.) as u32,
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Kind {
    Page,
    Thumb,
    Part([u32; 4]),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Request {
    pub page: usize,
    pub size: (u32, u32),
    pub kind: Kind,
    pub dark: Option<DarkTheme>,
}

impl Request {
    pub(super) fn region(self) -> [u32; 4] {
        match self.kind {
            Kind::Part(region) => region,
            _ => [0, 0, self.size.0, self.size.1],
        }
    }

    fn covers(self, size: (u32, u32), [left, top, right, bottom]: [u32; 4]) -> bool {
        let [x, y, w, h] = self.region();
        self.size == size && x <= left && y <= top && x + w >= right && y + h >= bottom
    }
}

/// 视口跨出已渲染区域后，在下一张位图就绪之前继续显示旧图。
pub(super) struct Part {
    target: Request,
    ready: Option<(Request, Arc<Pixels>)>,
    seen: bool,
}

impl Part {
    fn draw(&self, frame: &mut Frame<'_>, page: Rect, body: Rect) {
        let Some((request, pixels)) = &self.ready else {
            return;
        };
        let [x, y, w, h] = request.region();
        let scale = frame.scale();
        // 相对整页取整后的物理原点定位，过渡期间两端按同一比例取整。
        let edge = |at: u32, total: u32, span: f32, start: f32| {
            let offset = f64::from(at) * f64::from((span * scale).round()) / f64::from(total);
            ((start * scale).round() + offset.round() as f32) / scale
        };
        let left = |at| edge(at, request.size.0, page.w, page.x);
        let top = |at| edge(at, request.size.1, page.h, page.y);
        let rect = Rect::new(left(x), top(y), left(x + w) - left(x), top(y + h) - top(y));
        frame.pixels_scaled(rect, w, h, &pixels.rgba, body);
    }
}

impl PdfPreview {
    /// 局部位图与进行中的请求均按覆盖范围复用。超大视口分段绘制。
    pub(crate) fn draw_parts(
        &mut self,
        frame: &mut Frame<'_>,
        index: usize,
        page: Rect,
        body: Rect,
        size: (u32, u32),
    ) {
        let scale = frame.scale();
        let bounds = |start: f32, end: f32, origin: f32, limit: u32| {
            let origin = (origin * scale).round();
            let first = ((start * scale).floor() - origin) as u32;
            let last = ((end * scale).ceil() - origin) as u32;
            (first, last.min(limit))
        };
        let parts = self.parts.entry(index).or_default();
        if self.zoom_motion.is_none() && !self.reopening {
            let (x0, x1) = bounds(body.x, body.right(), page.x, size.0);
            let (y0, y1) = bounds(body.y, body.bottom(), page.y, size.1);
            // 每边预留 64 个逻辑像素，含余量的区域不超过 4096 × 4096。
            let margin = (64. * scale).ceil().min(512.) as u32;
            let step = 4096 - margin * 2;
            let mut count = 0;
            for y in (y0..y1).step_by(step as usize) {
                for x in (x0..x1).step_by(step as usize) {
                    let right = x.saturating_add(step).min(x1);
                    let bottom = y.saturating_add(step).min(y1);
                    let visible = [x, y, right, bottom];
                    let a = x.saturating_sub(margin);
                    let b = y.saturating_sub(margin);
                    let region = [
                        a,
                        b,
                        right.saturating_add(margin).min(size.0) - a,
                        bottom.saturating_add(margin).min(size.1) - b,
                    ];
                    let target = Request {
                        page: index,
                        size,
                        kind: Kind::Part(region),
                        dark: self.dark_theme,
                    };
                    if let Some(part) = parts.get_mut(count) {
                        if let Some((ready, _)) = &part.ready
                            && ready.covers(size, visible)
                        {
                            part.target = *ready;
                        } else if !part.target.covers(size, visible) {
                            part.target = target;
                        }
                    } else {
                        parts.push(Part {
                            target,
                            ready: None,
                            seen: true,
                        });
                    }
                    count += 1;
                }
            }
            parts.truncate(count);
        }
        for part in parts {
            part.seen = true;
            part.draw(frame, page, body);
        }
    }

    pub(super) fn accept_part(&mut self, request: Request, pixels: Arc<Pixels>) {
        if let Some(parts) = self.parts.get_mut(&request.page)
            && let Some(part) = parts.iter_mut().find(|p| p.target == request)
        {
            part.ready = Some((request, pixels));
        }
    }

    /// 整页渲染失败时供正文显示的原因。
    pub(crate) fn page_failure(&self, page: usize, size: (u32, u32)) -> Option<&str> {
        self.failed
            .get(&Request {
                page,
                size,
                kind: Kind::Page,
                dark: self.dark_theme,
            })
            .map(String::as_str)
    }

    pub(super) fn retain_visible_parts(&mut self) {
        self.parts.retain(|_, parts| {
            parts.retain_mut(|p| std::mem::take(&mut p.seen));
            !parts.is_empty()
        });
    }

    /// 按正文、局部和缩略图的次序提交缺少的位图，移除已经离开视口的请求。
    pub(super) fn queue_bitmaps(
        &mut self,
        pages: &[(usize, u32, u32)],
        thumbs: &[(usize, u32, u32)],
    ) {
        let dark = self.dark_theme;
        let whole = |&(page, w, h): &(usize, u32, u32), kind| Request {
            page,
            size: (w, h),
            kind,
            dark,
        };
        let all = pages
            .iter()
            .map(|p| whole(p, Kind::Page))
            .chain(
                pages
                    .iter()
                    .flat_map(|(i, ..)| self.parts.get(i).into_iter().flatten())
                    .filter(|p| {
                        self.zoom_motion.is_none()
                            && p.ready.as_ref().is_none_or(|(r, _)| *r != p.target)
                    })
                    .map(|p| p.target),
            )
            .chain(thumbs.iter().map(|t| whole(t, Kind::Thumb)));
        let mut wanted = self.wanted.lock().unwrap_or_else(PoisonError::into_inner);
        wanted.clear();
        for (rank, r) in all.clone().enumerate() {
            wanted.insert(r, rank);
        }
        self.requested.retain(|r| wanted.contains_key(r));
        self.failed.retain(|r, _| wanted.contains_key(r));
        drop(wanted);
        let Some(sender) = &self.requests else { return };
        for request in all {
            let cached = match request.kind {
                Kind::Page => self.rendered.get(&request.page),
                Kind::Thumb => self.thumbs.get(&request.page),
                Kind::Part(_) => None,
            };
            if cached.is_some_and(|p| (p.width, p.height) == request.size)
                || self.failed.contains_key(&request)
                || self.requested.contains(&request)
            {
                continue;
            }
            if sender.send(request).is_ok() {
                self.requested.insert(request);
            }
        }
    }
}
