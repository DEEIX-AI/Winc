//! 快照保留图片的传输数据和虚拟放置，按占位格处理位置删除。

use super::*;
use crate::term::placeholder::{MAX_PLACEMENTS, VirtualPlacements};
use std::collections::{BTreeSet, VecDeque};
use std::fmt::Write;

#[derive(Debug)]
struct Image {
    id: u32,
    format: ImageFormat,
    compressed: bool,
    size: (u32, u32),
    data: Vec<u8>,
}

#[derive(Debug, Default)]
pub(super) struct Images {
    data: VecDeque<Image>,
    placements: VirtualPlacements,
    bytes: usize,
}

impl Images {
    pub(super) fn transmit(
        &mut self,
        params: Params,
        format: ImageFormat,
        size: (u32, u32),
        data: &[u8],
        events: &mut Vec<Event>,
    ) {
        let id = params.id;
        self.remove(id);
        self.placements.retain(|&(image, _), _| image != id);
        // 直接显示在光标处的图片不写入快照，无需保留数据。
        if params.action == Action::TransmitAndDisplay && !params.virtual_placement {
            return;
        }
        while self.bytes + data.len() > MAX_IMAGE_BYTES || self.data.len() >= MAX_TRACKED_DIMS {
            let Some(old) = self.data.pop_front() else {
                break;
            };
            self.bytes -= old.data.len();
            self.placements.retain(|&(image, placement_id), _| {
                if image != old.id {
                    return true;
                }
                events.push(remove_virtual(image, placement_id, true));
                false
            });
        }
        self.bytes += data.len();
        self.data.push_back(Image {
            id,
            format,
            compressed: params.compressed,
            size,
            data: data.to_vec(),
        });
    }

    fn remove(&mut self, id: u32) {
        if let Some(i) = self.data.iter().position(|img| img.id == id)
            && let Some(old) = self.data.remove(i)
        {
            self.bytes -= old.data.len();
        }
    }

    fn release(&mut self, id: u32) {
        if self
            .placements
            .range((id, 0)..=(id, u32::MAX))
            .next()
            .is_none()
        {
            self.remove(id);
        }
    }

    pub(super) fn replace_named(&mut self, p: ImagePlacement) {
        if p.placement_id != 0 {
            self.placements.remove(&(p.image_id, p.placement_id));
        }
    }
}

fn remove_virtual(id: u32, placement_id: u32, free: bool) -> Event {
    Event::Graphics(GraphicsEvent::Delete(ImageDelete::Virtual {
        id,
        placement_id,
        free,
    }))
}

impl Emulator {
    pub(super) fn place_virtual(&mut self, params: Params, dims: (u32, u32)) {
        let mut p = self.build_placement(params, dims);
        (p.line, p.col, p.alt, p.cell_x, p.cell_y, p.fit_cells) = (0, 0, false, 0, 0, true);
        let saved = &mut self.graphics.saved;
        let key = (p.image_id, p.placement_id);
        if !saved.placements.contains_key(&key)
            && saved.placements.len() >= MAX_PLACEMENTS
            && let Some(((id, placement_id), _)) = saved.placements.pop_first()
        {
            let free = id != p.image_id;
            self.events.push(remove_virtual(id, placement_id, free));
            if free {
                saved.release(id);
            }
        }
        saved.placements.insert(key, p);
        self.events.push(Event::Graphics(GraphicsEvent::Virtual(p)));
    }

    pub(super) fn delete_virtual(&mut self, del: ImageDelete, free: bool) {
        let mut removed = BTreeSet::new();
        let placements = &self.graphics.saved.placements;
        match del {
            ImageDelete::All { .. } => {
                let saved = &mut self.graphics.saved;
                saved.placements.clear();
                if free {
                    *saved = Images::default();
                }
                return;
            }
            ImageDelete::ById {
                id, placement_id, ..
            } => {
                let saved = &mut self.graphics.saved;
                saved
                    .placements
                    .retain(|&(i, p), _| i != id || (placement_id != 0 && p != placement_id));
                if free {
                    saved.release(id);
                }
                return;
            }
            ImageDelete::ByZ { z, .. } => {
                for (&key, p) in placements {
                    if p.z == z {
                        removed.insert(key);
                    }
                }
            }
            ImageDelete::ClearScreen { .. } | ImageDelete::Virtual { .. } => return,
            _ if placements.is_empty() => return,
            _ => {
                let (line, col, z) = match del {
                    ImageDelete::AtCursor { line, col, .. } => (Some(line), Some(col), None),
                    ImageDelete::AtCell { line, col, z, .. } => (Some(line), Some(col), z),
                    ImageDelete::ByCol { col, .. } => (None, Some(col), None),
                    ImageDelete::ByRow { line, .. } => (Some(line), None, None),
                    _ => return,
                };
                for (index, row) in self.screen().rows.iter().enumerate() {
                    if line.is_some_and(|l| l != self.current_line(index)) {
                        continue;
                    }
                    row.to_line().image_runs(|run| {
                        let Some(p) = run.placement(placements) else {
                            return;
                        };
                        let width = run.len.min(usize::from(p.cols) - run.col);
                        if col.is_none_or(|c| {
                            (run.start..run.start + width).contains(&usize::from(c))
                        }) && z.is_none_or(|z| p.z == z)
                        {
                            removed.insert((p.image_id, p.placement_id));
                        }
                    });
                }
            }
        }
        let saved = &mut self.graphics.saved;
        for (id, placement_id) in removed {
            saved.placements.remove(&(id, placement_id));
            self.events.push(remove_virtual(id, placement_id, free));
            if free {
                saved.release(id);
            }
        }
    }
}

impl Graphics {
    pub(in crate::term) fn write_images(&self, out: &mut String) {
        for img in &self.saved.data {
            let (w, h) = img.size;
            let id = img.id;
            let f = match img.format {
                ImageFormat::Rgb => 24,
                ImageFormat::Rgba => 32,
                ImageFormat::Png => 100,
            };
            let compression = if img.compressed { ",o=z" } else { "" };
            let _ = write!(out, "\x1b_Ga=t,q=2,i={id},f={f},s={w},v={h}{compression};");
            const ALPHABET: &[u8; 64] =
                b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            for chunk in img.data.chunks(3) {
                let group = chunk
                    .iter()
                    .enumerate()
                    .fold(0u32, |acc, (i, &b)| acc | u32::from(b) << (16 - 8 * i));
                for i in 0..4 {
                    out.push(if i <= chunk.len() {
                        char::from(ALPHABET[(group >> (18 - 6 * i) & 63) as usize])
                    } else {
                        '='
                    });
                }
            }
            out.push_str("\x1b\\");
            for (_, p) in self.saved.placements.range((id, 0)..=(id, u32::MAX)) {
                let _ = write!(
                    out,
                    "\x1b_Ga=p,q=2,U=1,i={id},p={},c={},r={},x={},y={},w={},h={},z={}\x1b\\",
                    p.placement_id, p.cols, p.rows, p.src_x, p.src_y, p.src_w, p.src_h, p.z
                );
            }
        }
    }
}
