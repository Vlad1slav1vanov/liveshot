mod cache;
mod controls;

use super::*;
use crate::{controls::NativeKeys, settings::SHORTCUTS};

const NOTIFICATIONS: Action = Action::Setting(Set::Profile(ProfileChange::Notifications));

fn save_preview(canvas: &Pixmap, name: &str, dark: bool) {
    if let Some(out) = std::env::var_os("LIVESHOT_PREFERENCES_PREVIEWS") {
        let style = if dark { "dark" } else { "light" };
        canvas
            .save_png(std::path::Path::new(&out).join(format!("{name}-{style}.png")))
            .unwrap();
    }
}

fn center(target: &Target) -> Point {
    Point::new(
        target.bounds.left() + target.bounds.width() / 2.,
        target.bounds.top() + target.bounds.height() / 2.,
    )
}

fn still() -> Interaction {
    let mut state = Interaction::default();
    state.set_reduced_motion(true);
    state
}

struct Fixture {
    profile: Settings,
    labels: [String; SHORTCUT_COUNT],
    errors: [Option<String>; SHORTCUT_COUNT],
    path: String,
}
impl Default for Fixture {
    fn default() -> Self {
        let profile = Settings::default();
        let labels = std::array::from_fn(|i| {
            SHORTCUTS[i]
                .binding(&profile)
                .and_then(NativeKeys::display_name)
                .unwrap_or_else(|| "Не назначено".into())
        });
        Self {
            profile,
            labels,
            errors: Default::default(),
            path: "/Users/Vladislav/Pictures/Liveshot".into(),
        }
    }
}
impl Fixture {
    fn content(&self) -> Content<'_> {
        Content {
            profile: &self.profile,
            path: &self.path,
            keys: &self.labels,
            errors: &self.errors,
            can_bind: true,
            editing: None,
            notice: "",
        }
    }
}

#[test]
fn keyboard_stops_skip_hidden_rows_and_keep_tabs_together() {
    let mut view = SettingsView::default();
    let mut state = Interaction::default();
    let tab = NamedKey::Tab;
    let key = |v: &mut SettingsView, s: &mut Interaction, k, backwards, repeat| {
        v.key(s, k, backwards, repeat, 300.)
    };
    key(&mut view, &mut state, tab, false, false);
    assert_eq!(state.focus, Some(Action::Tab(General)));
    assert_eq!(
        key(&mut view, &mut state, NamedKey::ArrowLeft, false, false),
        KeyOutcome::Action(Action::Tab(Shortcuts))
    );
    view.page = Shortcuts;
    let mut canvas = Pixmap::new(390, 300).unwrap();
    let mut fonts = Fonts::default();
    let data = Fixture::default();
    state.keyboard_focus(Some(Action::Tab(Shortcuts)));
    let hits = view.draw(
        &mut canvas,
        &mut fonts,
        &mut state,
        None,
        1.,
        false,
        data.content(),
    );
    assert!(!hits.iter().any(|h| h.action == Action::Folder));
    key(&mut view, &mut state, tab, false, false);
    assert_eq!(state.focus, Some(Action::Key(0)));
    assert_eq!(
        key(&mut view, &mut state, NamedKey::Enter, false, false),
        KeyOutcome::Action(Action::Key(0))
    );
    assert_eq!(
        key(&mut view, &mut state, NamedKey::Enter, false, true),
        KeyOutcome::Consumed
    );
    key(&mut view, &mut state, tab, true, false);
    assert_eq!(state.focus, Some(Action::Tab(Shortcuts)));
    let stops = view.stops.clone();
    #[cfg(target_os = "linux")]
    assert_eq!(
        stops
            .iter()
            .filter_map(|(action, _)| match action {
                Action::Key(i) => Some(SHORTCUTS[*i].command()),
                _ => None,
            })
            .collect::<Vec<_>>(),
        [crate::model::Command::Area, crate::model::Command::Full]
    );
    for (action, _) in stops {
        key(&mut view, &mut state, tab, false, false);
        let targets = view.draw(
            &mut canvas,
            &mut fonts,
            &mut state,
            None,
            1.,
            false,
            data.content(),
        );
        assert_eq!(state.focus, Some(action));
        let target = targets.iter().find(|t| t.action == action).unwrap();
        assert!(target.bounds.top() >= HEADER && target.bounds.height() >= 32.);
    }
    let mut locked = data.content();
    locked.can_bind = false;
    view.draw(&mut canvas, &mut fonts, &mut state, None, 1., false, locked);
    assert!(view.stops.is_empty());
}

