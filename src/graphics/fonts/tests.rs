use super::*;

#[test]
fn text_clipping_never_writes_outside_a_small_canvas() {
    let mut fonts = Fonts::default();
    let mut clipped = tiny_skia::Pixmap::new(2, 1000).unwrap();
    let mut expected = clipped.clone();
    let point = Point::new(-6., 980.);
    fonts.draw(&mut expected.as_mut(), point, "Проверка", 28., [255; 3]);
    fonts.draw_clipped(
        &mut clipped.as_mut(),
        point,
        "Проверка",
        28.,
        [255; 3],
        Some(IntRect::from_xywh(-10, -20, 800, 1400).unwrap()),
    );
    assert_eq!(clipped, expected);
}

#[test]
fn wrapping_always_advances_even_when_one_character_is_too_wide() {
    let mut fonts = Fonts::default();
    for width in [-12., 0., 0.5, 2.] {
        let before = fonts.shaping_count;
        let lines = fonts.wrap("Яю", width, 14.);
        if width <= 0. {
            assert!(lines.is_empty());
            assert_eq!(fonts.shaping_count, before);
        } else {
            assert_eq!(lines.concat(), "Яю");
            assert_eq!(fonts.shaping_count - before, 1);
        }
    }
}

#[test]
fn wrapping_preserves_empty_lines_and_recovers_after_a_narrow_frame() {
    let mut fonts = Fonts::default();
    let value = "Ошибка\n\nПовторите";
    assert!(fonts.wrap(value, -1., 14.).is_empty());
    assert_eq!(fonts.wrap(value, 200., 14.), ["Ошибка", "", "Повторите"]);
    assert_eq!(fonts.wrap("", 1., 14.), [""]);
}

#[test]
fn wrapping_shapes_each_original_line_once() {
    let mut fonts = Fonts::default();
    for length in [10, 100, 1000] {
        let text = "Путь/".repeat(length);
        let before = fonts.shaping_count;
        let lines = fonts.wrap(&text, 140., 14.);
        assert_eq!(fonts.shaping_count - before, 1);
        assert_eq!(lines.concat(), text);
    }
}

#[test]
fn wrapping_uses_current_width_and_font_metrics_after_preloading() {
    let text = "Снимки/Изображения/".repeat(16);
    let mut fonts = Fonts::default();
    let normal = fonts.wrap(&text, 200., 14.);
    let enlarged = fonts.wrap(&text, 200., 28.);
    let wider = fonts.wrap(&text, 400., 28.);
    assert!(enlarged.len() > normal.len());
    assert!(wider.len() < enlarged.len());
    assert_eq!(enlarged.concat(), text);

    let mut preloaded = Fonts::preload(["Liveshot", "Настройки"], 14.);
    assert_eq!(preloaded.wrap(&text, 200., 14.), normal);
    assert_eq!(preloaded.wrap(&text, 200., 28.), enlarged);
    assert_eq!(preloaded.wrap(&text, 400., 28.), wider);
}
