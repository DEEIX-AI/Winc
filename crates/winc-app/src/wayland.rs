//! 在 `winit` 的 Wayland 连接上呈现窗口和请求激活。

// 范围：本模块；每个 `unsafe` 块都有 `// SAFETY:` 说明。
#![allow(unsafe_code)] // 接入 `winit` 的 Wayland 连接和窗口表面（libwayland 指针）

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cpui_render::{Color, Error, FontSystem, Renderer, TextAntialias};
use smithay_client_toolkit::shm::Shm;
use smithay_client_toolkit::shm::slot::{Buffer, SlotPool};
use wayland_backend::client::{Backend, ObjectId};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_shm::{Format, WlShm};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::XdgActivationV1;
use winit::dpi::PhysicalSize;
use winit::event_loop::{ActiveEventLoop, OwnedDisplayHandle};
use winit::raw_window_handle::{
    HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
};
use winit::window::{ActivationToken, Window};

#[derive(Debug)]
pub(crate) struct Display {
    queue: RefCell<(EventQueue<State>, State)>,
    connection: Connection,
    _owner: OwnedDisplayHandle,
}

#[derive(Debug, Default)]
struct State {
    shm: Option<WlShm>,
    activation: Option<XdgActivationV1>,
}

impl Dispatch<WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_shm" => state.shm = Some(registry.bind(name, version.min(2), handle, ())),
                "xdg_activation_v1" => state.activation = Some(registry.bind(name, 1, handle, ())),
                _ => {}
            }
        }
    }
}

wayland_client::delegate_noop!(State: ignore WlShm);
wayland_client::delegate_noop!(State: ignore XdgActivationV1);

/// `window` 是否是 Wayland 窗口。
pub fn is_wayland(window: &Window) -> bool {
    (window.display_handle()).is_ok_and(|h| matches!(h.as_raw(), RawDisplayHandle::Wayland(_)))
}

fn surface_error(error: impl ToString) -> Error {
    Error::Surface(error.to_string())
}

impl Display {
    pub(crate) fn new(event_loop: &ActiveEventLoop) -> Option<Rc<Self>> {
        let owner = event_loop.owned_display_handle();
        let RawDisplayHandle::Wayland(display) = owner.display_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: `display` 取自 `owner`，它持有 `winit` 的连接，最后才释放。
        let backend = unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) };
        let connection = Connection::from_backend(backend);
        let queue = connection.new_event_queue();
        connection.display().get_registry(&queue.handle(), ());
        Some(Rc::new(Self {
            queue: RefCell::new((queue, State::default())),
            connection,
            _owner: owner,
        }))
    }

    fn dispatch_pending(&self) -> Result<(), Error> {
        let (queue, state) = &mut *self.queue.borrow_mut();
        queue.dispatch_pending(state).map_err(surface_error)?;
        Ok(())
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        let state = &self.queue.get_mut().1;
        if let Some(shm) = &state.shm
            && shm.version() >= 2
        {
            shm.release();
        }
        if let Some(manager) = &state.activation {
            manager.destroy();
        }
    }
}

const MAX_BUFFERS: usize = 3;

#[derive(Default)]
pub(crate) struct Timings {
    acquire_max: Duration,
    copy_max: Duration,
    commit_max: Duration,
    busy_since: Option<Instant>,
    busy_total: Duration,
    busy_count: usize,
}

impl Timings {
    pub(crate) fn busy_changed(&mut self, busy: bool) -> bool {
        if busy && self.busy_since.is_none() {
            self.busy_since = Some(Instant::now());
            self.busy_count += 1;
            return true;
        }
        if !busy && let Some(start) = self.busy_since.take() {
            self.busy_total += start.elapsed();
        }
        false
    }

    pub(crate) fn report(&self) -> String {
        let ms = |duration: Duration| duration.as_secs_f64() * 1000.0;
        format!(
            " acquire_max_ms={:.2} copy_max_ms={:.2} commit_max_ms={:.2} buffer_busy_count={} buffer_busy_total_ms={:.2}",
            ms(self.acquire_max),
            ms(self.copy_max),
            ms(self.commit_max),
            self.busy_count,
            ms(self.busy_total)
        )
    }
}

struct Slot {
    size: PhysicalSize<u32>,
    format: Format,
    buffer: Buffer,
    pool: SlotPool,
}

fn pool_len(size: PhysicalSize<u32>) -> Result<usize, Error> {
    size.width
        .checked_mul(size.height)
        .and_then(|pixels| pixels.checked_mul(4))
        .and_then(|bytes| bytes.checked_next_multiple_of(64))
        .filter(|bytes| (1..=i32::MAX as u32).contains(bytes))
        .map(|bytes| bytes as usize)
        .ok_or_else(|| surface_error("无效的 Wayland 缓冲区尺寸"))
}

impl Slot {
    fn new(shm: &Shm, size: PhysicalSize<u32>, format: Format) -> Result<Self, Error> {
        let mut pool = SlotPool::new(pool_len(size)?, shm).map_err(surface_error)?;
        let width = size.width as i32;
        let (buffer, _) = pool
            .create_buffer(width, size.height as i32, width * 4, format)
            .map_err(surface_error)?;
        Ok(Self {
            size,
            format,
            buffer,
            pool,
        })
    }

