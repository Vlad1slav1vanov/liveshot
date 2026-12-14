//! Capture controls use independent, undecorated windows. Only the buttons
//! accept pointer events. Native shadows are disabled so every painted pixel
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
use paint::Appearance;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HudAction {
    Handled,
    Stop,
    ToggleHighlight,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Highlight {
    pub(crate) checked: bool,
    pub(crate) suspended: bool,
}

pub(crate) struct Hud {
    widgets: Vec<Widget>,
    zones: Vec<Zone>,
    displays: Vec<Display>,
    fonts: Fonts,
    shortcut: Option<String>,
    theme: Theme,
    border: bool,
    status: Option<Status>,
    hover: Option<(Part, Instant)>,
    pressed: Option<Part>,
    tip: Option<Part>,
    highlight: Highlight,
    highlight_error: bool,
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
            pressed: None,
            tip: None,
            highlight: Highlight::default(),
            highlight_error: false,
            dirty: false,
            moved: true,
        }
    }

    pub fn hide(&mut self) {
        self.widgets.clear();
        self.zones.clear();
        self.hover = None;
        self.pressed = None;
        self.tip = None;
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

    pub fn set_highlight(&mut self, highlight: Highlight) {
        if self.highlight != highlight {
            self.highlight = highlight;
            self.set_highlight_error(false);
            self.dirty = true;
        }
    }

    pub fn set_highlight_error(&mut self, failed: bool) {
        self.dirty |= self.highlight_error != failed;
        self.highlight_error = failed;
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
        let hover_hint = |(part, entered)| (part, entered + Duration::from_millis(500));
        let changed = self.status.as_ref() != Some(&status);
        let stable = (self.moved || changed) && self.refresh_placement(el, placement, &status);
        let tip = self.hover.map(hover_hint).and_then(|(part, due)| {
            (due <= now || part == Part::Highlight && self.highlight_error).then_some(part)
        });
        let label_only = stable && !self.dirty && self.tip == tip;
        if changed || self.dirty || self.tip != tip {
            self.dirty = false;
            self.tip = tip;
            let hint = match tip {
                Some(Part::Button) => Some(control_hint(status.stage, self.shortcut.as_deref())),
                Some(Part::Highlight) if self.highlight_error => {
                    Some("Не удалось сохранить подсветку".into())
                }
                Some(Part::Highlight) if self.highlight.suspended => {
                    Some("Подсветка приостановлена".into())
                }
                Some(Part::Highlight) => Some("Подсвечивать курсор".into()),
                _ => None,
            };
            let mut failed_control = false;
            self.widgets.retain_mut(|widget| {
                let part = widget.zone.part;
                if label_only && part != Part::Label {
                    return true;
                }
                let appearance = Appearance {
                    dark: false,
                    hover: self.hover.is_some_and(|(hovered, _)| hovered == part),
                    pressed: self.pressed == Some(part),
                    focused: false,
                    hint: hint.as_deref(),
                    highlight: self.highlight,
                    highlight_error: self.highlight_error,
                };
                if let Err(error) = widget.paint(&mut self.fonts, &status, appearance, self.theme) {
                    eprintln!("Не удалось показать панель записи. {error:#}");
                    failed_control |= matches!(part, Part::Label | Part::Button);
                    return false;
                }
                true
            });
            if failed_control {
                self.hide();
            }
            self.status = Some(status);
        }
        self.hover
            .map(hover_hint)
            .map(|(_, due)| due)
            .filter(|due| *due > now)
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
        if expired_countdown {
            self.hide();
        }
        // Adding a highlight button and borders after the first frame keeps
        // the original Stop window alive until its corresponding mouse-up.
        self.widgets
            .retain(|w| zones.contains(&w.zone) && w.correct_position());
        let retained = |part| self.widgets.iter().any(|w| w.zone.part == part);
        self.hover = self.hover.filter(|(part, _)| retained(*part));
        self.pressed = self.pressed.filter(|&part| retained(part));
        self.zones = zones;

        for &zone in &self.zones {
            if self.widgets.iter().any(|widget| widget.zone == zone) {
                continue;
            }
            match Widget::new(el, zone, countdown) {
                Ok(w) => self.widgets.push(w),
                Err(error) => {
                    eprintln!("Не удалось показать панель записи. {error:#}");
                    if matches!(zone.part, Part::Label | Part::Button) {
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