#[test]
fn tabs_keep_their_spacing_and_hit_bounds_across_page_and_logo_changes() {
    let data = Fixture::default();
    let mut fonts = Fonts::default();
    let mut view = SettingsView::default();
    for scale in [1., 1.25, 1.5, 2.] {
        let mut narrow = 384;
        let mut wide = 720;
        while wide - narrow > 1 {
            let mid = (wide + narrow) / 2;
            let layout = layout::build(&view, &mut fonts, mid as f32, scale, &data.content());
            if matches!(layout.header[0].item, layout::Item::Brand(_)) {
                wide = mid;
            } else {
                narrow = mid;
            }
        }
        for width in [384., 520., 559., 560., 720., narrow as f32, wide as f32] {
            let mut reference = None;
            for &(page, _) in PAGES {
                view.page = page;
                let layout = layout::build(&view, &mut fonts, width, scale, &data.content());
                let tabs = layout.targets(0., width, HEADER, scale);
                assert_eq!(tabs.len(), PAGES.len());
                assert_eq!(reference.get_or_insert_with(|| tabs.clone()), &tabs);
                let first = &layout.header[0];
                let brand = matches!(first.item, layout::Item::Brand(_));
                assert_eq!(brand, width >= wide as f32);
                if brand {
                    assert!((first.rect.right() + 8. + 144.) * scale < tabs[0].bounds.left());
                }
                for (tab, &(_, name)) in tabs.iter().zip(PAGES) {
                    let size = TAB_FONT_SIZE * scale;
                    assert!(fonts.width(name, size) <= tab.bounds.width());
                    assert!(fonts.heading_layout(name, size).width() <= tab.bounds.width());
                }
                for pair in tabs.windows(2) {
                    let left = pair[0].bounds.right();
                    let right = pair[1].bounds.left();
                    assert!((right - left - 8. * scale).abs() < 0.001);
                    let gap = Point::new((left + right) / 2., HEADER * scale / 2.);
                    assert!(target_at(&tabs, gap).is_none());
                }
            }
        }
    }
}

#[test]
fn adaptive_targets_stay_separate_and_narrow_paths_recover() {
    let mut fonts = Fonts::default();
    let mut data = Fixture::default();
    let path = "Длинный путь с пробелами/".repeat(12) + "Снимки";
    data.path = path.clone();
    data.errors[0] = Some("Занято командой «Запись видео».\n\nДействует прежнее сочетание.".into());
    let mut view = SettingsView {
        expanded: true,
        ..Default::default()
    };
    for (page, _) in PAGES {
        view.page = *page;
        for (width, scale) in [(1., 1.), (384., 1.5), (520., 1.25), (720., 1.), (720., 2.)] {
            let layout = layout::build(&view, &mut fonts, width, scale, &data.content());
            let targets = layout.targets(0., width, layout.height, scale);
            for (i, t) in targets.iter().enumerate() {
                if width < 384. {
                    continue;
                }
                assert!(t.bounds.height() >= 32. * scale);
                for other in targets.iter().skip(i + 1) {
                    if let Some(intersection) = t.bounds.intersect(&other.bounds) {
                        assert!(
                            intersection.width() * intersection.height() < 0.01,
                            "{t:?} over {other:?}"
                        );
                    }
                }
            }
            if *page == General && width >= 384. {
                let restored: String = layout
                    .rows
                    .iter()
                    .filter_map(|row| match &row.item {
                        layout::Item::Text(label, layout::Ink::Selected) => Some(label.as_str()),
                        _ => None,
                    })
                    .collect();
                assert_eq!(restored, path);
            }
            if *page == Shortcuts {
                let lines: Vec<_> = layout
                    .rows
                    .iter()
                    .filter_map(|row| match &row.item {
                        layout::Item::Text(label, layout::Ink::Error) => Some(label.as_str()),
                        _ => None,
                    })
                    .collect();
                assert!(lines.contains(&""));
                assert_eq!(
                    lines.concat(),
                    data.errors[0].as_ref().unwrap().replace('\n', "")
                );
            }
        }
    }
}