    fn busy(&self) -> bool {
        self.buffer.slot().has_active_buffers()
    }
}

#[derive(Default)]
struct Slots(Vec<Slot>);

impl Slots {
    fn all_busy(&self) -> bool {
        self.0.len() == MAX_BUFFERS && self.0.iter().all(Slot::busy)
    }

    fn acquire(
        &mut self,
        shm: &Shm,
        size: PhysicalSize<u32>,
        transparent: bool,
    ) -> Result<Option<&mut Slot>, Error> {
        let format = if transparent {
            Format::Argb8888
        } else {
            Format::Xrgb8888
        };
        self.0
            .retain(|slot| (slot.size == size && slot.format == format) || slot.busy());
        if let Some(index) = self.0.iter().position(|slot| !slot.busy()) {
            return Ok(self.0.get_mut(index));
        }
        if self.0.len() == MAX_BUFFERS {
            return Ok(None);
        }
        self.0.push(Slot::new(shm, size, format)?);
        Ok(self.0.last_mut())
    }
}

pub(crate) struct Presenter {
    slots: Slots,
    pub(crate) resize_pending: bool,
    transparent: Option<bool>,
    shm: Shm,
    surface: WlSurface,
    display: Rc<Display>,
    window: Arc<Window>,
}

fn offscreen(
    size: PhysicalSize<u32>,
    scale: f32,
    background: Color,
    fonts: FontSystem,
) -> Result<Renderer, Error> {
    pool_len(size)?;
    let logical = |pixels: u32| (pixels as f32 + 0.5) / scale;
    let mut renderer =
        Renderer::offscreen(logical(size.width), logical(size.height), scale, background)?;
    if !renderer
        .snapshot()
        .is_some_and(|image| (image.width, image.height) == size.into())
    {
        return Err(surface_error("Wayland 缓冲区与窗口尺寸不符"));
    }
    renderer.set_font_system(fonts);
    renderer.set_text_antialias(TextAntialias::System);
    Ok(renderer)
}

