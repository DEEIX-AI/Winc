//! 以原始页高的前缀和定位视口，缩放时保留指针所指的页内位置。

use std::cell::Cell;

use super::mapping::Point;
use super::*;
use crate::app::preview::images;
use crate::app::preview::pdf::{GAP, MAX_PAGE_WIDTH, ZOOMS};

const PAD: f64 = 32.0;

#[derive(Clone, Copy)]
pub(super) struct Page {
    pub width: f64,
    pub height: f64,
    before: f64,
    /// 图块画好之前的底色，未提供时为白色。
    pub background: Option<SpanColor>,
}

/// 书签随排版结果更新，阅读位置按视口的缩放比例和纵坐标缓存。
pub(super) struct Outline {
    pub items: Arc<[OutlineItem]>,
    reached: Cell<Option<(f64, f64, Option<usize>)>>,
}

impl Outline {
    fn read(value: &Json, pages: &[Page]) -> Option<Self> {
        let entries = value.as_array()?;
        let integer = |v: &Json| v.as_number().filter(|n| n.fract() == 0.);
        let mut items = Vec::with_capacity(entries.len().min(OUTLINE_ITEMS));
        let mut next = 0;
        for entry in entries.iter().take(OUTLINE_ITEMS) {
            let level = integer(entry.get("level")?)?.clamp(0., next as f64) as usize;
            next = (level + 1).min(OUTLINE_DEPTH);
            let title = messages::plain(entry.get("title")?.as_str()?, OUTLINE_TITLE, false);
            let page = match entry.get("page") {
                None | Some(Json::Null) => None,
                Some(n) => {
                    let i = integer(n)?;
                    (0.0..pages.len() as f64).contains(&i).then_some(i as usize)
                }
            };
            let top = match entry.get("y") {
                None | Some(Json::Null) => None,
                Some(y) => {
                    let y = y.as_number().filter(|n| n.is_finite())?;
                    page.map(|i| (y / pages[i].height).clamp(0., 1.) as f32)
                }
            };
            items.push(OutlineItem {
                title,
                level,
                page,
                top,
            });
        }
        Some(Self {
            items: items.into(),
            reached: Cell::new(None),
        })
    }

    /// 以跳转的上边距判定读到的最后一项，滚到底时计入视口内的全部书签。
    pub(super) fn current(&self, book: &Book, port: &Port) -> Option<usize> {
        let probe = port.y - port.head
            + if port.max > 0. && port.y >= port.max - 1. {
                f64::from(port.area.h)
            } else {
                port.margin + 1.
            };
        if let Some((y, scale, index)) = self.reached.get()
            && (y, scale) == (probe, port.scale)
        {
            return index;
        }
        let index = self.items.iter().rposition(|item| {
            let Some(i) = item.page else { return false };
            let y = f64::from(item.top.unwrap_or_default()) * book.pages[i].height;
            port.top(book, i) - port.head + y * port.scale <= probe
        });
        self.reached.set(Some((probe, port.scale, index)));
        index
    }

    pub(super) fn changed(&self, book: &Book, port: &Port) -> bool {
        self.reached
            .get()
            .is_some_and(|(_, _, old)| old != self.current(book, port))
    }
}

pub(super) struct Book {
    pub pages: Vec<Page>,
    stamps: Vec<Option<Arc<str>>>,
    unique: HashMap<Arc<str>, Option<usize>>,
    width: f64,
    longest: f64,
    pub text: bool,
    pub links: bool,
    pub outline: Option<Outline>,
    pub history: Option<annotations::History>,
    /// 节点和排版结果均支持源位置映射。
    pub mapped: bool,
    /// 源文档首尾在页面中的位置，未提供时为全部页面的首尾。
    range: Option<(Point, Point)>,
    /// 页面是图片：倍数为 1 时最多按原大小显示，可选的倍数与内置图片预览相同。
    pub picture: bool,
}

impl Book {
    /// 适应宽度时的逻辑像素比例。
    fn fit(&self, width: f32) -> f64 {
        let most = if self.picture {
            self.width
        } else {
            f64::from(MAX_PAGE_WIDTH)
        };
        (f64::from(width) - 2. * PAD).clamp(1., most) / self.width
    }

    fn zoom_limit(&self, port: &Port) -> f64 {
        f64::from(PIXEL) / (self.longest * self.fit(port.area.w) * f64::from(port.dpr))
    }

