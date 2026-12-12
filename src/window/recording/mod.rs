//! Capture controls use independent, undecorated windows. Only the button
//! accepts pointer events. Native shadows are disabled so every painted pixel
//! belongs to one of the tested physical rectangles.
mod input;
#[cfg(target_os = "macos")]
mod macos;
mod paint;
mod placement;
#[cfg(test)]
mod tests;
mod widget;
#[cfg(windows)]
mod windows;
pub(crate) use placement::Placement;
use placement::{Display, Part, Zone, displays, layout};

use crate::{
    graphics::fonts::Fonts,
    recording::{Stage, Status},
    settings::Theme,
};

use std::time::{Duration, Instant};

use widget::Widget;
use winit::event_loop::ActiveEventLoop;

pub(crate) struct Hud {
    widgets: Vec<Widget>,
    zones: Vec<Zone>,
    displays: Vec<Display>,
    fonts: Fonts,
    shortcut: Option<String>,
    theme: Theme,
    border: bool,
    status: Option<Status>,
    hover: Option<Instant>,
    pressed: bool,
    tip: bool,
    dirty: bool,
    moved: bool,
}

impl Hud {
    pub fn new(border: bool) -> Self {
        Self {
            widgets: vec![],
            zones: vec![],
            displays: vec![],
            fonts: Fonts::default(),
            shortcut: None,
            theme: Theme::System,
            border,
            status: None,
            hover: None,
            pressed: false,
            tip: false,
            dirty: false,
            moved: true,
        }
    }

    pub fn hide(&mut self) {
        self.widgets.clear();
        self.zones.clear();
        self.hover = None;
        self.pressed = false;
        self.tip = false;
    }

    pub fn can_stop(&self) -> bool {
        self.widgets.iter().any(|w| w.zone.part == Part::Button)
    }

    pub fn set_preferences(&mut self, shortcut: Option<String>, theme: Theme) {
        if self.shortcut != shortcut || self.theme != theme {
            self.shortcut = shortcut;
            self.theme = theme;
            self.dirty = true;
        }
    }

    #[cfg(any(windows, test))]
    pub fn invalidate_placement(&mut self) {
        self.hide();
        self.moved = true;
    }

    // A timer change only affects the label. Retain the native position
    // checks even on this fast path so a moved window cannot cover the target.
    fn timer_only(&self, status: &Status, displays: &[Display]) -> bool {
        !self.moved
            && self.displays == displays
            && self.status.as_ref().is_some_and(|previous| {
                status.stage == Stage::Capturing
                    && previous.stage == Stage::Capturing
                    && previous.id == status.id
                    && previous.is_gif == status.is_gif
                    && previous.audio == status.audio
                    && previous.timer != status.timer
            })
    }

    pub fn update(
        &mut self,
        el: &ActiveEventLoop,
        placement: &Placement,
        status: Status,
        now: Instant,
    ) -> Option<Instant> {
        let expired = self.hover.map(|at| at + Duration::from_millis(500));
        let tip = expired.is_some_and(|at| now >= at);
        let next = expired.filter(|at| *at > now);
        let changed = self.status.as_ref() != Some(&status);
        let label_only = (self.moved || changed)
            && self.refresh_placement(el, placement, &status)
            && !self.dirty
            && self.tip == tip;
        if changed || self.dirty || self.tip != tip {
            self.dirty = false;
            self.tip = tip && self.hover.is_some();
            let hint = self
                .tip
                .then(|| control_hint(status.stage, self.shortcut.as_deref()));
            let result = self
                .widgets
                .iter_mut()
                .filter(|w| !label_only || w.zone.part == Part::Label)
                .try_for_each(|w| {
                    w.paint(
                        &mut self.fonts,
                        &status,
                        self.hover.is_some(),
                        self.pressed,
                        hint.as_deref(),
                        self.theme,
                    )
                });
            if let Err(error) = result {
                eprintln!("Не удалось показать панель записи. {error:#}");
                self.widgets.clear();
            }
            self.status = Some(status);
        }
        next
    }

    /// Returns true if the existing widgets need only a new time label.
    fn refresh_placement(
        &mut self,
        el: &ActiveEventLoop,
        placement: &Placement,
        status: &Status,
    ) -> bool {
        let all: Vec<_> = displays(el).collect();
        let position_ok = self.widgets.len() == self.zones.len()
            && self.widgets.iter().all(Widget::correct_position);
        if position_ok && self.timer_only(status, &all) {
            return true;
        }
        self.moved = false;
        self.displays = all;
        let zones = layout(placement, &self.displays, status, self.border);
        let expired_countdown = self
            .status
            .as_ref()
            .is_some_and(|previous| matches!(previous.stage, Stage::Countdown(_)))
            && !matches!(status.stage, Stage::Countdown(_));
        if expired_countdown || zones != self.zones || !position_ok {
            self.replace_widgets(
                el,
                zones,
                expired_countdown,
                matches!(status.stage, Stage::Countdown(_)),
            );
            self.dirty = true;
        }
        false
    }

    fn replace_widgets(
        &mut self,
        el: &ActiveEventLoop,
        zones: Vec<Zone>,
        expired_countdown: bool,
        countdown: bool,
    ) {
        // In particular drop the centered countdown before the worker
        // can sample the first frame, even when panel creation fails.
        if expired_countdown || self.zones.get(..2) != zones.get(..2) {
            self.hide();
        } else {
            // A first frame adds borders. Keep an already pressed
            // stop button alive until its corresponding mouse-up.
            self.widgets
                .retain(|w| w.zone.part != Part::Border && w.correct_position());
            if self.widgets.len() != 2 {
                self.hide();
            }
        }
        self.zones = zones;

        for zone in &self.zones[self.widgets.len()..] {
            match Widget::new(el, *zone, countdown) {
                Ok(w) => self.widgets.push(w),
                Err(error) => {
                    eprintln!("Не удалось показать панель записи. {error:#}");
                    if zone.part != Part::Border {
                        self.widgets.clear();
                        break;
                    }
                }
            }
        }
    }
}

fn control_hint(stage: Stage, shortcut: Option<&str>) -> String {
    match (stage, shortcut) {
        (Stage::Countdown(_), Some(key)) => format!("Отмена · Esc / {key}"),
        (Stage::Countdown(_), None) => "Отмена · Esc".into(),
        (_, Some(key)) => format!("Стоп · {key}"),
        (_, None) => "Стоп".into(),
    }
}
