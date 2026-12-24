use super::*;

struct Screen {
    view: SettingsView,
    state: Interaction,
    fonts: Fonts,
    data: Fixture,
    canvas: Pixmap,
    scale: f32,
    dark: bool,
}

impl Screen {
    fn new(width: u32, height: u32, scale: f32) -> Self {
        Self {
            view: SettingsView::default(),
            state: still(),
            fonts: Fonts::default(),
            data: Fixture::default(),
            canvas: Pixmap::new(width, height).unwrap(),
            scale,
            dark: false,
        }
    }

    fn draw(&mut self, pointer: Option<Point>) -> Vec<Target> {
        self.view.draw(
            &mut self.canvas,
            &mut self.fonts,
            &mut self.state,
            pointer,
            self.scale,
            self.dark,
            self.data.content(),
        )
    }

    fn key(&mut self, key: NamedKey, repeat: bool) -> KeyOutcome {
        let height = self.canvas.height() as f32 / self.scale;
        self.view.key(&mut self.state, key, false, repeat, height)
    }
}

#[test]
fn adjacent_hover_and_press_leave_a_gap_beside_the_focused_tab() {
    let scale = 1.25;
    let mut screen = Screen::new(480, 85, scale);
    for pair in PAGES.windows(2) {
        for (page, neighbour) in [(pair[0].0, pair[1].0), (pair[1].0, pair[0].0)] {
            screen.view.page = page;
            for dark in [false, true] {
                screen.dark = dark;
                screen.state.keyboard_focus(Some(Action::Tab(page)));
                let tabs = screen.draw(None);
                let tab = |p| *tabs.iter().find(|t| t.action == Action::Tab(p)).unwrap();
                let active = tab(page);
                let other = tab(neighbour);
                let (edge, direction) = if active.bounds.left() < other.bounds.left() {
                    (active.bounds.right(), 1.)
                } else {
                    (active.bounds.left(), -1.)
                };
                let y = center(&active).y as u32;
                let x = |distance: f32| (edge + direction * distance * scale) as u32;
                let canvas = &screen.canvas;
                let bg = canvas.pixel(0, y);
                let focus = canvas.pixel(x(2.), y);
                let cx = center(&active).x as u32;
                let bottom = active.bounds.bottom() as u32;
                let fill = canvas.pixel(cx, bottom - 8);
                assert_ne!(focus, bg);
                assert_ne!(fill, bg);
                assert_ne!(focus, fill);
                assert_eq!(canvas.pixel(cx, bottom - 2), fill);
                for pressed in [false, true] {
                    if pressed {
                        screen.state.press(Some(other));
                    }
                    screen.draw(Some(center(&other)));
                    let canvas = &screen.canvas;
                    assert_eq!(canvas.pixel(x(2.), y), focus);
                    assert_eq!(canvas.pixel(x(5.), y), bg);
                    assert_ne!(canvas.pixel(x(10.), y), bg);
                    assert_eq!(canvas.pixel(cx, bottom - 2), fill);
                    let ox = center(&other).x as u32;
                    assert_eq!(canvas.pixel(ox, bottom - 2), canvas.pixel(ox, bottom - 8));
                }
            }
        }
    }
}

#[test]
fn selected_tab_draws_the_centered_semibold_label_at_minimum_width() {
    let mut screen = Screen::new(384, 68, 1.);
    for &(page, name) in PAGES {
        screen.view.page = page;
        let tabs = screen.draw(None);
        let tab = tabs.iter().find(|t| t.action == Action::Tab(page)).unwrap();
        let bounds = tab.bounds;
        let layout = screen.fonts.heading_layout(name, TAB_FONT_SIZE);
        let at = Point::new(
            bounds.left() + (bounds.width() - layout.width()) / 2.,
            bounds.top() + (bounds.height() - 1.25 * TAB_FONT_SIZE) / 2.,
        );
        let mut glyphs = Pixmap::new(384, 68).unwrap();
        screen
            .fonts
            .draw_layout(&mut glyphs.as_mut(), at, &layout, [255; 3], None);
        let fill = screen
            .canvas
            .pixel(center(tab).x as u32, bounds.top() as u32 + 5);
        for y in bounds.top() as u32 + 9..bounds.bottom() as u32 - 9 {
            // A centered tab can start halfway through a pixel. Compare
            // glyphs only over the solid fill, excluding the blended edge.
            for x in bounds.left().ceil() as u32..bounds.right() as u32 {
                let alpha = glyphs.pixel(x, y).unwrap().alpha();
                if alpha == 0 || alpha > 8 {
                    assert_eq!(
                        screen.canvas.pixel(x, y) != fill,
                        alpha > 0,
                        "{name} at {x},{y}"
                    );
                }
            }
        }
    }
}

