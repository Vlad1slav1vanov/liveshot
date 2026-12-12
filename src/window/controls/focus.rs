use super::{Action, Group, Interaction, Target};
use winit::keyboard::NamedKey;

impl Interaction {
    pub fn keyboard_focus(&mut self, action: Option<Action>) {
        self.cancel_press();
        self.focus = action;
        self.keyboard = true;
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

pub(in crate::window) fn step<T: Copy + PartialEq>(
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
    pub(in crate::window) fn activate(action: Option<Action>) -> Self {
        action.map_or(Self::Consumed, Self::Action)
    }
}

pub(in crate::window) fn editor_key(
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
            // Tab visits the canvas, one stop per group, and each GIF action.
            let groups = [Group::Tools, Group::Modes, Group::Output]
                .into_iter()
                .filter_map(|g| {
                    if group == Some(g) {
                        current.map(|target| target.action)
                    } else {
                        step(buttons(g), None, backwards)
                    }
                });
            let stops =
                std::iter::once(None).chain(groups.chain(buttons(Group::GifSetup)).map(Some));
            let focus = current.map(|target| target.action);
            state.keyboard_focus(step(stops, Some(focus), backwards).flatten());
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
            if matches!(group, Some(Group::Output | Group::Modes | Group::GifSetup)) =>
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
