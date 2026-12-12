use super::Action;
use crate::model::Point;
use std::time::{Duration, Instant};
use tiny_skia::Rect;
use winit::keyboard::NamedKey;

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

    pub fn keyboard_focus(&mut self, action: Option<Action>) {
        self.cancel_press();
        self.focus = action;
        self.keyboard = true;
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

    pub fn reconcile(&mut self, targets: &[Target]) {
        let available = |action| {
            targets
                .iter()
                .any(|target| target.action == action && target.enabled)
        };
        self.focus = self.focus.filter(|&action| available(action));
        self.pressed = self.pressed.filter(|&action| available(action));
    }
}

pub(super) fn step<T: Copy + PartialEq>(
    stops: impl DoubleEndedIterator<Item = T> + Clone,
    current: Option<T>,
    backwards: bool,
) -> Option<T> {
    fn next<T: Copy + PartialEq>(
        stops: impl Iterator<Item = T> + Clone,
        current: Option<T>,
    ) -> Option<T> {
        stops
            .clone()
            .skip_while(|stop| Some(*stop) != current)
            .nth(1)
            .or_else(|| stops.clone().next())
    }
    if backwards {
        next(stops.rev(), current)
    } else {
        next(stops, current)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeyOutcome {
    Ignored,
    Consumed,
    Redraw,
    Action(Action),
}

impl KeyOutcome {
    pub(super) fn activate(action: Option<Action>) -> Self {
        action.map_or(Self::Consumed, Self::Action)
    }
}

pub(super) fn editor_key(
    targets: &[Target],
    state: &mut Interaction,
    key: NamedKey,
    backwards: bool,
    repeat: bool,
) -> KeyOutcome {
    let current = targets
        .iter()
        .find(|target| target.enabled && state.focus == Some(target.action));
    let group = current.and_then(|target| target.group);
    let buttons = |group| {
        targets
            .iter()
            .filter(move |target| target.enabled && target.group == Some(group))
            .map(|target| target.action)
    };

    if buttons(Group::Popup).next().is_some() {
        return match key {
            NamedKey::Tab
            | NamedKey::ArrowUp
            | NamedKey::ArrowDown
            | NamedKey::ArrowLeft
            | NamedKey::ArrowRight => {
                let reverse = match key {
                    NamedKey::Tab => backwards,
                    NamedKey::ArrowUp | NamedKey::ArrowLeft => true,
                    _ => false,
                };
                state.keyboard_focus(step(buttons(Group::Popup), state.focus, reverse));
                KeyOutcome::Redraw
            }
            NamedKey::Enter | NamedKey::Space => KeyOutcome::activate(
                current
                    .filter(|target| !repeat && target.group == Some(Group::Popup))
                    .map(|target| target.action),
            ),
            _ => KeyOutcome::Ignored,
        };
    }
    match key {
        NamedKey::Tab => {
            let groups = [
                None,
                Some(Group::Tools),
                Some(Group::Modes),
                Some(Group::Output),
            ]
            .into_iter()
            .filter(|group| group.is_none_or(|group| buttons(group).next().is_some()));
            let next = step(groups, Some(group), backwards)
                .flatten()
                .and_then(|group| step(buttons(group), None, backwards));
            state.keyboard_focus(next);
            KeyOutcome::Redraw
        }
        NamedKey::ArrowUp | NamedKey::ArrowDown if group == Some(Group::Tools) => {
            state.keyboard_focus(step(
                buttons(Group::Tools),
                state.focus,
                key == NamedKey::ArrowUp,
            ));
            KeyOutcome::Redraw
        }
        NamedKey::ArrowLeft | NamedKey::ArrowRight
            if matches!(group, Some(Group::Output | Group::Modes)) =>
        {
            state.keyboard_focus(step(
                buttons(group.unwrap_or(Group::Output)),
                state.focus,
                key == NamedKey::ArrowLeft,
            ));
            KeyOutcome::Redraw
        }
        NamedKey::Enter | NamedKey::Space if current.is_some() => {
            KeyOutcome::activate(current.filter(|_| !repeat).map(|target| target.action))
        }
        _ => KeyOutcome::Ignored,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduced_motion_changes_hover_immediately_but_preserves_the_tooltip_delay() {
        let now = Instant::now();
        let target = Target::button(
            Rect::from_xywh(0., 0., 36., 36.).unwrap(),
            Action::Save,
            Group::Output,
            true,
        );
        let mut state = Interaction::default();
        state.set_reduced_motion(true);
        state.pointer_moved(Some(target), now, true);
        assert_eq!(state.visual(target, now).hover, 255);
        assert_eq!(state.next_update(now, true), Some(now + HOVER_DELAY));
        assert_eq!(state.next_update(now + HOVER_DELAY, true), None);
    }

    #[test]
    fn keyboard_outcomes_distinguish_navigation_activation_and_repeats() {
        let bounds = Rect::from_xywh(0., 0., 32., 32.).unwrap();
        let targets = [
            Target::button(bounds, Action::Save, Group::Output, true),
            Target::button(bounds, Action::Close, Group::Output, true),
        ];
        let mut state = Interaction::default();
        assert_eq!(
            editor_key(&targets, &mut state, NamedKey::F2, false, false),
            KeyOutcome::Ignored
        );
        assert_eq!(state.focus, None);
        assert_eq!(
            editor_key(&targets, &mut state, NamedKey::Tab, false, false),
            KeyOutcome::Redraw
        );
        assert_eq!(state.focus, Some(Action::Save));
        for key in [NamedKey::Enter, NamedKey::Space] {
            assert_eq!(
                editor_key(&targets, &mut state, key, false, false),
                KeyOutcome::Action(Action::Save)
            );
            assert_eq!(
                editor_key(&targets, &mut state, key, false, true),
                KeyOutcome::Consumed
            );
        }
        editor_key(&targets, &mut state, NamedKey::Tab, true, false);
        assert_eq!(state.focus, None);
    }

    #[test]
    fn only_a_release_over_the_original_button_dispatches() {
        let bounds = Rect::from_xywh(0., 0., 32., 32.).unwrap();
        let folder = Target::button(bounds, Action::Folder, Group::Settings, true);
        let mut state = Interaction::default();
        assert_eq!(state.press(Some(folder)), Press::Control);
        assert_eq!(state.release(Some(Action::Key(0))), None);

        let now = Instant::now();
        state.pointer_moved(Some(folder), now, false);
        assert_eq!(state.press(Some(folder)), Press::Control);
        assert!(state.visual(folder, now).pressed);
        state.pointer_moved(None, now + FRAME, false);
        assert!(!state.visual(folder, now + FRAME).pressed);
        state.pointer_moved(Some(folder), now + 2 * FRAME, false);
        assert!(state.visual(folder, now + 2 * FRAME).pressed);
        assert_eq!(state.release(Some(Action::Folder)), Some(Action::Folder));
        assert_eq!(state.release(Some(Action::Folder)), None);

        state.press(Some(folder));
        state.cancel_press();
        assert_eq!(state.release(Some(Action::Folder)), None);
    }

    #[test]
    fn canvas_and_position_targets_do_not_start_button_clicks() {
        let mut state = Interaction::default();
        let bounds = Rect::from_xywh(0., 0., 32., 32.).unwrap();
        assert_eq!(state.press(None), Press::Canvas);
        assert_eq!(state.release(Some(Action::Close)), None);
        for action in [
            Action::TextField,
            Action::Palette(super::super::PaletteAction::Hex),
        ] {
            assert_eq!(
                state.press(Some(Target::pointer(bounds, action))),
                Press::Position(action)
            );
            assert_eq!(state.release(Some(action)), None);
        }
    }

    #[test]
    fn hovering_waits_but_keyboard_focus_shows_the_tooltip_immediately() {
        let now = Instant::now();
        let bounds = Rect::from_xywh(0., 0., 32., 32.).unwrap();
        let target = Target::button(bounds, Action::Save, Group::Output, true);
        let mut state = Interaction::default();
        state.pointer_moved(Some(target), now, true);
        assert_eq!(state.visual(target, now).hover, 0);
        assert_eq!(state.next_update(now, true), Some(now + FRAME));
        assert_eq!(state.visual(target, now + FADE).hover, 255);
        assert_eq!(state.next_update(now + FADE, true), Some(now + HOVER_DELAY));
        assert_eq!(state.tooltip(now + HOVER_DELAY - FRAME), None);
        assert_eq!(state.tooltip(now + HOVER_DELAY), Some(Action::Save));

        state.keyboard_focus(Some(Action::Close));
        assert_eq!(state.tooltip(now), Some(Action::Close));
        state.canvas_active(true);
        assert_eq!(state.tooltip(now + HOVER_DELAY), None);
        assert_eq!(state.next_update(now, true), None);
    }

    #[test]
    fn navigation_uses_the_visible_enabled_targets() {
        let bounds = Rect::from_xywh(0., 0., 32., 32.).unwrap();
        let targets = [
            Target::button(bounds, Action::Folder, Group::Settings, true),
            Target::button(bounds, Action::Key(0), Group::Settings, false),
            Target::button(bounds, Action::Key(1), Group::Settings, true),
        ];
        let stops = targets
            .iter()
            .filter(|target| target.enabled)
            .map(|target| target.action);
        assert_eq!(step(stops.clone(), None, false), Some(Action::Folder));
        assert_eq!(
            step(stops.clone(), Some(Action::Folder), false),
            Some(Action::Key(1))
        );
        assert_eq!(
            step(stops.clone(), Some(Action::Folder), true),
            Some(Action::Key(1))
        );
        assert_eq!(
            step(stops, Some(Action::Key(1)), true),
            Some(Action::Folder)
        );

        let mut state = Interaction {
            focus: Some(Action::Key(1)),
            pressed: Some(Action::Key(0)),
            ..Interaction::default()
        };
        state.reconcile(&targets[..2]);
        assert_eq!(state.focus, None);
        assert_eq!(state.pressed, None);
    }
}
