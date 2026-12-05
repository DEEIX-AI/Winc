//! Linux PDF preview using the system Poppler `GLib` and Cairo libraries.
//!
//! Libraries are loaded once and kept alive; documents and rendering objects stay on their
//! owning worker thread. PDF bytes are copied so rebuilding the source file remains safe.

#![allow(unsafe_code)] // The system libraries expose a C ABI.

use std::ffi::{c_char, c_int, c_void};
use std::path::Path;
use std::ptr::{self, NonNull};
use std::sync::OnceLock;

use libloading::Library;
use winc_i18n::t;

use super::PageSize;
use crate::image::Pixels;

/// Matches the application's maximum PDF page raster size (about 65 MiB per buffer).
const MAX_PIXELS: usize = 17_000_000;

#[repr(C)]
struct GError {
    domain: u32,
    code: c_int,
    message: *mut c_char,
}

// These signatures follow Poppler's public GLib API and Cairo's stable C ABI.
macro_rules! api {
    ($($library:literal: $name:ident($($arg:ty),*) -> $ret:ty;)+) => {
        struct Api {
            $($name: unsafe extern "C" fn($($arg),*) -> $ret,)+
            _libraries: [Library; 4],
        }

        impl Api {
            fn load() -> Result<Self, String> {
                Self::load_from([
                    "libpoppler-glib.so.8", "libcairo.so.2",
                    "libglib-2.0.so.0", "libgobject-2.0.so.0",
                ])
            }

            fn load_from(names: [&str; 4]) -> Result<Self, String> {
                // SAFETY: These are system libraries with stable C ABIs. The handles are kept
                // in Api for at least as long as any loaded function pointer can be called.
                let (poppler, cairo, glib, gobject) = unsafe {
                    (
                        Library::new(names[0]),
                        Library::new(names[1]),
                        Library::new(names[2]),
                        Library::new(names[3]),
                    )
                };
                let missing = |_| t!("preview-pdf-linux-missing-library").to_owned();
                let (poppler, cairo, glib, gobject) = (
                    poppler.map_err(missing)?, cairo.map_err(missing)?,
                    glib.map_err(missing)?, gobject.map_err(missing)?,
                );
                let libraries = [poppler, cairo, glib, gobject];
                Ok(Self {
                    $(
                        // SAFETY: Each symbol is declared below with its public C signature.
                        $name: unsafe {
                            *libraries[$library].get(concat!(stringify!($name), "\0").as_bytes())
                                .map_err(missing)?
                        },
                    )+
                    _libraries: libraries,
                })
            }
        }
    };
}

api! {
    0: poppler_document_new_from_data(*mut c_char, c_int, *const c_char, *mut *mut GError) -> *mut c_void;
    0: poppler_document_get_n_pages(*mut c_void) -> c_int;
    0: poppler_document_get_page(*mut c_void, c_int) -> *mut c_void;
    0: poppler_page_get_size(*mut c_void, *mut f64, *mut f64) -> ();
    0: poppler_page_render(*mut c_void, *mut c_void) -> ();
    0: poppler_error_quark() -> u32;
    2: g_error_free(*mut GError) -> ();
    3: g_object_unref(*mut c_void) -> ();
    1: cairo_image_surface_create(c_int, c_int, c_int) -> *mut c_void;
    1: cairo_surface_status(*mut c_void) -> c_int;
    1: cairo_surface_destroy(*mut c_void) -> ();
    1: cairo_surface_flush(*mut c_void) -> ();
    1: cairo_image_surface_get_data(*mut c_void) -> *mut u8;
    1: cairo_image_surface_get_stride(*mut c_void) -> c_int;
    1: cairo_create(*mut c_void) -> *mut c_void;
    1: cairo_status(*mut c_void) -> c_int;
    1: cairo_destroy(*mut c_void) -> ();
    1: cairo_set_source_rgb(*mut c_void, f64, f64, f64) -> ();
    1: cairo_paint(*mut c_void) -> ();
    1: cairo_translate(*mut c_void, f64, f64) -> ();
    1: cairo_scale(*mut c_void, f64, f64) -> ();
}

fn api() -> Result<&'static Api, String> {
    static API: OnceLock<Api> = OnceLock::new();
    load_api(&API, Api::load)
}

/// Cache successful loads only: installing the libraries makes the preview's Retry work.
fn load_api(
    cache: &OnceLock<Api>,
    load: impl FnOnce() -> Result<Api, String>,
) -> Result<&Api, String> {
    if let Some(api) = cache.get() {
        return Ok(api);
    }
    let api = load()?;
    Ok(cache.get_or_init(|| api))
}

