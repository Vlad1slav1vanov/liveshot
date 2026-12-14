use super::*;
use super::{input::button_key, placement::Display};
use tiny_skia::IntRect;
use winit::{
    event::ElementState,
    keyboard::{Key, NamedKey},
};
fn screen(id: usize, x: i32, w: u32, h: u32, scale: f64) -> Display {
    Display {
        id,
        bounds: IntRect::from_xywh(x, -128, w, h).unwrap(),
        scale,
    }
}
fn status(stage: Stage) -> Status {
    Status {
        id: 1,
        is_gif: false,
        audio: Some(Default::default()),
        timer: None,
        stage,
    }
}

#[test]
fn escape_cancels_only_the_countdown_and_repeated_keys_are_ignored() {
    for key in [NamedKey::Enter, NamedKey::Space, NamedKey::Escape] {
        assert!(button_key(&Key::Named(key), false, true));
        assert!(!button_key(&Key::Named(key), true, true));
        assert!(!button_key(&Key::Named(key), true, false));
        assert_eq!(
            button_key(&Key::Named(key), false, false),
            key != NamedKey::Escape
        );
    }
}

#[test]
fn drag_out_or_focus_loss_cancels_a_press_and_a_click_stops_once() {
    use ElementState::{Pressed, Released};
    use HudAction::{Handled, Stop, ToggleHighlight};
    use Part::{Button, Highlight};
    let mut hud = Hud::new(false);
    hud.pointer(Button, true);
    assert_eq!(hud.button(Button, Released), Handled);
    assert_eq!(hud.button(Button, Pressed), Handled);
    hud.pointer(Button, false);
    hud.pointer(Button, true);
    assert_eq!(hud.button(Button, Released), Handled);
    assert_eq!(hud.button(Button, Pressed), Handled);
    assert_eq!(hud.button(Button, Released), Stop);
    assert_eq!(hud.button(Button, Released), Handled);
    assert_eq!(hud.button(Highlight, Pressed), Handled);
    hud.pointer(Button, true);
    assert_eq!(hud.button(Button, Released), Handled);
    hud.pointer(Highlight, true);
    assert_eq!(hud.button(Highlight, Released), Handled);
    assert_eq!(hud.button(Highlight, Pressed), Handled);
    assert_eq!(hud.button(Highlight, Released), ToggleHighlight);
    assert_eq!(hud.button(Highlight, Pressed), Handled);
    hud.hide();
    assert_eq!(hud.button(Highlight, Released), Handled);
}

