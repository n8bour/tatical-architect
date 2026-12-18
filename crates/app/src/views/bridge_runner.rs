//! Shared helpers for off-thread FM27 bridge jobs with panic-safe completion flags.

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

/// Marks an async background bridge job finished even on early `?` returns or panics.
pub struct DoneGuard(pub Arc<AtomicBool>);

impl Drop for DoneGuard {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}