    /// 按最长页边和当前屏幕的物理像素比例限制文档倍数。
    pub(super) fn zooms(&self, port: &Port) -> &'static [f32] {
        if self.picture {
            return &images::ZOOMS;
        }
        let limit = self.zoom_limit(port);
        &ZOOMS[..ZOOMS.partition_point(|&z| f64::from(z) <= limit)]
    }

    /// 最小和最大的缩放倍数。
    pub(super) fn zoom_range(&self, port: &Port) -> (f64, f64) {
        let zooms = self.zooms(port);
        if zooms.is_empty() {
            let limit = self.zoom_limit(port);
            return (limit, limit);
        }
        (zooms[0].into(), zooms[zooms.len() - 1].into())
    }

    /// 同一视图内按内容标记和尺寸迁移，重复的标记只允许沿用原页号。
    pub(super) fn unchanged(&self, other: &Self, i: usize) -> Option<usize> {
        let stamp = self.stamps.get(i)?.as_ref()?;
        let index = match (self.unique.get(stamp)?, other.unique.get(stamp)?) {
            (Some(_), Some(j)) => *j,
            _ if other.stamps.get(i)?.as_ref() == Some(stamp) => i,
            _ => return None,
        };
        let (a, b) = (self.pages[i], other.pages[index]);
        (a.width == b.width && a.height == b.height).then_some(index)
    }

    /// 校验页数和尺寸，并按逻辑页序累计高度。
    pub fn read(value: &Json, spec: &DocumentSpec) -> Option<Self> {
        let list = value.get("pages")?.as_array()?;
        if !(1..=PAGES).contains(&list.len()) {
            return None;
        }
        let mut pages = Vec::with_capacity(list.len());
        let mut stamps = Vec::with_capacity(list.len());
        let mut unique = HashMap::new();
        let mut before = 0.0;
        let mut width: f64 = 0.0;
        let mut longest: f64 = 0.;
        for item in list {
            let dimension = |field| {
                item.get(field)?
                    .as_number()
                    .filter(|&n| (1.0..=SIDE).contains(&n))
            };
            let page = Page {
                width: dimension("width")?,
                height: dimension("height")?,
                before,
                background: nodes::color(item.get("background")),
            };
            width = width.max(page.width);
            longest = longest.max(width).max(page.height);
            before += page.height;
            let stamp = item
                .get("stamp")
                .and_then(Json::as_str)
                .filter(|s| s.chars().nth(64).is_none())
                .map(Arc::<str>::from);
            if let Some(name) = &stamp {
                unique
                    .entry(name.clone())
                    .and_modify(|i| *i = None)
                    .or_insert(Some(pages.len()));
            }
            stamps.push(stamp);
            pages.push(page);
        }
        let has = |name| value.get("features").is_none_or(|v| includes(v, name));
        let mut book = Self {
            history: if spec.tools.is_some()
                && has("annotations")
                && value.get("readOnly").and_then(Json::as_bool) == Some(false)
            {
                Some(annotations::History::read(value, false)?)
            } else {
                None
            },
            outline: match value.get("outline") {
                Some(list) if spec.outline && has("outline") => Some(Outline::read(list, &pages)?),
                _ => None,
            },
            pages,
            stamps,
            unique,
            width,
            longest,
            text: spec.text && has("text"),
            links: spec.links && has("links"),
            mapped: spec.source_map && has("sourceMap"),
            range: None,
            picture: false,
        };
        if let Some(range) = value.get("sourceRange") {
            let at = |key| Point::read(range.get(key)?).filter(|p| p.valid(&book));
            book.range = Some((at("start")?, at("end")?));
        }
        Some(book)
    }
}

pub(super) struct Port {
    /// 切换窗格前记录的滚动条位置。
    pub offset: f64,
    /// 按绘制顺序排列的可见页号。
    pub visible: Vec<usize>,
    /// 键盘选中的链接仅在当前窗格生效。
    pub link: Option<(usize, usize, text::Link)>,
    /// 当前帧已绘制。
    pub seen: bool,
    /// 上一帧可见。
    pub shown: bool,
    /// 本次排版的可见画面。
    pub scene: tiles::Scene,
    /// 新版本就绪前保留的旧画面。
    pub fallback: Option<tiles::Held>,
    /// 最近一次缩放结束后的像素比例。
    pub stable: f64,
    /// 缩放期间可复用的图块比例。
    pub previous: f64,
    /// 当前目标像素比例。
    pub current: f64,
    pub area: Rect,
    pub clip: Rect,
    pub scale: f64,
    pub dpr: f32,
    pub x: f64,
    pub y: f64,
    pub max: f64,
    pub zoom: f64,
    /// 查找条遮挡时在首页上方增加的留白，使首页顶部能滚动到查找条之下。
    pub head: f64,
    /// 跳转时目标与视口上沿的距离。
    pub margin: f64,
    pub settle: Option<Instant>,
    pub down: bool,
    pub jump: Option<(usize, f32, f32)>,
}

impl Default for Port {
    fn default() -> Self {
        Self {
            offset: 0.,
            visible: Vec::new(),
            link: None,
            seen: false,
            shown: false,
            scene: Vec::new(),
            fallback: None,
            stable: 0.,
            previous: 0.,
            current: 0.,
            area: Rect::default(),
            clip: Rect::default(),
            scale: 1.,
            dpr: 1.,
            x: 0.,
            y: 0.,
            max: 0.,
            zoom: 1.,
            head: 0.,
            margin: PAD,
            settle: None,
            down: true,
            jump: None,
        }
    }
}