#[test]
fn tab_clicks_and_keyboard_navigation_agree_after_resizing() {
    let mut screen = Screen::new(720, 648, 1.);
    for width in [720, 384, 720] {
        screen.canvas = Pixmap::new(width, 648).unwrap();
        screen.state.keyboard_focus(Some(Action::Tab(General)));
        let hits = screen.draw(None);
        let last = hits
            .iter()
            .position(|t| t.action == Action::Tab(Shortcuts))
            .unwrap();
        let gap = Point::new(
            (hits[last - 1].bounds.right() + hits[last].bounds.left()) / 2.,
            HEADER / 2.,
        );
        let target = target_at(&hits, gap);
        screen.state.press(target);
        assert_eq!(screen.state.release(target.map(|t| t.action)), None);

        let target = target_at(&hits, center(&hits[last])).unwrap();
        screen.state.press(Some(target));
        assert_eq!(screen.view.page, General);
        let action = screen.state.release(Some(target.action));
        assert_eq!(action, Some(Action::Tab(Shortcuts)));
        assert_eq!(screen.state.release(Some(target.action)), None);
        assert!(screen.view.change_page(Shortcuts, &mut screen.state));
        for (key, page) in [
            (NamedKey::ArrowRight, General),
            (NamedKey::ArrowLeft, Shortcuts),
            (NamedKey::ArrowRight, General),
        ] {
            assert_eq!(
                screen.key(key, false),
                KeyOutcome::Action(Action::Tab(page))
            );
            assert!(screen.view.change_page(page, &mut screen.state));
            screen.draw(None);
            assert_eq!(screen.state.focus, Some(Action::Tab(page)));
        }
        screen.key(NamedKey::Tab, false);
        assert_eq!(screen.state.focus, Some(screen.view.stops[0].0));
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn video_area_shortcut_offers_assignment_manual_input_cancel_and_reset() {
    let mut screen = Screen::new(720, 648, 1.);
    screen.view.page = Shortcuts;
    let index = SHORTCUTS
        .iter()
        .position(|shortcut| shortcut.command() == crate::model::Command::VideoArea)
        .unwrap();
    let video = SHORTCUTS
        .iter()
        .position(|shortcut| shortcut.command() == crate::model::Command::Video)
        .unwrap();
    assert_eq!(screen.data.labels[index], "Не назначено");
    let assign = Action::Key(index);
    let reset = Action::Setting(Set::Reset(index));
    let manual = Action::Setting(Set::Manual(index));
    let cancel = Action::Setting(Set::Cancel);
    let hits = screen.draw(None);
    let row = hits.iter().find(|hit| hit.action == assign).unwrap();
    let monitor_row = hits
        .iter()
        .find(|hit| hit.action == Action::Key(video))
        .unwrap();
    assert!(row.bounds.top() < monitor_row.bounds.top());

    for (editing, actions) in [
        (None, &[assign, reset][..]),
        (Some((index, "", false)), &[assign, cancel, manual][..]),
        (Some((index, "Ctrl+Alt+F8", true)), &[assign, cancel][..]),
    ] {
        let hits = screen.view.draw(
            &mut screen.canvas,
            &mut screen.fonts,
            &mut screen.state,
            None,
            1.,
            false,
            Content {
                editing,
                ..screen.data.content()
            },
        );
        for &action in actions {
            let hit = hits.iter().find(|hit| hit.action == action).unwrap();
            let target = target_at(&hits, center(hit)).unwrap();
            screen.state.press(Some(target));
            assert_eq!(screen.state.release(Some(target.action)), Some(action));
            screen.state.keyboard_focus(Some(action));
            assert_eq!(
                screen.key(NamedKey::Enter, false),
                KeyOutcome::Action(action)
            );
        }
        assert_eq!(
            hits.iter().any(|hit| hit.action == reset),
            editing.is_none()
        );
    }
}

#[test]
fn toggle_hover_and_press_only_tint_the_track() {
    let mut screen = Screen::new(720, 648, 1.);
    for dark in [false, true] {
        screen.dark = dark;
        for on in [false, true] {
            screen.data.profile.notifications = on;
            let hits = screen.draw(None);
            let toggle = *hits.iter().find(|t| t.action == NOTIFICATIONS).unwrap();
            let r = toggle.bounds;
            let idle = screen.canvas.clone();
            let track = |canvas: &Pixmap| {
                let x = if on { r.left() + 16. } else { r.right() - 16. };
                canvas.pixel(x as u32, center(&toggle).y as u32).unwrap()
            };
            let mut previous = track(&idle);
            for pressed in [false, true] {
                if pressed {
                    screen.state.press(Some(toggle));
                }
                screen.draw(Some(center(&toggle)));
                let current = track(&screen.canvas);
                assert_ne!(current, previous);
                assert_ne!(current, track(&idle));
                previous = current;
                for y in r.top() as u32..r.bottom() as u32 {
                    for x in r.left() as u32..r.right() as u32 {
                        let dx = (x as f32 + 0.5 - center(&toggle).x).abs();
                        let dy = (y as f32 + 0.5 - center(&toggle).y).abs();
                        if dx > 22. || dy > 12. {
                            assert_eq!(screen.canvas.pixel(x, y), idle.pixel(x, y), "{x},{y}");
                        }
                    }
                }
            }
            screen.draw(None);
            assert_eq!(screen.state.release(None), None);
            assert_eq!(screen.canvas, idle);
        }
    }
}

#[cfg(windows)]
#[test]
fn desktop_shortcut_is_reachable_by_mouse_and_keyboard_at_minimum_width() {
    let action = Action::Setting(Set::CreateDesktopShortcut);
    for dark in [false, true] {
        let mut screen = Screen::new(384, 280, 1.);
        screen.dark = dark;
        screen.state.keyboard_focus(Some(Action::Tab(General)));
        screen.draw(None);
        for _ in 0..screen.view.stops.len() {
            screen.key(NamedKey::Tab, false);
            if screen.state.focus == Some(action) {
                break;
            }
        }
        let hits = screen.draw(None);
        assert_eq!(screen.state.focus, Some(action));
        assert!(screen.view.scroll > 0.);
        let button = hits.iter().find(|t| t.action == action).unwrap();
        assert_eq!(button.bounds.height(), 36.);
        assert!(button.bounds.right() <= 384.);
        let rows = &screen.view.cache.as_ref().unwrap().layout.rows;
        let (_, control) = rows
            .iter()
            .filter_map(|row| row.button())
            .find(|(_, b)| b.action == action)
            .unwrap();
        let label = control.label.as_str();
        assert_eq!(label, "Создать ярлык на рабочем столе");
        assert!(screen.fonts.width(label, 14.) <= button.bounds.width());
        let focused = screen.canvas.clone();
        screen.state.keyboard_focus(None);
        screen.draw(None);
        assert_ne!(focused, screen.canvas);
        screen.state.keyboard_focus(Some(action));
        screen.key(NamedKey::Tab, false);
        assert_eq!(screen.state.focus, Some(NOTIFICATIONS));
        screen.draw(None);
        screen
            .view
            .key(&mut screen.state, NamedKey::Tab, true, false, 280.);
        assert_eq!(screen.state.focus, Some(action));
        let hits = screen.draw(None);
        let button = hits.iter().find(|t| t.action == action).unwrap();
        assert_eq!(button.bounds.height(), 36.);
        for key in [NamedKey::Space, NamedKey::Enter] {
            assert_eq!(screen.key(key, false), KeyOutcome::Action(action));
            assert_eq!(screen.key(key, true), KeyOutcome::Consumed);
        }
        let target = target_at(&hits, center(button));
        screen.state.press(target);
        assert_eq!(screen.state.release(None), None);
        screen.state.press(target);
        assert_eq!(screen.state.release(target.map(|t| t.action)), Some(action));
    }
}

#[cfg(windows)]
#[test]
fn desktop_shortcut_feedback_updates_layout_without_changing_profile_or_startup() {
    let mut screen = Screen::new(384, 280, 1.);
    screen.view.login = LoginState::Approval;
    let profile = screen.data.profile.clone();
    screen.draw(None);
    for (result, message) in [
        (Err(anyhow::anyhow!("Проверьте ярлык")), "Проверьте ярлык"),
        (Ok(DesktopShortcut::Created), "Ярлык создан"),
        (Ok(DesktopShortcut::AlreadyExists), "Ярлык уже существует"),
    ] {
        let failed = result.is_err();
        let builds = screen.view.builds;
        screen
            .view
            .desktop_shortcut_result(&mut screen.state, result);
        screen.draw(None);
        assert_eq!(screen.view.builds, builds + 1);
        assert_eq!(
            screen.state.focus,
            Some(Action::Setting(Set::CreateDesktopShortcut))
        );
        assert_eq!(screen.view.error.is_some(), failed);
        let rows = &screen.view.cache.as_ref().unwrap().layout.rows;
        let hint = rows.iter().find(|row| {
            matches!(&row.item, layout::Item::Text(label, _) if label.as_str() == message)
        }).unwrap();
        let bounds = hint.screen(screen.view.scroll, 1.);
        assert!(bounds.top() >= HEADER && bounds.bottom() <= 280.);
        assert_eq!(screen.view.login, LoginState::Approval);
        assert_eq!(screen.data.profile, profile);
        screen.draw(None);
        assert_eq!(screen.view.builds, builds + 1);
    }
}

#[cfg(not(windows))]
#[test]
fn general_settings_omit_the_windows_desktop_action() {
    let mut screen = Screen::new(720, 648, 1.);
    screen.draw(None);
    let rows = &screen.view.cache.as_ref().unwrap().layout.rows;
    assert!(
        !rows
            .iter()
            .filter_map(|row| row.button())
            .any(|(_, b)| b.label.as_str() == "Создать ярлык на рабочем столе")
    );
    screen.state.keyboard_focus(Some(NOTIFICATIONS));
    screen
        .view
        .key(&mut screen.state, NamedKey::Tab, true, false, 648.);
    #[cfg(target_os = "macos")]
    assert_eq!(screen.state.focus, Some(Action::Setting(Set::Login(true))));
    #[cfg(target_os = "linux")]
    assert_eq!(screen.state.focus, Some(Action::Setting(Set::Open)));
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn keyboard_scrolls_to_both_recording_effects_and_accepts_mouse_input() {
    let mut screen = Screen::new(384, 280, 1.);
    screen.view.page = Recording;
    screen.state.keyboard_focus(Some(Action::Tab(Recording)));
    screen.draw(None);
    for change in [ProfileChange::HighlightCursor, ProfileChange::ShowClicks] {
        let action = Action::Setting(Set::Profile(change));
        for _ in 0..screen.view.stops.len() {
            screen.key(NamedKey::Tab, false);
            if screen.state.focus == Some(action) {
                break;
            }
        }
        let hits = screen.draw(None);
        assert!(screen.view.scroll > 0.);
        assert_eq!(screen.state.focus, Some(action));
        let toggle = hits.iter().find(|t| t.action == action).unwrap();
        assert_eq!(toggle.bounds.height(), 36.);
        assert_eq!(
            screen.key(NamedKey::Space, false),
            KeyOutcome::Action(action)
        );
        assert_eq!(screen.key(NamedKey::Space, true), KeyOutcome::Consumed);
        let target = target_at(&hits, center(toggle));
        screen.state.press(target);
        assert_eq!(screen.state.release(target.map(|t| t.action)), Some(action));
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn audio_settings_are_reachable_and_save_independently_at_minimum_width() {
    use crate::model::AudioInput::{Microphone, System};
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("settings.json");
    for dark in [false, true] {
        let mut screen = Screen::new(384, 280, 1.);
        screen.dark = dark;
        screen.view.page = Recording;
        screen.state.keyboard_focus(Some(Action::Tab(Recording)));
        screen.draw(None);
        let cleanup = Action::Setting(Set::Profile(ProfileChange::MicCleanup));
        let quieter = Action::Setting(Set::Profile(ProfileChange::Volume(System, false)));
        for action in [cleanup, quieter] {
            for _ in 0..screen.view.stops.len() {
                screen.key(NamedKey::Tab, false);
                if screen.state.focus == Some(action) {
                    break;
                }
            }
            assert_eq!(screen.state.focus, Some(action));
            let hits = screen.draw(None);
            let target = *hits.iter().find(|t| t.action == action).unwrap();
            assert!(target.bounds.right() <= 384.);
            let focused = screen.canvas.clone();
            screen.state.keyboard_focus(None);
            screen.draw(None);
            assert_ne!(screen.canvas, focused);
            screen.state.keyboard_focus(Some(action));
            screen
                .view
                .key(&mut screen.state, NamedKey::Tab, true, false, 280.);
            assert_ne!(screen.state.focus, Some(action));
            screen.key(NamedKey::Tab, false);
            assert_eq!(screen.state.focus, Some(action));
            assert_eq!(
                screen.key(NamedKey::Enter, false),
                KeyOutcome::Action(action)
            );
            assert_eq!(
                screen.key(NamedKey::Space, false),
                KeyOutcome::Action(action)
            );
            assert_eq!(screen.key(NamedKey::Space, true), KeyOutcome::Consumed);
            let target = target_at(&hits, center(&target));
            screen.state.press(target);
            assert_eq!(screen.state.release(target.map(|t| t.action)), Some(action));
            let Action::Setting(Set::Profile(change)) = action else {
                unreachable!()
            };
            screen
                .data
                .profile
                .update(&path, |s| change.apply(s))
                .unwrap();
        }
        let profile = &mut screen.data.profile;
        assert!(!profile.mic_cleanup);
        assert_eq!((profile.mic_volume, profile.system_volume), (100, 90));
        assert!(!profile.audio.microphone && profile.audio.system);
        profile
            .update(&path, |s| {
                ProfileChange::Volume(Microphone, false).apply(s);
                ProfileChange::Audio(Microphone).apply(s);
            })
            .unwrap();
        let change = ProfileChange::Volume(Microphone, false);
        let failed = profile
            .update(temp.path(), |s| change.apply(s))
            .unwrap_err();
        assert_eq!(profile.mic_volume, 90);
        let action = Action::Setting(Set::Profile(change));
        screen.view.error = Some((action, format!("{failed:#}")));
        let layout = layout::build(
            &screen.view,
            &mut screen.fonts,
            384.,
            1.,
            &screen.data.content(),
        );
        let index = layout
            .rows
            .iter()
            .position(|row| row.button().is_some_and(|(_, b)| b.action == action))
            .unwrap();
        assert!(matches!(
            layout.rows[index + 2].item,
            layout::Item::Text(_, layout::Ink::Error)
        ));
        screen
            .data
            .profile
            .update(&path, |s| change.apply(s))
            .unwrap();
        let saved = Settings::load(&path).unwrap();
        assert!(saved.audio.microphone && !saved.mic_cleanup);
        assert_eq!((saved.mic_volume, saved.system_volume), (80, 90));
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn effects_keep_saved_values_and_use_the_recording_cursor_for_the_pause_hint() {
    let mut screen = Screen::new(720, 780, 1.);
    screen.view.page = Recording;
    screen.data.profile.show_clicks = true;
    for (running, saved, paused) in [
        (None, false, true),
        (Some(true), false, false),
        (Some(false), true, true),
        (None, true, false),
    ] {
        screen.view.recording_cursor = running;
        screen.data.profile.show_cursor = saved;
        screen.draw(None);
        let rows = &screen.view.cache.as_ref().unwrap().layout.rows;
        let hint = rows.iter().any(|r| {
            matches!(&r.item, layout::Item::Text(label, _)
            if label.as_str() == "Эффекты приостановлены до записи с курсором")
        });
        assert_eq!(hint, paused);
        assert_eq!(
            rows.iter().any(|r| matches!(&r.item, layout::Item::Text(label, _)
                if label.as_str() == "Эффекты действуют сразу и сохраняются для следующих записей")),
            running == Some(true)
        );
        for (change, enabled) in [
            (ProfileChange::HighlightCursor, false),
            (ProfileChange::ShowClicks, true),
        ] {
            let toggle = rows
                .iter()
                .filter_map(|row| row.button())
                .find(|(_, b)| b.action == Action::Setting(Set::Profile(change)))
                .unwrap()
                .1;
            assert!(toggle.enabled);
            assert!(matches!(toggle.style, layout::Style::Toggle(value) if value == enabled));
        }
    }
}

#[test]
fn keyboard_focus_follows_the_hovered_track_and_keeps_button_bounds() {
    let mut screen = Screen::new(720, 648, 1.);
    for dark in [false, true] {
        screen.dark = dark;
        screen.state.keyboard_focus(None);
        let hits = screen.draw(None);
        let toggle = hits.iter().find(|t| t.action == NOTIFICATIONS).unwrap();
        let pointer = center(toggle);
        screen.draw(Some(pointer));
        let hover = screen.canvas.clone();
        screen.state.keyboard_focus(Some(toggle.action));
        screen.draw(Some(pointer));
        let (x, y) = (pointer.x as u32, pointer.y as u32);
        let focused = &screen.canvas;
        let ring = focused.pixel(x, y - 14);
        assert_ne!(ring, hover.pixel(x, y - 14));
        assert_ne!(focused.pixel(x - 20, y - 10), hover.pixel(x - 20, y - 10));
        for (x, y) in [(x - 24, y - 12), (x - 28, y), (x, y - 20)] {
            assert_eq!(focused.pixel(x, y), hover.pixel(x, y));
        }

        for action in [Action::Folder, Action::Tab(General)] {
            let target = hits.iter().find(|t| t.action == action).unwrap();
            screen.state.keyboard_focus(Some(action));
            screen.draw(None);
            let x = target.bounds.left() as u32 - 2;
            assert_eq!(screen.canvas.pixel(x, center(target).y as u32), ring);
        }
    }
}

#[test]
fn notifications_accepts_margin_clicks_and_activates_once_per_key_press() {
    let mut screen = Screen::new(1080, 972, 1.5);
    let hits = screen.draw(None);
    let toggle = hits.iter().find(|t| t.action == NOTIFICATIONS).unwrap();
    let r = toggle.bounds;
    assert_eq!(r.width(), 52. * screen.scale);
    assert_eq!(r.height(), 36. * screen.scale);
    let above_track = Point::new(center(toggle).x, r.top() + 4. * screen.scale);
    let target = target_at(&hits, above_track).unwrap();
    assert_eq!(target.action, NOTIFICATIONS);
    screen.state.press(Some(target));
    let outside = Point::new(above_track.x, r.top() - screen.scale);
    let released = target_at(&hits, outside).map(|t| t.action);
    assert_eq!(screen.state.release(released), None);
    screen.state.press(Some(target));
    assert_eq!(
        screen.state.release(Some(target.action)),
        Some(NOTIFICATIONS)
    );
    assert_eq!(screen.state.release(Some(target.action)), None);

    for _ in 0..=screen.view.stops.len() {
        screen.key(NamedKey::Tab, false);
        if screen.state.focus == Some(NOTIFICATIONS) {
            break;
        }
    }
    assert_eq!(screen.state.focus, Some(NOTIFICATIONS));
    screen.draw(Some(above_track));
    for key in [NamedKey::Space, NamedKey::Enter] {
        assert_eq!(screen.key(key, false), KeyOutcome::Action(NOTIFICATIONS));
        assert_eq!(screen.key(key, true), KeyOutcome::Consumed);
    }
}
