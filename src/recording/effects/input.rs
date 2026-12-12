#[cfg(target_os = "macos")]
use super::macos::Monitor;
#[cfg(windows)]
use super::windows::Monitor;
use super::{Area, Effects, Sink};
use crate::settings::Settings;
use std::time::{Duration, Instant};

/// Lives only on the UI thread. The worker gets a fresh Effects handle for
/// each session and never receives native resources or toggle commands.
pub(crate) struct Controller {
    pub(crate) cursor: bool,
    pub(crate) effects: Effects,
    monitor: Option<Monitor>,
    pub(crate) unavailable: bool,
    check_at: Option<Instant>,
}

impl Controller {
    pub(crate) fn new(profile: &Settings, now: Instant) -> Self {
        let effects = Effects::default();
        effects.state().update(
            profile.show_cursor && profile.highlight_cursor,
            profile.show_cursor && profile.show_clicks,
            now,
        );
        Self {
            cursor: profile.show_cursor,
            effects,
            monitor: None,
            unavailable: false,
            check_at: None,
        }
    }

    pub(crate) fn prepare(&self, area: Area) {
        self.effects.state().area = Some(area);
    }

    pub(crate) fn update(&mut self, profile: &Settings, now: Instant) {
        self.effects.state().update(
            self.cursor && profile.highlight_cursor,
            self.cursor && profile.show_clicks,
            now,
        );
        if self.effects.state().clicks_since.is_none() {
            self.disconnect(false);
        } else if !self.unavailable && self.monitor.is_none() {
            self.connect(now);
        }
    }

    pub(crate) fn connect(&mut self, now: Instant) {
        self.connect_with(now, Monitor::open);
    }

    fn connect_with(&mut self, now: Instant, open: impl FnOnce(Sink) -> Option<Monitor>) {
        if self.monitor.is_some() || self.effects.state().clicks_since.is_none() {
            return;
        }
        self.monitor = open(Sink::new(&self.effects, now));
        self.unavailable = self.monitor.is_none();
        if self.unavailable {
            self.effects.state().invalidate();
        }
        self.check_at = self.monitor.as_ref().map(|_| now + Duration::from_secs(1));
    }

    pub(crate) fn check(
        &mut self,
        now: Instant,
        display_present: impl FnOnce() -> bool,
    ) -> Option<Instant> {
        if now >= self.check_at? {
            if !display_present() || !self.monitor.as_ref()?.available() {
                self.disconnect(true);
            } else {
                self.check_at = Some(now + Duration::from_secs(1));
            }
        }
        self.check_at
    }

    fn disconnect(&mut self, unavailable: bool) {
        self.effects.state().invalidate();
        self.monitor = None;
        self.unavailable = unavailable;
        self.check_at = None;
    }

    pub(crate) fn stop(&mut self) {
        self.disconnect(false);
        let mut state = self.effects.state();
        state.highlight_since = None;
        state.clicks_since = None;
        state.area = None;
    }

    #[cfg(windows)]
    pub(crate) fn button_pressed(&self, tray: Option<&crate::controls::TrayIcon>) {
        if let Some(monitor) = &self.monitor {
            monitor.pressed(tray);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::effects::tests::area;

    #[test]
    fn denied_or_lost_access_clears_pulses_and_keeps_the_saved_selection_for_retry() {
        let start = Instant::now();
        let profile = Settings {
            highlight_cursor: true,
            show_clicks: true,
            ..Default::default()
        };
        let mut controller = Controller::new(&profile, start);
        controller.prepare(area());
        let point = (-800., -140.);
        let mut delayed = None;
        controller.connect_with(start, |sink| {
            delayed = Some(sink);
            None
        });
        assert!(controller.unavailable);
        let now = start + Duration::from_millis(50);
        delayed.unwrap().pressed(point, now);
        let sample = controller.effects.sample_with(now, || Some(point));
        assert_eq!(sample.pointer, Some((220, 40)));
        assert!(sample.clicks.is_empty());
        assert_eq!(controller.effects.enabled(), (true, true));
        let mut retried = false;
        let worker = controller.effects.clone();
        controller.connect_with(now, |sink| {
            retried = true;
            sink.pressed(point, start);
            assert!(worker.sample_with(now, || None).clicks.is_empty());
            sink.pressed(point, now);
            assert_eq!(worker.sample_with(now, || None).clicks.len(), 1);
            None
        });
        assert!(retried && profile.show_clicks);
        controller.check_at = Some(now);
        assert!(controller.check(now, || false).is_none());
        assert!(controller.unavailable);
        controller.update(
            &Settings {
                show_clicks: false,
                ..profile
            },
            now,
        );
        assert!(!controller.unavailable);
        controller.connect_with(now, |_| panic!("disabled"));
        controller.stop();
        assert_eq!(controller.effects.enabled(), (false, false));
    }
}
