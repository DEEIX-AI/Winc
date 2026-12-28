//! 十六进制视图的测试：跨块读取、文件变化后重新打开、选区与复制的写法。

use super::*;
use crate::test_util::scratch;

#[test]
fn bytes_are_read_across_blocks_and_files_reload() {
    let dir = scratch("hex-read");
    let path = dir.join("data.bin");
    let data: Vec<u8> = (0..BLOCK * 2 + 10).map(|i| (i % 251) as u8).collect();
    std::fs::write(&path, &data).unwrap();
    let mut view = HexView::open(&path);
    assert_eq!(view.size(), data.len() as u64);
    assert_eq!(view.rows(), data.len().div_ceil(ROW as usize));
    let from = BLOCK - 3;
    assert_eq!(view.bytes(from, 8), data[from as usize..from as usize + 8]);
    // 读到文件末尾为止。
    let tail = data.len() as u64 - 4;
    assert_eq!(view.bytes(tail, 100), data[tail as usize..]);
    assert!(view.bytes(data.len() as u64, 4).is_empty());

    view.move_to(tail + 2, false);
    std::fs::write(&path, b"MZ\x90\x00").unwrap();
    let metadata = winc_backend::fs::metadata(&path).unwrap();
    assert!(view.outdated(&metadata));
    view.refresh(&metadata);
    assert_eq!((view.size(), view.rows()), (4, 1));
    assert_eq!(view.bytes(0, 16), b"MZ\x90\x00");
    assert_eq!(view.selection(), 3..4);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn overwrites_visible_bytes_with_undo_and_redo() {
    let dir = scratch("hex-edit");
    let path = dir.join("data.bin");
    std::fs::write(&path, b"0123456789ABCDEF").unwrap();
    let mut view = HexView::open(&path);
    assert!(!view.is_dirty());

    view.overwrite(2, b"XY");
    assert_eq!(view.bytes(0, 6), b"01XY45");
    assert!(view.is_dirty());

    assert!(view.undo());
    assert_eq!(view.bytes(0, 6), b"012345");
    assert!(!view.is_dirty());
    assert!(!view.undo());

    assert!(view.redo());
    assert_eq!(view.bytes(0, 6), b"01XY45");
    assert!(view.is_dirty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn selection_overwrite_and_clear_stay_within_size() {
    let dir = scratch("hex-edit-selection");
    let path = dir.join("data.bin");
    std::fs::write(&path, b"01234567").unwrap();
    let mut view = HexView::open(&path);

    view.move_to(3, false);
    view.move_to(1, true);
    assert_eq!(view.selection(), 1..4);
    assert_eq!(view.overwrite_selection(b"AB"), 2);
    assert_eq!(view.bytes(0, 8), b"0AB34567");
    assert_eq!(view.head, 3);

    view.move_to(5, false);
    assert_eq!(view.clear_selection(), 1);
    assert_eq!(view.bytes(0, 8), b"0AB34\x0067");
    assert!(view.undo());
    assert_eq!(view.bytes(0, 8), b"0AB34567");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn save_writes_changed_ranges_in_place() {
    let dir = scratch("hex-edit-save");
    let path = dir.join("data.bin");
    let mut data = vec![b'.'; BLOCK as usize * 2 + 8];
    data[3] = 0x11;
    data[BLOCK as usize + 5] = 0x22;
    std::fs::write(&path, &data).unwrap();
    let mut view = HexView::open(&path);

    view.overwrite(3, &[0xAA, 0xBB]);
    view.overwrite(BLOCK + 5, &[0xCC]);
    assert_eq!(view.bytes(2, 4), b".\xAA\xBB.");
    let metadata = view.save().unwrap();
    assert_eq!(metadata.len, data.len() as u64);
    assert!(!view.is_dirty());
    assert_eq!(std::fs::read(&path).unwrap()[3], 0xAA);
    assert_eq!(std::fs::read(&path).unwrap()[BLOCK as usize + 5], 0xCC);
    assert_eq!(view.bytes(BLOCK + 4, 3), b".\xCC.");

    let reopened = HexView::open(&path);
    assert_eq!(reopened.bytes(3, 2), b"\xAA\xBB");
    assert_eq!(reopened.bytes(BLOCK + 5, 1), b"\xCC");
    assert!(!view.outdated(&metadata));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn nibble_steps_and_single_digit_edits() {
    let dir = scratch("hex-nibble");
    let path = dir.join("data.bin");
    std::fs::write(&path, b"\x12\x34").unwrap();
    let mut view = HexView::open(&path);

    assert_eq!(view.nibble, Nibble::High);
    view.step_nibble(false, false);
    assert_eq!((view.head, view.nibble), (0, Nibble::High));

    assert!(view.replace_nibble(0, Nibble::Low, 0xF));
    assert_eq!(view.bytes(0, 2), b"\x1F\x34");
    assert!(view.undo());
    assert_eq!(view.bytes(0, 2), b"\x12\x34");

    assert!(view.clear_nibble(1, Nibble::High));
    assert_eq!(view.bytes(0, 2), b"\x12\x04");

    for _ in 0..5 {
        view.step_nibble(true, false);
    }
    assert_eq!((view.head, view.nibble), (1, Nibble::Low));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn undoing_every_edit_leaves_no_patches() {
    let dir = scratch("hex-undo-clean");
    let path = dir.join("data.bin");
    std::fs::write(&path, b"\x12\x34").unwrap();
    let mut view = HexView::open(&path);

    view.overwrite(0, b"\xAB\xCD");
    assert!(view.is_dirty());
    assert!(view.undo());
    assert!(!view.is_dirty());
    assert!(view.patches().is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn concurrent_edit_after_save_job_keeps_the_change_dirty() {
    let dir = scratch("hex-concurrent");
    let path = dir.join("data.bin");
    std::fs::write(&path, b"\x01\x02").unwrap();
    let mut view = HexView::open(&path);

    view.overwrite(0, &[0xAA]);
    let patches = view.patches();
    let metadata = winc_backend::fs::metadata(&path).unwrap();
    // 后台保存写完，期间用户又编辑了另一个字节。
    view.mark_saved_patches(&patches, metadata, false);
    assert!(!view.is_dirty());
    view.overwrite(1, &[0xBB]);
    assert!(view.is_dirty());
    assert_eq!(view.patches(), vec![(1, 0xBB)]);
    assert_eq!(view.mtime(), metadata.modified);

    // 保存期间没有新编辑时，写回的改动连同撤销栈一起清空。
    view.overwrite(0, &[0xCC]);
    let patches = view.patches();
    let metadata = winc_backend::fs::metadata(&path).unwrap();
    view.mark_saved_patches(&patches, metadata, true);
    assert!(!view.is_dirty());
    assert!(!view.undo());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn undo_after_reading_later_blocks_does_not_underflow() {
    let dir = scratch("hex-undo-later-blocks");
    let path = dir.join("data.bin");
    let mut data = vec![b'.'; BLOCK as usize * 3 + 8];
    data[0] = 0x12;
    std::fs::write(&path, &data).unwrap();
    let mut view = HexView::open(&path);

    view.replace_byte(0, 0xAB);
    // 缓存更像最近使用的后续块，再撤销块 0 的编辑。
    assert_eq!(view.bytes(BLOCK * 2, 1), b".");
    assert!(view.undo());
    assert_eq!(view.bytes(0, 1), b"\x12");
    assert!(!view.is_dirty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn editing_back_to_original_clears_dirty() {
    let dir = scratch("hex-edit-back");
    let path = dir.join("data.bin");
    std::fs::write(&path, b"\x01\x02").unwrap();
    let mut view = HexView::open(&path);

    view.replace_byte(0, 0xA1);
    assert!(view.is_dirty());
    view.replace_byte(0, 0x01);
    assert!(!view.is_dirty());
    assert!(view.patches().is_empty());
    assert!(view.undo());
    assert_eq!(view.bytes(0, 2), b"\xA1\x02");
    assert!(view.is_dirty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn fetched_bytes_overlay_patches_for_the_range() {
    let mut data = vec![0x11, 0x22, 0x33, 0x44];
    overlay_patches(&mut data, 1, &[(1, 0xAA), (4, 0xBB), (9, 0xCC)]);
    assert_eq!(data, vec![0xAA, 0x22, 0x33, 0xBB]);
}

#[test]
fn refresh_discards_undo_and_redo() {
    let dir = scratch("hex-refresh-history");
    let path = dir.join("data.bin");
    std::fs::write(&path, b"\x01\x02\x03").unwrap();
    let mut view = HexView::open(&path);

    view.replace_byte(0, 0xA1);
    assert!(view.undo());
    assert!(!view.is_dirty());
    std::fs::write(&path, b"\x09").unwrap();
    let metadata = winc_backend::fs::metadata(&path).unwrap();
    view.refresh(&metadata);
    assert!(!view.undo());
    assert!(!view.redo());
    assert_eq!(view.bytes(0, 1), b"\x09");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn mark_saved_patches_keeps_reverts_made_during_save() {
    let dir = scratch("hex-save-revert");
    let path = dir.join("data.bin");
    std::fs::write(&path, b"\x01\x02").unwrap();
    let mut view = HexView::open(&path);

    view.replace_byte(0, 0xAA);
    let patches = view.patches();
    // 后台保存进行中把字节改回磁盘原值。
    view.replace_byte(0, 0x01);
    assert!(!view.is_dirty());
    view.mark_saved_patches(&patches, winc_backend::fs::metadata(&path).unwrap(), false);
    assert_eq!(view.bytes(0, 2), b"\x01\x02");
    assert!(view.is_dirty());
    assert_eq!(view.patches(), vec![(0, 0x01)]);
    std::fs::remove_dir_all(&dir).unwrap();
}
