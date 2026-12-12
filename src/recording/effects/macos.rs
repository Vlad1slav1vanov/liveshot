use super::Sink;
use block2::{DynBlock, RcBlock};
use std::{
    ffi::c_void,
    ptr::NonNull,
    time::{Duration, Instant},
};

unsafe extern "C" {
    fn ls_watch_clicks(pressed: &DynBlock<dyn Fn(f64, f64, f64)>) -> *mut c_void;
    fn ls_clicks_available(monitor: *mut c_void) -> bool;
    fn ls_unwatch_clicks(monitor: *mut c_void);
}

// NonNull keeps this token on the AppKit thread.
pub(super) struct Monitor(NonNull<c_void>);

impl Monitor {
    pub(super) fn open(sink: Sink) -> Option<Self> {
        let pressed = RcBlock::new(move |x: f64, y: f64, age: f64| {
            if let Ok(delay) = Duration::try_from_secs_f64(age)
                && let Some(at) = Instant::now().checked_sub(delay)
            {
                sink.pressed((x, y), at);
            }
        });
        // The global monitor copies the block, retaining only this session.
        NonNull::new(unsafe { ls_watch_clicks(&pressed) }).map(Self)
    }

    pub(super) fn available(&self) -> bool {
        unsafe { ls_clicks_available(self.0.as_ptr()) }
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        unsafe { ls_unwatch_clicks(self.0.as_ptr()) };
    }
}
