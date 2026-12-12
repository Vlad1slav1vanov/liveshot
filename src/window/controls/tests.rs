use super::*;
use winit::keyboard::NamedKey;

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

#[test]
fn losing_focus_cancels_the_press_and_keyboard_tooltip() {
    let mut state = Interaction::default();
    let button = Target::button(
        Rect::from_xywh(0., 0., 32., 32.).unwrap(),
        Action::Save,
        Group::Output,
        true,
    );
    state.keyboard_focus(Some(button.action));
    state.press(Some(button));
    state.keyboard_focus(None);
    assert_eq!(state.tooltip(Instant::now()), None);
    assert_eq!(state.release(Some(button.action)), None);
}