#[test]
fn keyboard_cancel_and_click_on_same_control_produce_one_action_after_release() {
    let mut state = Interaction::default();
    let mut fonts = Fonts::default();
    let view = SettingsView::default();
    let data = Fixture::default();
    let rows = layout::build(&view, &mut fonts, 720., 1., &data.content());
    let targets = rows.targets(0., 720., 648., 1.);
    let folder = *targets.iter().find(|t| t.action == Action::Folder).unwrap();
    state.keyboard_focus(Some(folder.action));
    let now = Instant::now();
    state.set_reduced_motion(true);
    state.sync_hover(Some(folder), now);
    assert_eq!(state.visual(folder, now).hover, 255);
    assert_eq!(state.next_update(now, false), None);
    state.press(Some(folder));
    assert!(state.visual(folder, now).pressed);
    assert_eq!(state.release(Some(Action::Tab(General))), None);
    state.press(Some(folder));
    state.cancel_press();
    assert_eq!(state.release(Some(folder.action)), None);
    state.press(Some(folder));
    assert_eq!(state.release(Some(folder.action)), Some(Action::Folder));
    assert_eq!(state.release(Some(folder.action)), None);
    assert_eq!(state.focus, Some(Action::Folder));
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn choices_persist_atomically_and_a_failed_choice_shows_its_own_error() {
    let mut data = Fixture::default();
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("profile.json");
    for preference in [
        ProfileChange::Area(ShotAction::Copy),
        ProfileChange::Full(ShotAction::Edit),
        ProfileChange::Countdown(3),
        ProfileChange::Timer,
        ProfileChange::Border,
        ProfileChange::Cursor,
        ProfileChange::Notifications,
        ProfileChange::Theme(Theme::Dark),
    ] {
        data.profile.update(&file, |s| preference.apply(s)).unwrap();
        assert_eq!(Settings::load(&file).unwrap(), data.profile);
    }
    assert_eq!(data.profile.area_action, ShotAction::Copy);
    assert_eq!(data.profile.full_action, ShotAction::Edit);
    assert_eq!(data.profile.countdown, 3);
    assert!(!data.profile.show_timer && !data.profile.show_border && !data.profile.show_cursor);
    assert!(!data.profile.notifications);
    assert_eq!(data.profile.theme, Theme::Dark);
    let failed = data
        .profile
        .update(temp.path(), |s| ProfileChange::Timer.apply(s))
        .unwrap_err();
    assert_eq!(data.profile, Settings::load(&file).unwrap());
    let mut view = SettingsView {
        page: Recording,
        error: Some((
            Action::Setting(Set::Profile(ProfileChange::Timer)),
            format!("{failed:#}"),
        )),
        ..Default::default()
    };
    let mut fonts = Fonts::default();
    let layout = layout::build(&view, &mut fonts, 420., 1., &data.content());
    let timer = layout
        .rows
        .iter()
        .position(|row| {
            row.button().is_some_and(|(_, b)| {
                b.action == Action::Setting(Set::Profile(ProfileChange::Timer))
            })
        })
        .unwrap();
    assert!(matches!(
        layout.rows[timer + 1].item,
        layout::Item::Text(_, layout::Ink::Error)
    ));
    view.page = General;
    let general = layout::build(&view, &mut fonts, 420., 1., &data.content());
    assert!(
        !general
            .rows
            .iter()
            .any(|r| matches!(r.item, layout::Item::Text(_, layout::Ink::Error)))
    );
}

#[test]
fn themes_follow_system_only_when_selected_and_focus_has_a_separate_shape() {
    use winit::window::Theme as System;
    assert!(!Theme::System.dark(Some(System::Light)));
    assert!(Theme::System.dark(Some(System::Dark)));
    assert!(Theme::Dark.dark(Some(System::Light)));
    assert!(!Theme::Light.dark(Some(System::Dark)));
    let mut state = Interaction::default();
    let mut view = SettingsView::default();
    let data = Fixture::default();
    let mut fonts = Fonts::default();
    let mut canvas = Pixmap::new(720, 648).unwrap();
    let hits = view.draw(
        &mut canvas,
        &mut fonts,
        &mut state,
        None,
        1.,
        false,
        data.content(),
    );
    let original = canvas.clone();
    let active = hits
        .iter()
        .find(|t| t.action == Action::Tab(General))
        .unwrap();
    state.keyboard_focus(Some(active.action));
    view.draw(
        &mut canvas,
        &mut fonts,
        &mut state,
        None,
        1.,
        false,
        data.content(),
    );
    let x = active.bounds.left() as u32 - 2;
    let y = active.bounds.top() as u32 + 10;
    assert_ne!(canvas.pixel(x, y), original.pixel(x, y));
    assert_eq!(canvas.pixel(x + 30, y), original.pixel(x + 30, y));
    // Include the last recording controls in documentation previews.
    let mut canvas = Pixmap::new(720, 690).unwrap();
    for (page, name) in PAGES {
        for dark in [false, true] {
            view.page = *page;
            state.keyboard_focus(if dark { Some(Action::Tab(*page)) } else { None });
            view.draw(
                &mut canvas,
                &mut fonts,
                &mut state,
                None,
                1.,
                dark,
                data.content(),
            );
            assert_ne!(canvas.pixel(2, 2), canvas.pixel(2, 100));
            save_preview(&canvas, name, dark);
        }
    }
}
