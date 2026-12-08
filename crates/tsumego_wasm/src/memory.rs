//! Identify allocation traps so the Worker can discard the Wasm instance.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, Ordering};

use tsumego_core::solver::tsumego_spec;
use wasm_bindgen::prelude::*;

static ALLOCATION_FAILED: AtomicBool = AtomicBool::new(false);

struct Allocator;

#[global_allocator]
static ALLOCATOR: Allocator = Allocator;

impl Allocator {
    fn check(pointer: *mut u8) -> *mut u8 {
        if pointer.is_null() {
            ALLOCATION_FAILED.store(true, Ordering::Relaxed);
        }
        pointer
    }
}

// SAFETY: All operations forward the original pointer and layout to System.
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        Self::check(unsafe { System.alloc(layout) })
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        Self::check(unsafe { System.alloc_zeroed(layout) })
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        Self::check(unsafe { System.realloc(ptr, layout, size) })
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[wasm_bindgen]
pub fn set_memory_stop(pages: usize) {
    tsumego_spec::set_wasm_memory_stop(pages);
}

#[wasm_bindgen]
pub fn allocation_failed() -> bool {
    ALLOCATION_FAILED.load(Ordering::Relaxed)
}
