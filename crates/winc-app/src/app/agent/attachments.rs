//! Multi-file and multi-image attachments plus drag-and-drop into the Agent panel (P0-5).

use std::path::Path;
use std::rc::Rc;

use super::*;

pub(super) const MAX_ATTACHMENTS: usize = 8;
pub(super) const MAX_IMAGES: usize = 4;
const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;
const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

impl Panel {
    /// Adds or refreshes a text/code attachment in the composer.
    pub(super) fn push_attachment(&mut self, attached: editor::Attachment) -> bool {
        let key = attached.key();
        if let Some(existing) = self
            .attachments
            .iter_mut()
            .find(|item| item.key() == key)
        {
            *existing = Rc::new(attached);
            return true;
        }
        if self.attachments.len() >= MAX_ATTACHMENTS {
            self.error = Some(t!("agent-attachments-limit", count = MAX_ATTACHMENTS));
            return false;
        }
        self.attachments.push(Rc::new(attached));
        if self
            .error
            .as_deref()
            .is_some_and(|error| error == t!("agent-attachments-limit", count = MAX_ATTACHMENTS))
        {
            self.error = None;
        }
        true
    }

    /// Removes one attachment chip by index.
    pub(super) fn remove_attachment(&mut self, index: usize) {
        if index < self.attachments.len() {
            self.attachments.remove(index);
            if self
                .error
                .as_deref()
                .is_some_and(|error| error == t!("agent-attachments-limit", count = MAX_ATTACHMENTS))
            {
                self.error = None;
            }
        }
    }

    /// Removes one image thumbnail by index.
    pub(super) fn remove_image(&mut self, index: usize) {
        if index < self.images.len() {
            self.images.remove(index);
            if self
                .error
                .as_deref()
                .is_some_and(|error| error == t!("agent-images-limit", count = MAX_IMAGES))
            {
                self.error = None;
            }
        }
    }

    /// Decodes an image buffer (PNG, JPEG, WebP, GIF, BMP, etc.), encodes to PNG when needed,
    /// and appends it to the composer's image strip.
    pub(super) fn push_image_bytes(&mut self, bytes: Vec<u8>) -> bool {
        if !self.accepts_images {
            self.error = Some(t!("agent-image-unsupported").into());
            return false;
        }
        if self.images.len() >= MAX_IMAGES {
            self.error = Some(t!("agent-images-limit", count = MAX_IMAGES));
            return false;
        }
        if bytes.len() > MAX_IMAGE_BYTES {
            self.error = Some(t!("agent-image-too-large").into());
            return false;
        }
        let pixels = match winc_preview::image::decode_bytes(&bytes) {
            Ok(pixels) => pixels,
            Err(_) => {
                self.error = Some(t!("agent-image-invalid").into());
                return false;
            }
        };
        let png = if bytes.starts_with(PNG_SIGNATURE) {
            bytes
        } else {
            let Some(encoded) = winc_editor::paste::encode_png(
                pixels.width as usize,
                pixels.height as usize,
                &pixels.rgba,
            ) else {
                self.error = Some(t!("agent-image-invalid").into());
                return false;
            };
            if encoded.len() > MAX_IMAGE_BYTES {
                self.error = Some(t!("agent-image-too-large").into());
                return false;
            }
            encoded
        };
        let scale = (96.0 / pixels.width.max(pixels.height) as f32).min(1.0);
        let width = ((pixels.width as f32 * scale).round() as u32).max(1);
        let height = ((pixels.height as f32 * scale).round() as u32).max(1);
        let preview = winc_preview::image::resize(&pixels, width, height);
        self.images.push(Rc::new(DraftImage {
            png: png.into(),
            preview,
        }));
        if self.error.as_deref().is_some_and(|error| {
            error == t!("agent-image-too-large")
                || error == t!("agent-image-invalid")
                || error == t!("agent-image-unsupported")
                || error == t!("agent-images-limit", count = MAX_IMAGES)
        }) {
            self.error = None;
        }
        true
    }
}

impl App {
    /// Returns whether a file dropped at `(x, y)` should be attached to the Agent panel.
    pub(crate) fn agent_takes_drop(&self, x: f32, y: f32) -> bool {
        self.agent
            .as_ref()
            .is_some_and(|panel| panel.shown && panel.rects.body.contains(x, y))
    }

    /// Attaches an externally or internally dropped image or text file to the Agent composer.
    pub(in crate::app) fn agent_drop_file(&mut self, path: &Path, x: f32, y: f32) {
        self.focus_agent_pane_at(x, y);
        if let Some(panel) = &mut self.agent {
            panel.clear_history_focus();
        }
        if winc_backend::fs::is_dir(path) {
            self.flash(t!("agent-drop-dir-unsupported"));
            return;
        }
        if !self.agent_project_matches() {
            return;
        }

        if winc_preview::image::is_image(path) {
            let Ok(bytes) = winc_backend::fs::read(path) else {
                self.flash(t!("agent-image-invalid"));
                return;
            };
            if let Some(panel) = &mut self.agent {
                panel.push_image_bytes(bytes);
                self.focus = Focus::Agent;
                self.request_redraw();
            }
            return;
        }

        let open_buffer = self.editor.documents.iter().find_map(|doc| {
            let matches = doc.path.as_deref() == Some(path);
            if !matches || !doc.holds_file_text() {
                return None;
            }
            let rope = doc.text().rope()?;
            let bytes = rope.len_bytes();
            if bytes == 0 || bytes >= MAX_BODY {
                return None;
            }
            Some((rope.to_string(), doc.is_dirty()))
        });
        let (text, dirty) = match open_buffer {
            Some(buf) => buf,
            None => {
                let Ok(bytes) = winc_backend::fs::read(path) else {
                    self.flash(t!("agent-no-context"));
                    return;
                };
                if bytes.is_empty() || bytes.len() >= MAX_BODY || bytes.contains(&0) {
                    self.flash(t!("agent-no-context"));
                    return;
                }
                let Ok(text) = String::from_utf8(bytes) else {
                    self.flash(t!("agent-no-context"));
                    return;
                };
                (text, false)
            }
        };
        let Some(panel) = &mut self.agent else {
            return;
        };
        let display = panel
            .root
            .as_deref()
            .and_then(|root| path.strip_prefix(root).ok())
            .or_else(|| path.file_name().map(Path::new))
            .unwrap_or(path)
            .to_string_lossy()
            .into_owned();
        let line_count = text.lines().count().max(1);
        let attached = editor::Attachment::new(display, 1, line_count, text, dirty, false);
        panel.push_attachment(attached);
        self.focus = Focus::Agent;
        self.request_redraw();
    }
}