/// An owned C object. `NonNull` deliberately makes the handle neither `Send` nor `Sync`.
struct Handle {
    ptr: NonNull<c_void>,
    destroy: unsafe extern "C" fn(*mut c_void),
}

impl Handle {
    fn new(ptr: *mut c_void, destroy: unsafe extern "C" fn(*mut c_void)) -> Option<Self> {
        NonNull::new(ptr).map(|ptr| Self { ptr, destroy })
    }

    fn ptr(&self) -> *mut c_void {
        self.ptr.as_ptr()
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: Every Handle owns exactly one reference, with its matching destructor, and
        // never leaves its creating thread. Api and its libraries live for the entire process.
        unsafe { (self.destroy)(self.ptr()) };
    }
}

/// A Poppler document owned by one rendering worker.
pub(super) struct Document {
    // Fields drop in declaration order: Poppler must release its stream before these bytes.
    doc: Handle,
    _data: Vec<u8>,
    api: &'static Api,
    pages: Vec<PageSize>,
}

impl Document {
    pub(super) fn open(path: &Path) -> Result<(Self, Vec<PageSize>), String> {
        Self::from_data(super::read(path)?)
    }

    pub(super) fn from_bytes(bytes: &[u8]) -> Result<(Self, Vec<PageSize>), String> {
        if bytes.len() as u64 > super::MAX_FILE {
            return Err(t!("preview-pdf-too-large").to_owned());
        }
        let api = api()?;
        let mut data = Vec::new();
        data.try_reserve_exact(bytes.len())
            .map_err(|_| t!("preview-pdf-too-large").to_owned())?;
        data.extend_from_slice(bytes);
        Self::read(api, data)
    }

    fn from_data(data: Vec<u8>) -> Result<(Self, Vec<PageSize>), String> {
        if data.len() as u64 > super::MAX_FILE {
            return Err(t!("preview-pdf-too-large").to_owned());
        }
        Self::read(api()?, data)
    }