impl Port {
    /// 位置、缩放和排版尺寸相同的新视口，不带画面和可见页的记录。
    pub(super) fn copied(&self) -> Self {
        Self {
            offset: self.offset,
            area: self.area,
            // 首次绘制前不命中指针，纵向位置仍按视口顶部计算。
            clip: Rect::new(self.area.x, self.area.y, 0., 0.),
            scale: self.scale,
            dpr: self.dpr,
            x: self.x,
            y: self.y,
            max: self.max,
            zoom: self.zoom,
            head: self.head,
            margin: self.margin,
            ..Self::default()
        }
    }

    /// 页顶相对于整个视图内容的纵坐标。
    pub(super) fn top(&self, book: &Book, i: usize) -> f64 {
        PAD + self.head + book.pages[i].before * self.scale + i as f64 * f64::from(GAP)
    }

    /// 源文档首尾对应的滚动位置，末尾对齐窗格底部。
    pub(super) fn ends(&self, book: &Book) -> (f64, f64) {
        let max = self.max;
        let Some((start, end)) = book.range else {
            return (0., max);
        };
        let start = start.offset(self, book).min(max);
        let end = end.offset(self, book) + PAD - f64::from(self.area.h);
        (start, end.clamp(start, max))
    }

    /// 二分查找与窗口纵坐标相交的首个页面。
    pub fn first(&self, book: &Book, y: f32) -> usize {
        let y = self.y + f64::from(y - self.area.y);
        let mut a = 0;
        let mut b = book.pages.len();
        while a < b {
            let m = (a + b) / 2;
            if self.top(book, m) + book.pages[m].height * self.scale < y {
                a = m + 1;
            } else {
                b = m;
            }
        }
        a.min(book.pages.len() - 1)
    }

    /// 将指定页面映射到窗口逻辑坐标。
    pub fn rect(&self, book: &Book, i: usize) -> Rect {
        let p = book.pages[i];
        let w = p.width * self.scale;
        let x = (self.content_width(book) - w) / 2. - self.x;
        Rect::new(
            self.area.x + x as f32,
            self.area.y + (self.top(book, i) - self.y) as f32,
            w as f32,
            (p.height * self.scale) as f32,
        )
    }

    fn content_width(&self, book: &Book) -> f64 {
        (book.width * self.scale + PAD * 2.).max(f64::from(self.area.w))
    }

    /// 内容超出视口的宽度，即横向位移的上限。
    pub(super) fn max_x(&self, book: &Book) -> f64 {
        self.content_width(book) - f64::from(self.area.w)
    }

    /// 限制横向位移，避免页面完全移出视口。
    pub fn pan(&mut self, book: &Book, dx: f32) {
        self.x = (self.x + f64::from(dx)).clamp(0., self.max_x(book));
    }

    /// 重算适配宽度和纵向滚动范围。
    pub fn resize(&mut self, book: &Book, area: Rect, point: Option<(f32, f32)>) {
        let (x, y) = point.unwrap_or((self.area.w / 2., 0.));
        let i = self.first(book, self.area.y + y);
        let u = (self.x + f64::from(x) - self.content_width(book) / 2.) / self.scale;
        let v = (self.y + f64::from(y) - self.top(book, i)) / self.scale;
        let initial = self.area.w == 0.;
        self.area = area;
        let (min, max) = book.zoom_range(self);
        self.zoom = self.zoom.clamp(min, max);
        self.scale = book.fit(area.w) * self.zoom;
        let last = book.pages.len() - 1;
        self.max = (self.top(book, last) + book.pages[last].height * self.scale + PAD
            - f64::from(area.h))
        .max(0.);
        if !initial {
            self.x = self.content_width(book) / 2. + u * self.scale
                - f64::from(point.map_or(area.w / 2., |p| p.0));
            self.y = self.top(book, i) + v * self.scale - f64::from(y);
        }
        self.pan(book, 0.);
        self.y = self.y.clamp(0., self.max);
    }

    /// 应用外层容器保存的偏移和待处理的跳转。`covered` 为视口上沿被查找条遮挡的高度，`head` 表示
    /// 是否为此在首页上方留白：高度固定的视图随页面滚动，遮挡的高度不断变化，不留白。
    pub fn sync(
        &mut self,
        book: &Book,
        area: Rect,
        dpr: f32,
        scroll: f64,
        (covered, head): (f32, bool),
    ) {
        if self.y != scroll {
            self.down = scroll > self.y;
            self.y = scroll;
        }
        if self.area.w != area.w || self.area.h != area.h || self.dpr != dpr {
            self.dpr = dpr;
            self.resize(book, area, None);
        }
        self.area = area;
        let covered = f64::from(covered);
        let head = if head { (covered - PAD).max(0.) } else { 0. };
        if head != self.head {
            // 留白变化时已显示的内容保持在原位。
            self.y += head - self.head;
            self.head = head;
            self.resize(book, area, None);
        }
        self.margin = (covered + f64::from(GAP)).max(PAD);
        if let Some((i, x, y)) = self.jump.take() {
            let p = book.pages[i];
            self.y =
                (self.top(book, i) + f64::from(y) * self.scale - self.margin).clamp(0., self.max);
            self.x = (self.content_width(book) - p.width * self.scale) / 2.
                + f64::from(x) * self.scale
                - f64::from(area.w) / 2.;
            self.pan(book, 0.);
        }
    }
}
