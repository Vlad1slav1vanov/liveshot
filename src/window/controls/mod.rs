mod focus;
#[cfg(test)]
mod tests;

use super::Action;
use crate::model::Point;
pub(crate) use focus::KeyOutcome;
pub(super) use focus::{editor_key, step};
use std::time::{Duration, Instant};
use tiny_skia::Rect;

impl From<crate::editor::EditorCursor> for winit::window::CursorIcon {
    fn from(cursor: crate::editor::EditorCursor) -> Self {
        use crate::editor::EditorCursor::*;
        match cursor {
            Crosshair => Self::Crosshair,
            Move => Self::Move,
            NsResize => Self::NsResize,
            EwResize => Self::EwResize,
            NwseResize => Self::NwseResize,
            NeswResize => Self::NeswResize,
        }
    }
}

const HOVER_DELAY: Duration = Duration::from_millis(500);
const FADE: Duration = Duration::from_millis(100);
const FRAME: Duration = Duration::from_millis(16);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Group {
    Settings,
    Tabs,
    Tools,
    Modes,
    Output,
    GifSetup,
    Popup,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Target {
    pub bounds: Rect,
    pub action: Action,
    pub group: Option<Group>,
    pub enabled: bool,
}

impl Target {
    pub fn button(bounds: Rect, action: Action, group: Group, enabled: bool) -> Self {
        Self {
            bounds,
            action,
            group: Some(group),
            enabled,
        }
    }

    pub fn pointer(bounds: Rect, action: Action) -> Self {
        Self {
            bounds,
            action,
            group: None,
            enabled: true,
        }
    }
}

pub(super) fn target_at(targets: &[Target], p: Point) -> Option<Target> {
    targets.iter().rev().copied().find(|target| {
        let r = target.bounds;
        p.x >= r.left() && p.x < r.right() && p.y >= r.top() && p.y < r.bottom()
    })
}

pub(super) fn hit(targets: &[Target], p: Point) -> Option<Action> {
    target_at(targets, p)
        .filter(|target| target.enabled)
        .map(|target| target.action)
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Press {
    Canvas,
    Control,
    Position(Action),
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Visual {
    pub hover: u8,
    pub pressed: bool,
    pub focused: bool,
}

#[derive(Default)]
pub(super) struct Interaction {
    pub focus: Option<Action>,
    pub pressed: Option<Action>,
    hovered: Option<Action>,
    tooltip_at: Option<Instant>,
    keyboard: bool,
    canvas_active: bool,
    animations: Vec<Hover>,
    reduced_motion: bool,
}

struct Hover {
    action: Action,
    from: u8,
    to: u8,
    start: Instant,
}

impl Hover {
    fn value(&self, now: Instant) -> u8 {
        let t =
            (now.saturating_duration_since(self.start).as_secs_f32() / FADE.as_secs_f32()).min(1.);
        (f32::from(self.from) * (1. - t) + f32::from(self.to) * t).round() as u8
    }
}

impl Interaction {
    pub fn set_reduced_motion(&mut self, enabled: bool) {
        self.reduced_motion = enabled;
        if enabled {
            self.animations.clear();
        }
    }

    pub fn sync_hover(&mut self, target: Option<Target>, now: Instant) {
        let action = target
            .filter(|target| !self.canvas_active && target.enabled && target.group.is_some())
            .map(|target| target.action);
        if self.hovered == action {
            return;
        }

        for (target, to) in [(self.hovered, 0), (action, 255)] {
            if let Some(action) = target
                && !self.reduced_motion
            {
                let from = self.hover_level(action, now);
                self.animations.retain(|hover| hover.action != action);
                self.animations.push(Hover {
                    action,
                    from,
                    to,
                    start: now,
                });
            }
        }
        self.hovered = action;
        self.tooltip_at = action.map(|_| now + HOVER_DELAY);
    }

    pub fn pointer_moved(&mut self, target: Option<Target>, now: Instant, tooltips: bool) -> bool {
        let previous = self.hovered;
        let keyboard = std::mem::take(&mut self.keyboard);
        self.sync_hover(target, now);
        self.tooltip_at = self.hovered.map(|_| now + HOVER_DELAY);
        previous != self.hovered
            || tooltips && (self.hovered.is_some() || keyboard && self.focus.is_some())
    }

    pub fn canvas_active(&mut self, active: bool) {
        self.canvas_active = active;
        if active {
            self.focus = None;
            self.clear_pointer();
        }
    }

    pub fn clear_pointer(&mut self) {
        self.hovered = None;
        self.tooltip_at = None;
        self.animations.clear();
    }

    fn hover_level(&self, action: Action, now: Instant) -> u8 {
        self.animations
            .iter()
            .find(|hover| hover.action == action)
            .map_or_else(
                || if self.hovered == Some(action) { 255 } else { 0 },
                |hover| hover.value(now),
            )
    }

    pub fn visual(&self, target: Target, now: Instant) -> Visual {
        if !target.enabled {
            return Visual::default();
        }
        let action = Some(target.action);
        Visual {
            hover: self.hover_level(target.action, now),
            pressed: self.pressed == action && self.hovered == action,
            focused: self.focus == action,
        }
    }

    pub fn tooltip(&self, now: Instant) -> Option<Action> {
        if self.canvas_active {
            return None;
        }
        if self.keyboard {
            return self.focus;
        }
        self.hovered
            .filter(|_| self.tooltip_at.is_some_and(|at| now >= at))
    }

    pub fn next_update(&mut self, now: Instant, tooltips: bool) -> Option<Instant> {
        self.animations.retain(|hover| now < hover.start + FADE);
        let animation = self
            .animations
            .iter()
            .map(|hover| (hover.start + FADE).min(now + FRAME))
            .min();
        let tooltip = self
            .tooltip_at
            .filter(|&at| tooltips && !self.keyboard && at > now);
        animation.into_iter().chain(tooltip).min()
    }

    pub fn press(&mut self, target: Option<Target>) -> Press {
        self.pressed = None;
        match target {
            None => Press::Canvas,
            Some(target) if !target.enabled || target.action == Action::PanelBackground => {
                Press::Control
            }
            Some(target)
                if matches!(
                    target.action,
                    Action::Palette(
                        super::PaletteAction::Hex
                            | super::PaletteAction::Shade
                            | super::PaletteAction::Hue
                    )
                ) =>
            {
                self.focus = Some(target.action);
                Press::Position(target.action)
            }
            Some(target) if target.group.is_some() => {
                self.pressed = Some(target.action);
                Press::Control
            }
            Some(target) => Press::Position(target.action),
        }
    }

    pub fn release(&mut self, target: Option<Action>) -> Option<Action> {
        self.pressed.take().filter(|action| Some(*action) == target)
    }

    pub fn cancel_press(&mut self) {
        self.pressed = None;
    }
}
