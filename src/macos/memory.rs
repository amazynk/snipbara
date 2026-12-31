//! macOS keeps freed memory for the next block of that size, and a picture of
//! a display is up to 60 MB, a long page a gigabyte. So blocks of that size
//! come from here. The largest go straight back. Others wait for the next
//! picture, as long as somebody captures or edits something.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    ffi::{c_int, c_void},
    mem, ptr,
    sync::nonpoison::Mutex,
};

const LARGE: usize = 16 << 20;

/// More than one frame of an 8K display. An export goes through frames so
/// quickly that new memory for each of them slows it down.
const HUGE: usize = 128 << 20;

// From sys/mman.h.
const READ_AND_WRITE: c_int = 0x01 | 0x02;
const PRIVATE_AND_EMPTY: c_int = 0x0002 | 0x1000;
unsafe extern "C" {
    fn mmap(
        at: *mut c_void,
        size: usize,
        access: c_int,
        kind: c_int,
        file: c_int,
        offset: i64,
    ) -> *mut c_void;
    fn munmap(at: *mut c_void, size: usize) -> c_int;
}

/// The address and size of a free block, or zeros.
type Block = (usize, usize);

struct Waiting {
    /// The oldest first.
    blocks: [Block; 4],
    /// Someone is likely to need another one soon.
    busy: bool,
}

static WAITING: Mutex<Waiting> = Mutex::new(Waiting {
    blocks: [(0, 0); 4],
    busy: true,
});

/// Keep a few blocks for the next picture from now on.
pub fn save_up() {
    WAITING.lock().busy = true;
}

/// Free what waits, and whatever is let go of later. Two displays leave 90 MB
/// behind after a single choice, and Snipbara may not do anything else for
/// hours. A card or a pinned picture can also leave in the meantime.
pub fn give_back() {
    let mut waiting = WAITING.lock();
    waiting.busy = false;
    let all = mem::take(&mut waiting.blocks);
    drop(waiting);
    all.into_iter().for_each(release);
}

fn release((at, size): Block) {
    if size > 0 {
        // SAFETY: the block came from `fresh` with this size, and nobody has
        // it any more.
        unsafe { munmap(ptr::with_exposed_provenance_mut(at), size) };
    }
}

/// Let a block wait, in the place of the oldest if there are too many.
/// Whoever finds the others locked doesn't wait for them.
fn keep(at: *mut u8, size: usize) {
    let block = (at.expose_provenance(), size);
    let waiting = WAITING.try_lock().ok();
    let Some(mut waiting) = waiting.filter(|w| w.busy && size < HUGE) else {
        return release(block);
    };
    let blocks = &mut waiting.blocks;
    let place = blocks.iter().position(|b| b.1 == 0).unwrap_or(0);
    let old = mem::replace(&mut blocks[place], block);
    blocks[place..].rotate_left(1);
    drop(waiting);
    release(old);
}

/// A block of this size that waited. What was in it is still there.
fn again(size: usize) -> Option<*mut u8> {
    let mut waiting = WAITING.try_lock().ok()?;
    let block = waiting.blocks.iter_mut().rfind(|b| b.1 == size)?;
    Some(ptr::with_exposed_provenance_mut(mem::take(block).0))
}

/// A new block, full of zeros.
fn fresh(size: usize) -> *mut u8 {
    let (access, kind) = (READ_AND_WRITE, PRIVATE_AND_EMPTY);
    // SAFETY: asks for a block at any address.
    let block = unsafe { mmap(ptr::null_mut(), size, access, kind, -1, 0) };
    if block.addr() == usize::MAX {
        return ptr::null_mut();
    }
    block.cast()
}

pub struct Memory;

/// Whether a block comes from here. Its layout says so again when it is
/// freed.
fn ours(layout: Layout) -> bool {
    layout.size() >= LARGE && layout.align() <= 4096
}

// SAFETY: `ours` gives a block back to where it came from. Blocks from here
// start with a page and overlap nothing, and one that waited has one owner
// again. Only small blocks are ever needed for the lock, and those come from
// the system.
unsafe impl GlobalAlloc for Memory {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if !ours(layout) {
            return unsafe { System.alloc(layout) };
        }
        again(layout.size()).unwrap_or_else(|| fresh(layout.size()))
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if !ours(layout) {
            return unsafe { System.alloc_zeroed(layout) };
        }
        let Some(block) = again(layout.size()) else {
            return fresh(layout.size());
        };
        // SAFETY: nobody else has the block, and it has this size.
        unsafe { block.write_bytes(0, layout.size()) };
        block
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        if ours(layout) {
            keep(block, layout.size());
        } else {
            unsafe { System.dealloc(block, layout) }
        }
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: the caller keeps the rules for sizes.
        let new = unsafe { Layout::from_size_align_unchecked(size, layout.align()) };
        if !ours(layout) && !ours(new) {
            return unsafe { System.realloc(block, layout, size) };
        }
        let moved = unsafe { self.alloc(new) };
        if !moved.is_null() {
            unsafe {
                ptr::copy_nonoverlapping(block, moved, layout.size().min(size));
                self.dealloc(block, layout);
            }
        }
        moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An old picture in new memory would end up in someone else's file.
    /// Memory that waited too long made Snipbara look three times as large.
    #[test]
    fn a_used_block_comes_back_empty_and_goes_when_asked() {
        // No other test has a block of this size.
        let size = LARGE + 12_345;
        let old = vec![7_u8; size];
        let at = old.as_ptr().addr();
        drop(old);
        let waits = |at| WAITING.lock().blocks.contains(&(at, size));
        assert!(waits(at));
        let new = vec![0_u8; size];
        assert_eq!(new.as_ptr().addr(), at);
        assert!(new.iter().all(|byte| *byte == 0));
        let pinned = vec![7_u8; size];
        drop(new);
        give_back();
        assert!(!waits(at));
        // Someone takes a pinned picture away much later.
        let at = pinned.as_ptr().addr();
        drop(pinned);
        assert!(!waits(at));
        save_up();
        // Growing keeps what was there, on the way in and further on.
        let mut long: Vec<u8> = (0..LARGE - 1).map(|i| i as u8).collect();
        long.extend((LARGE - 1..LARGE + 9).map(|i| i as u8));
        long.reserve(size);
        assert!(long.iter().enumerate().all(|(i, byte)| *byte == i as u8));
    }
}
