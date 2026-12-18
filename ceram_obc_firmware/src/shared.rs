//! A peripheral or piece of state shared between tasks.
//!
//! All tasks run on the single thread-mode executor, so a synchronous borrow can never be
//! interrupted by another task. Borrows must not be held across `.await`; the closure API
//! enforces that. Re-entrant borrows (e.g. a log sink that uses the bus being borrowed) return
//! `None` instead of panicking. Access from interrupt context returns `None` too.

use core::cell::RefCell;

pub struct Shared<T>(RefCell<Option<T>>);

// SAFETY: the contents are only accessed in thread mode (checked in `try_with`), and the only
// thread-mode code is the single executor, so there is never concurrent access.
unsafe impl<T> Sync for Shared<T> {}

fn in_thread_mode() -> bool {
    #[cfg(target_os = "none")]
    {
        cortex_m::peripheral::SCB::vect_active()
            == cortex_m::peripheral::scb::VectActive::ThreadMode
    }
    #[cfg(not(target_os = "none"))]
    {
        true
    }
}

impl<T> Shared<T> {
    pub const fn uninit() -> Self {
        Self(RefCell::new(None))
    }

    pub const fn new(v: T) -> Self {
        Self(RefCell::new(Some(v)))
    }

    /// # Panics
    /// If called outside thread mode or while borrowed (both are bugs at init time).
    pub fn init(&self, v: T) {
        assert!(in_thread_mode());
        *self.0.borrow_mut() = Some(v);
    }

    /// Run `f` with exclusive access. `None` if uninitialized, already borrowed, or not in
    /// thread mode.
    pub fn try_with<R>(&self, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        if !in_thread_mode() {
            return None;
        }
        let mut b = self.0.try_borrow_mut().ok()?;
        b.as_mut().map(f)
    }
}