#[test]
fn all_visible_pixels_stay_outside_odd_negative_origin_region() {
    for scale in [1., 1.25, 1.5, 2.] {
        let screen = screen(1, -1920, 1920, 1080, scale);
        for (x, y) in [(0, 0), (1319, 679), (0, 679), (1319, 0), (643, 311)] {
            let mut p = Placement::new(1, IntRect::from_xywh(x, y, 601, 401));
            p.check(Some(screen)).unwrap();
            let zones = layout(&p, &[screen], &status(Stage::Capturing), true);
            assert!(zones.iter().any(|z| z.part == Part::Button));
            for z in zones {
                assert!(screen.bounds.contains(&z.rect));
                assert!(z.rect.intersect(&p.area().unwrap()).is_none());
            }
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn retina_snaps_native_windows_outward_but_keeps_the_odd_source_rectangle() {
    let display = screen(2, -2880, 2880, 1800, 2.);
    let region = IntRect::from_xywh(101, 121, 601, 401).unwrap();
    let mut placement = Placement::new(2, Some(region));
    placement.check(Some(display)).unwrap();
    let zones = layout(&placement, &[display], &status(Stage::Capturing), true);
    assert_eq!(zones.len(), 7);
    for z in zones {
        let rect = z.rect;
        assert_eq!(rect.x() % 2, 0);
        assert_eq!(rect.y() % 2, 0);
        assert_eq!(rect.width() % 2, 0);
        assert_eq!(rect.height() % 2, 0);
        assert!(rect.intersect(&placement.area().unwrap()).is_none());
    }
    assert_eq!(placement.region, Some(region));
}

#[test]
fn gif_stop_stays_available_without_a_shortcut_or_space_outside_the_frame() {
    let display = screen(1, -1920, 1920, 1080, 2.);
    let mut placement = Placement::new(1, IntRect::from_xywh(0, 0, 1920, 1080));
    placement.check(Some(display)).unwrap();
    let mut gif = Status {
        is_gif: true,
        audio: None,
        ..status(Stage::Starting)
    };
    for stage in [Stage::Starting, Stage::Capturing] {
        gif.stage = stage;
        let panel = layout(&placement, &[display], &gif, false);
        assert_eq!(panel.len(), 2);
        assert_eq!(panel[0].part, Part::Label);
        assert_eq!(panel[1].part, Part::Button);
        assert_eq!(panel[1].rect.width(), panel[1].rect.height());
        assert!(panel.iter().all(|z| display.bounds.contains(&z.rect)));
        assert_eq!(control_hint(stage, None), "Стоп");
        assert_eq!(control_hint(stage, Some("⇧⌘G")), "Стоп · ⇧⌘G");
    }
    let zones = layout(&placement, &[display], &gif, true);
    assert_eq!(zones.len(), 6);
    assert!(
        zones[2..]
            .iter()
            .all(|z| z.part == Part::Border && display.bounds.contains(&z.rect))
    );
    assert_eq!(zones[2].rect.top(), display.bounds.top());
    assert_eq!(zones[3].rect.bottom(), display.bounds.bottom());
    assert_eq!(placement.area(), Some(display.bounds));
    gif.stage.stop(false);
    assert!(
        layout(&placement, &[display], &gif, true)
            .iter()
            .all(|z| z.part == Part::Label)
    );
}

#[test]
fn gif_panel_prefers_free_space_below_then_above_then_beside_the_frame() {
    let display = screen(1, -1920, 1920, 1080, 1.5);
    let gif = Status {
        is_gif: true,
        audio: None,
        ..status(Stage::Capturing)
    };
    let panel = |x, y, w, h| {
        let mut p = Placement::new(1, IntRect::from_xywh(x, y, w, h));
        p.check(Some(display)).unwrap();
        let zones = layout(&p, &[display], &gif, false);
        let area = p.area().unwrap();
        assert!(zones.iter().all(|z| z.rect.intersect(&area).is_none()));
        assert_eq!((area.width(), area.height()), (w, h));
        (area, zones[1].rect)
    };
    let (a, stop) = panel(600, 210, 601, 401);
    // At this negative origin the odd right edge snaps one pixel outward
    // on macOS, where native windows align to whole points.
    #[cfg(target_os = "macos")]
    assert_eq!(stop.right(), a.right() + 1);
    #[cfg(windows)]
    assert_eq!(stop.right(), a.right());
    assert!(stop.top() > a.bottom());
    let (a, stop) = panel(600, 680, 600, 400);
    assert!(stop.bottom() < a.top());
    let (a, stop) = panel(0, 0, 600, 1080);
    assert!(stop.left() > a.right());
}

#[test]
fn large_areas_use_another_monitor_or_menu_only() {
    let a = screen(1, -1920, 1920, 1080, 1.5);
    let b = screen(2, 0, 1440, 900, 1.);
    for region in [None, IntRect::from_xywh(1, 1, 1918, 1078)] {
        let mut p = Placement::new(1, region);
        p.check(Some(a)).unwrap();
        let status = status(Stage::Capturing);
        let zones = layout(&p, &[a, b], &status, true);
        assert_eq!(zones.len(), if region.is_some() { 3 } else { 2 });
        assert!(zones.iter().all(|z| z.display == b));
        assert!(layout(&p, &[a], &status, true).is_empty());
        assert!(p.check(None).is_err());
        assert!(p.check(Some(b)).is_err());
        assert!(p.check(Some(screen(1, -1910, 1920, 1080, 1.5))).is_err());
    }
}

#[test]
fn only_countdown_can_cover_target_and_border_is_independent() {
    let mut p = Placement::new(1, IntRect::from_xywh(100, 100, 900, 600));
    let a = screen(1, 0, 1440, 900, 1.);
    p.check(Some(a)).unwrap();
    let zones = layout(&p, &[a], &status(Stage::Countdown(3)), true);
    assert!(
        zones
            .iter()
            .any(|z| z.rect.intersect(&p.area().unwrap()).is_some())
    );
    assert_eq!(layout(&p, &[a], &status(Stage::Capturing), false).len(), 3);
    assert_eq!(layout(&p, &[a], &status(Stage::Capturing), true).len(), 7);
}

#[test]
fn area_video_highlight_appears_with_the_first_frame_and_keeps_stop_in_place() {
    let a = screen(1, 0, 1440, 900, 1.25);
    let mut placement = Placement::new(1, IntRect::from_xywh(100, 100, 900, 600));
    placement.check(Some(a)).unwrap();
    let preparing = layout(&placement, &[a], &status(Stage::Starting), true);
    let stop = preparing
        .iter()
        .find(|zone| zone.part == Part::Button)
        .unwrap();
    assert!(!preparing.iter().any(|zone| zone.part == Part::Highlight));

    let mut capture = status(Stage::Capturing);
    for timer in [None, Some("01:23:45".into())] {
        capture.timer = timer;
        let zones = layout(&placement, &[a], &capture, true);
        let highlight = zones
            .iter()
            .find(|zone| zone.part == Part::Highlight)
            .unwrap();
        assert!(zones.contains(stop));
        assert_eq!(highlight.rect.right(), stop.rect.left());
        assert!(
            highlight
                .rect
                .intersect(&placement.area().unwrap())
                .is_none()
        );
    }
    capture.is_gif = true;
    assert!(
        !layout(&placement, &[a], &capture, true)
            .iter()
            .any(|zone| zone.part == Part::Highlight)
    );
    let finishing = status(Stage::Finishing {
        exit_requested: false,
    });
    assert!(
        layout(&placement, &[a], &finishing, true)
            .iter()
            .all(|zone| !zone.part.interactive())
    );
}

#[test]
fn highlight_changes_dirty_the_panel_without_a_timer_tick() {
    let mut hud = Hud::new(false);
    hud.status = Some(status(Stage::Capturing));
    hud.set_highlight(Highlight {
        checked: true,
        suspended: true,
    });
    assert!(hud.dirty);
    assert!(hud.highlight.checked && hud.highlight.suspended);
    hud.dirty = false;
    hud.set_highlight_error(true);
    assert!(hud.dirty);
    assert!(hud.highlight.checked);
    hud.set_highlight(Highlight {
        checked: false,
        suspended: true,
    });
    assert!(!hud.highlight_error);
}

#[test]
fn timer_reuses_geometry_only_on_a_stable_desktop() {
    let a = screen(1, 0, 1920, 1080, 1.);
    let b = screen(2, -1920, 1920, 1080, 1.25);
    let mut hud = Hud::new(true);
    hud.displays = vec![a, b];
    hud.moved = false;
    hud.status = Some(status(Stage::Capturing));
    let mut next = status(Stage::Capturing);
    next.timer = Some("00:01".into());
    assert!(hud.timer_only(&next, &[a, b]));
    assert!(!hud.timer_only(&next, &[a]));
    assert!(!hud.timer_only(&next, &[Display { scale: 2., ..a }, b]));
    assert!(!hud.timer_only(&next, &[screen(1, 50, 1920, 1080, 1.), b]));
    assert!(!hud.timer_only(
        &status(Stage::Finishing {
            exit_requested: false
        }),
        &[a, b]
    ));
    hud.invalidate_placement();
    assert!(!hud.timer_only(&next, &[a, b]));
}

#[test]
#[ignore = "release timer measurements, without native presentation"]
fn measure_hud_timer() {
    use super::paint::{Appearance, draw};
    use tiny_skia::Pixmap;
    let a = screen(1, 0, 3840, 2160, 2.);
    let mut placement = Placement::new(1, IntRect::from_xywh(640, 640, 601, 401));
    placement.check(Some(a)).unwrap();
    let mut hud = Hud::new(true);
    hud.displays = vec![a];
    hud.moved = false;
    let mut current = status(Stage::Capturing);
    let zones = layout(&placement, &[a], &current, true);
    let allocate = |z: &Zone| Pixmap::new(z.rect.width(), z.rect.height()).unwrap();
    let mut warmed: Vec<_> = zones.iter().map(allocate).collect();
    let appearance = Appearance {
        dark: false,
        hover: false,
        pressed: false,
        focused: false,
        hint: None,
        highlight: self::Highlight::default(),
        highlight_error: false,
    };
    for (z, p) in zones.iter().zip(&mut warmed) {
        draw(p, *z, &mut hud.fonts, &current, appearance);
    }
    for cached in [false, true, true, false] {
        let start = Instant::now();
        let mut allocations = 0;
        let mut layouts = 0;
        for t in 0..120 {
            hud.status = Some(current.clone());
            current.timer = Some(format!("{:02}:{:02}", t / 60, t % 60));
            if cached && hud.timer_only(&current, &[a]) {
                for (z, p) in zones
                    .iter()
                    .zip(&mut warmed)
                    .filter(|(z, _)| z.part == Part::Label)
                {
                    draw(p, *z, &mut hud.fonts, &current, appearance);
                    std::hint::black_box(p.data());
                }
            } else {
                layouts += 1;
                for z in layout(&placement, &[a], &current, true) {
                    let mut p = allocate(&z);
                    allocations += 1;
                    draw(&mut p, z, &mut hud.fonts, &current, appearance);
                    std::hint::black_box(p.data());
                }
            }
        }
        println!(
            "reuse={cached} layouts={layouts} pixmaps={allocations} elapsed={:?}",
            start.elapsed()
        );
        if cached {
            for (z, p) in zones.iter().zip(&warmed) {
                let mut reference = allocate(z);
                draw(&mut reference, *z, &mut hud.fonts, &current, appearance);
                assert_eq!(p, &reference);
            }
            assert_eq!(allocations, 0);
        }
    }
}