impl Presenter {
    pub(crate) fn new(
        display: Option<Rc<Display>>,
        window: Arc<Window>,
        background: Color,
        fonts: FontSystem,
    ) -> Result<(Self, Renderer), Error> {
        let display = display.ok_or_else(|| surface_error("无法接入 Wayland 连接"))?;
        display.dispatch_pending()?;
        let shm = display
            .queue
            .borrow()
            .1
            .shm
            .clone()
            .ok_or_else(|| surface_error("Wayland 缺少 wl_shm"))?;
        let RawWindowHandle::Wayland(handle) =
            window.window_handle().map_err(surface_error)?.as_raw()
        else {
            return Err(surface_error("无效的 Wayland 窗口"));
        };
        let surface = handle.surface;
        // SAFETY: `surface` 来自同一事件循环的窗口，`window` 在 `surface` 之后释放。
        let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.as_ptr().cast()) };
        let surface = WlSurface::from_id(&display.connection, id.map_err(surface_error)?)
            .map_err(surface_error)?;
        let renderer = offscreen(
            window.inner_size(),
            window.scale_factor() as f32,
            background,
            fonts,
        )?;
        let presenter = Self {
            slots: Default::default(),
            resize_pending: false,
            transparent: None,
            shm: shm.into(),
            surface,
            display,
            window,
        };
        Ok((presenter, renderer))
    }

    pub(crate) fn activate(&self, token: ActivationToken) -> bool {
        let Some(manager) = &self.display.queue.borrow().1.activation else {
            return false;
        };
        manager.activate(token.into_raw(), &self.surface);
        self.display.connection.flush().is_ok()
    }

    pub(crate) fn resize(&self, renderer: &mut Renderer, background: Color) -> Result<(), Error> {
        let size = self.window.inner_size();
        let scale = self.window.scale_factor() as f32;
        if renderer.scale() == scale * renderer.zoom()
            && renderer
                .snapshot()
                .is_some_and(|image| (image.width, image.height) == size.into())
        {
            return Ok(());
        }
        let mut next = offscreen(size, scale, background, renderer.font_system().clone())?;
        next.set_zoom(renderer.zoom());
        next.set_text_antialias(renderer.text_antialias());
        next.set_transparent(renderer.is_transparent());
        *renderer = next;
        Ok(())
    }

    pub(crate) fn blocked(&self) -> bool {
        self.slots.all_busy() && self.display.dispatch_pending().is_ok() && self.slots.all_busy()
    }

    pub(crate) fn present(
        &mut self,
        renderer: &Renderer,
        timings: Option<&mut Timings>,
    ) -> Result<bool, Error> {
        let acquiring = timings.as_ref().map(|_| Instant::now());
        self.display.dispatch_pending()?;
        let image = renderer
            .snapshot()
            .ok_or_else(|| surface_error("缺少 Wayland 帧图像"))?;
        let size = PhysicalSize::new(image.width, image.height);
        let transparent = renderer.is_transparent();
        let Some(slot) = self.slots.acquire(&self.shm, size, transparent)? else {
            return Ok(false);
        };
        let Some(canvas) = slot.buffer.canvas(&mut slot.pool) else {
            return Ok(false);
        };
        let copying = acquiring.map(|_| Instant::now());
        canvas.copy_from_slice(bytemuck::cast_slice(&image.pixels));
        let committing = copying.map(|_| Instant::now());
        slot.buffer
            .attach_to(&self.surface)
            .map_err(surface_error)?;
        if self.transparent != Some(transparent) {
            self.window.set_transparent(transparent);
            self.transparent = Some(transparent);
        }
        if self.surface.version() >= 4 {
            self.surface
                .damage_buffer(0, 0, size.width as i32, size.height as i32);
        } else {
            self.surface.damage(0, 0, i32::MAX, i32::MAX);
        }
        self.window.pre_present_notify();
        self.surface.commit();
        if let (Some(timings), Some(acquiring), Some(copying), Some(committing)) =
            (timings, acquiring, copying, committing)
        {
            timings.acquire_max = timings.acquire_max.max(copying - acquiring);
            timings.copy_max = timings.copy_max.max(committing - copying);
            timings.commit_max = timings.commit_max.max(committing.elapsed());
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::os::unix::net::UnixStream;

    use super::*;

    #[test]
    fn full_pool_defers_until_release_even_on_resize() {
        let (client, mut server) = UnixStream::pair().unwrap();
        let Ok(connection) = Connection::from_socket(client) else {
            eprintln!("跳过 Wayland 缓冲回收测试，未安装 libwayland-client");
            return;
        };
        let mut queue = connection.new_event_queue::<State>();
        let handle = queue.handle();
        let registry = connection.display().get_registry(&handle, ());
        let shm: Shm = registry.bind::<WlShm, _, _>(1, 1, &handle, ()).into();
        let mut slots = Slots::default();
        let large = PhysicalSize::new(513, 256);
        let small = PhysicalSize::new(127, 65);
        let mut ids = Vec::new();
        for _ in 0..MAX_BUFFERS {
            let slot = slots.acquire(&shm, large, false).unwrap().unwrap();
            assert_eq!(slot.format, Format::Xrgb8888);
            slot.buffer.activate().unwrap();
            ids.push(slot.buffer.wl_buffer().id().protocol_id());
        }
        assert!(slots.all_busy());
        for _ in 0..10 {
            assert!(slots.acquire(&shm, small, true).unwrap().is_none());
        }
        let mut release = |id: u32| {
            server
                .write_all(bytemuck::cast_slice(&[id, 8 << 16]))
                .unwrap();
            connection.prepare_read().unwrap().read().unwrap();
            queue.dispatch_pending(&mut State::default()).unwrap();
        };
        release(ids[1]);
        assert!(!slots.all_busy());
        let slot = slots.acquire(&shm, large, false).unwrap().unwrap();
        assert_eq!(slot.buffer.wl_buffer().id().protocol_id(), ids[1]);
        let slot = slots.acquire(&shm, small, true).unwrap().unwrap();
        assert_eq!(slot.format, Format::Argb8888);
        assert_eq!(
            slot.buffer.canvas(&mut slot.pool).unwrap().len(),
            127 * 65 * 4
        );
        assert_eq!(slots.0.len(), MAX_BUFFERS);
        release(ids[0]);
        release(ids[2]);
        let slot = slots.acquire(&shm, small, true).unwrap().unwrap();
        assert_eq!(slot.size, small);
        assert_eq!(slots.0.len(), 1);
        let slot = slots.acquire(&shm, small, false).unwrap().unwrap();
        assert_eq!(slot.format, Format::Xrgb8888);
        assert_eq!(slots.0.len(), 1);
    }

    #[test]
    fn pool_size_is_aligned_and_fits_the_protocol() {
        assert_eq!(pool_len(PhysicalSize::new(13, 7)).unwrap(), 384);
        for size in [
            (0, 1),
            (5, 0),
            (65536, 65536),
            (32768, 16384),
            (u32::MAX, 1),
        ] {
            assert!(pool_len(size.into()).is_err());
        }
    }

    #[test]
    fn fractional_scale_preserves_physical_dimensions_and_system_text() {
        let size = PhysicalSize::new(1237, 589);
        let fonts = FontSystem::new(&Default::default()).unwrap();
        let mut renderer = offscreen(size, 1.25, Color::hex(0xffcc00), fonts).unwrap();
        renderer.set_zoom(1.5);
        assert_eq!(renderer.text_antialias(), TextAntialias::System);
        assert_eq!(renderer.scale(), 1.875);
        let image = renderer.snapshot().unwrap();
        assert_eq!((image.width, image.height), (1237, 589));
    }

    #[test]
    fn busy_ticks_coalesce_into_one_deferred_frame() {
        let mut timings = Timings::default();
        assert!(!timings.busy_changed(false));
        assert!(timings.busy_changed(true));
        assert!(!timings.busy_changed(true));
        assert!(!timings.busy_changed(false));
        assert_eq!(timings.busy_count, 1);
        assert!(timings.busy_since.is_none());
    }
}