    fn read(api: &'static Api, mut data: Vec<u8>) -> Result<(Self, Vec<PageSize>), String> {
        let invalid = || t!("preview-pdf-invalid").to_owned();
        let length = c_int::try_from(data.len()).map_err(|_| invalid())?;
        let mut error = ptr::null_mut();
        // SAFETY: data owns length initialized bytes, stays at the same address, and is kept
        // until after the document is released. A null password requests an unlocked document;
        // error points to writable, initially null storage. This API predates Poppler 0.82 and
        // keeps Linux distributions with older Poppler versions supported.
        let doc = unsafe {
            (api.poppler_document_new_from_data)(
                data.as_mut_ptr().cast(),
                length,
                ptr::null(),
                &mut error,
            )
        };
        let doc = Handle::new(doc, api.g_object_unref);
        if !error.is_null() {
            // SAFETY: A non-null GError returned by Poppler is valid until g_error_free.
            let encrypted = unsafe {
                let encrypted =
                    (*error).domain == (api.poppler_error_quark)() && (*error).code == 1;
                (api.g_error_free)(error);
                encrypted
            };
            return Err(if encrypted {
                t!("preview-pdf-encrypted").to_owned()
            } else {
                invalid()
            });
        }
        let doc = doc.ok_or_else(invalid)?;
        // SAFETY: doc is a live PopplerDocument, used exclusively on this worker.
        let count = unsafe { (api.poppler_document_get_n_pages)(doc.ptr()) };
        if count <= 0 {
            return Err(t!("preview-pdf-empty").to_owned());
        }
        let mut pages = Vec::new();
        pages
            .try_reserve_exact(count as usize)
            .map_err(|_| invalid())?;
        for index in 0..count {
            // SAFETY: index is in the document's page range; the result is an owned GObject.
            let page = unsafe { (api.poppler_document_get_page)(doc.ptr(), index) };
            let page = Handle::new(page, api.g_object_unref).ok_or_else(invalid)?;
            let (mut width, mut height) = (0.0, 0.0);
            // SAFETY: page is live and both output pointers are valid f64 storage.
            unsafe { (api.poppler_page_get_size)(page.ptr(), &mut width, &mut height) };
            if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
                return Err(invalid());
            }
            // Poppler already applies the CropBox and the page's rotation.
            pages.push(PageSize { width, height });
        }
        Ok((
            Self {
                doc,
                _data: data,
                api,
                pages: pages.clone(),
            },
            pages,
        ))
    }

    pub(super) fn render(&self, index: usize, width: u32, height: u32) -> Result<Pixels, String> {
        let failed = || t!("preview-pdf-render-failed").to_owned();
        let size = self.pages.get(index).ok_or_else(failed)?;
        let count = (width as usize)
            .checked_mul(height as usize)
            .ok_or_else(failed)?;
        if count == 0 || count > MAX_PIXELS {
            return Err(failed());
        }
        let api = self.api;
        // SAFETY: index was checked against the document's page list; the return is owned.
        let page = unsafe { (api.poppler_document_get_page)(self.doc.ptr(), index as c_int) };
        let page = Handle::new(page, api.g_object_unref).ok_or_else(failed)?;
        // SAFETY: format 0 is CAIRO_FORMAT_ARGB32; dimensions were bounded above and in pdf.rs.
        let surface =
            unsafe { (api.cairo_image_surface_create)(0, width as c_int, height as c_int) };
        let surface = Handle::new(surface, api.cairo_surface_destroy).ok_or_else(failed)?;
        // SAFETY: surface is a live Cairo surface, including the possible error-surface case.
        if unsafe { (api.cairo_surface_status)(surface.ptr()) } != 0 {
            return Err(failed());
        }
        // SAFETY: surface has a successful status and stays alive until after the context.
        let context = unsafe { (api.cairo_create)(surface.ptr()) };
        let context = Handle::new(context, api.cairo_destroy).ok_or_else(failed)?;
        // SAFETY: context is a live Cairo context, including a possible error context.
        if unsafe { (api.cairo_status)(context.ptr()) } != 0 {
            return Err(failed());
        }
        let scale = (f64::from(width) / size.width).min(f64::from(height) / size.height);
        if !scale.is_finite() || scale <= 0.0 {
            return Err(failed());
        }
        // SAFETY: page/context/surface are live and confined to this worker. The finite scale
        // fits the rotated CropBox inside the bitmap; Poppler handles the page rotation itself.
        unsafe {
            (api.cairo_set_source_rgb)(context.ptr(), 1.0, 1.0, 1.0);
            (api.cairo_paint)(context.ptr());
            (api.cairo_translate)(
                context.ptr(),
                (f64::from(width) - size.width * scale) / 2.0,
                (f64::from(height) - size.height * scale) / 2.0,
            );
            (api.cairo_scale)(context.ptr(), scale, scale);
            (api.poppler_page_render)(page.ptr(), context.ptr());
            if (api.cairo_status)(context.ptr()) != 0 {
                return Err(failed());
            }
        }
        drop(context);
        // SAFETY: No context writes to this image surface after the flush. Surface owns its
        // data until this method ends, and no other thread has access to it.
        let (data, stride) = unsafe {
            (api.cairo_surface_flush)(surface.ptr());
            if (api.cairo_surface_status)(surface.ptr()) != 0 {
                return Err(failed());
            }
            (
                (api.cairo_image_surface_get_data)(surface.ptr()),
                (api.cairo_image_surface_get_stride)(surface.ptr()),
            )
        };
        if data.is_null() || stride < 0 || (stride as usize) < width as usize * 4 {
            return Err(failed());
        }
        let len = (stride as usize)
            .checked_mul(height as usize)
            .ok_or_else(failed)?;
        if len > isize::MAX as usize {
            return Err(failed());
        }
        // SAFETY: A successful ARGB32 image surface has stride * height initialized bytes.
        // The immutable view ends before the owning surface is dropped.
        let raw = unsafe { std::slice::from_raw_parts(data, len) };
        let mut rgba = Vec::new();
        rgba.try_reserve_exact(count * 4).map_err(|_| failed())?;
        for row in raw.chunks_exact(stride as usize) {
            for pixel in row[..width as usize * 4].as_chunks::<4>().0 {
                let argb = u32::from_ne_bytes(*pixel);
                // The white background makes every pixel opaque, so no unpremultiplication.
                rgba.extend_from_slice(&[(argb >> 16) as u8, (argb >> 8) as u8, argb as u8, 255]);
            }
        }
        Ok(Pixels {
            width,
            height,
            rgba,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_libraries_can_be_retried_and_successful_loads_are_cached() {
        let cache = OnceLock::new();
        let result = load_api(&cache, || {
            Api::load_from([
                "/winc-pdf-test-missing/libpoppler-glib.so.8",
                "libcairo.so.2",
                "libglib-2.0.so.0",
                "libgobject-2.0.so.0",
            ])
        });
        assert_eq!(
            result.err().as_deref(),
            Some(t!("preview-pdf-linux-missing-library"))
        );
        assert!(cache.get().is_none());
        let loaded = load_api(&cache, Api::load).unwrap();
        let cached = load_api(&cache, || panic!("a successful load must be reused")).unwrap();
        assert!(ptr::eq(loaded, cached));
    }
}
