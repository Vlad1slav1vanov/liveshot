//! Only the recording worker samples the pointer. The UI thread owns the
//! subscription and shares a bounded set of unexpired presses with that worker.
#[cfg(any(windows, target_os = "macos"))]
mod input;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;
#[cfg(any(windows, target_os = "macos"))]
pub(crate) use input::Controller;

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tiny_skia::IntRect;

pub(super) const LIFETIME: Duration = Duration::from_millis(400);
const MAX_PRESSES: usize = 64;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Click {
    pub(crate) position: (i32, i32),
    pub(crate) at: Instant,
}

#[derive(Debug, Default)]
pub(crate) struct Sample {
    pub(crate) pointer: Option<(i32, i32)>,
    pub(crate) clicks: Vec<Click>,
    pub(crate) scale: f32,
}

/// Both the captured image and OS desktop coordinates are already rotated
/// into display orientation. Map each axis once, before subtracting the crop.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Area {
    origin: (f64, f64),
    extent: (f64, f64),
    pixels: (u32, u32),
    crop: IntRect,
    scale: f32,
}

impl Area {
    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) fn new(_id: usize, display: IntRect, crop: IntRect, scale: f32) -> Self {
        #[cfg(target_os = "macos")]
        let (origin, extent) = {
            // Quartz origins are in points, including on mixed-scale desktops.
            let bounds = core_graphics::display::CGDisplay::new(_id as u32).bounds();
            (
                (bounds.origin.x, bounds.origin.y),
                (bounds.size.width, bounds.size.height),
            )
        };
        #[cfg(windows)]
        let (origin, extent) = (
            (f64::from(display.x()), f64::from(display.y())),
            (f64::from(display.width()), f64::from(display.height())),
        );
        Self {
            origin,
            extent,
            pixels: (display.width(), display.height()),
            crop,
            scale,
        }
    }

    fn local(self, (x, y): (f64, f64)) -> Option<(i32, i32)> {
        let axis = |value, origin, extent, pixels| {
            let delta: f64 = value - origin;
            (0.0..extent)
                .contains(&delta)
                .then(|| (delta * f64::from(pixels) / extent).floor() as i32)
        };
        let x = axis(x, self.origin.0, self.extent.0, self.pixels.0)? - self.crop.x();
        let y = axis(y, self.origin.1, self.extent.1, self.pixels.1)? - self.crop.y();
        ((0..self.crop.width() as i32).contains(&x) && (0..self.crop.height() as i32).contains(&y))
            .then_some((x, y))
    }
}

#[derive(Debug, Default)]
struct State {
    area: Option<Area>,
    highlight_since: Option<Instant>,
    clicks_since: Option<Instant>,
    changed: Option<Instant>,
    generation: u64,
    presses: VecDeque<Click>,
}

impl State {
    fn update(&mut self, highlight: bool, clicks: bool, at: Instant) {
        if self.changed.is_some_and(|last| at < last) {
            return;
        }
        self.changed = Some(at);
        if self.highlight_since.is_some() != highlight {
            self.highlight_since = highlight.then_some(at);
        }
        if self.clicks_since.is_some() != clicks {
            self.clicks_since = clicks.then_some(at);
            self.invalidate();
        }
    }

    fn invalidate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.presses.clear();
    }

    fn expire(&mut self, at: Instant) {
        self.presses
            .retain(|press| at.saturating_duration_since(press.at) < LIFETIME);
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Effects(Arc<Mutex<State>>);

impl Effects {
    #[cfg(all(test, any(windows, target_os = "macos")))]
    pub(crate) fn enabled(&self) -> (bool, bool) {
        let state = self.state();
        (
            state.highlight_since.is_some(),
            state.clicks_since.is_some(),
        )
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn sample(&self, at: Instant) -> Sample {
        self.sample_with(at, || {
            #[cfg(target_os = "macos")]
            return crate::capture::mac_cursor_location()
                .ok()
                .map(|p| (p.x, p.y));
            #[cfg(windows)]
            return windows::pointer();
            #[cfg(target_os = "linux")]
            None
        })
    }

    fn sample_with(&self, at: Instant, pointer: impl FnOnce() -> Option<(f64, f64)>) -> Sample {
        let mut state = self.state();
        let Some(area) = state.area else {
            return Sample::default();
        };
        let highlight = state.highlight_since.is_some_and(|since| since <= at);
        state.expire(at);
        let clicks = state
            .presses
            .iter()
            .copied()
            .filter(|p| p.at <= at)
            .collect();
        // OS calls never hold the lock needed by Stop or the event loop.
        drop(state);
        Sample {
            pointer: if highlight {
                pointer().and_then(|pos| area.local(pos))
            } else {
                None
            },
            clicks,
            scale: area.scale,
        }
    }
}

/// A callback retained by the OS can outlive its registration. Only accept
/// events from the current registration, including after a quick off/on.
struct Sink {
    effects: Effects,
    generation: u64,
    since: Instant,
}

impl Sink {
    fn new(effects: &Effects, since: Instant) -> Self {
        Self {
            effects: effects.clone(),
            generation: effects.state().generation,
            since,
        }
    }

    fn pressed(&self, position: (f64, f64), at: Instant) {
        let mut state = self.effects.state();
        if self.generation != state.generation
            || at < self.since
            || state.clicks_since.is_none_or(|since| at < since)
        {
            return;
        }
        let Some(position) = state.area.and_then(|area| area.local(position)) else {
            return;
        };
        state.expire(at);
        if state.presses.len() == MAX_PRESSES {
            state.presses.pop_front();
        }
        let index = state.presses.partition_point(|p| p.at <= at);
        state.presses.insert(index, Click { position, at });
    }
}
