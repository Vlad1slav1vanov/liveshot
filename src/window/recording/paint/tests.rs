use super::*;
use crate::{
    settings::AudioSources,
    window::recording::placement::{Display, Placement, layout},
};
use tiny_skia::{IntRect, PixmapPaint};

#[test]
fn panel_states_are_distinct_and_time_and_audio_fit() {
    sheet(true, "LIVESHOT_RECORDING_PANEL_SHEET");
    sheet(false, "LIVESHOT_RECORDING_PANEL_SHEET_LIGHT");
}

#[test]
fn highlight_button_distinguishes_saved_on_and_suspended_in_either_theme() {
    let mut fonts = Fonts::default();
    for scale in [1.25, 2.] {
        let display = Display {
            id: 1,
            scale,
            bounds: IntRect::from_xywh(0, 0, 1800, 1200).unwrap(),
        };
        let mut placement = Placement::new(1, IntRect::from_xywh(200, 300, 701, 501));
        placement.check(Some(display)).unwrap();
        let status = Status {
            id: 1,
            is_gif: false,
            stage: Stage::Capturing,
            timer: None,
            audio: Some(AudioSources::default()),
        };
        let zone = layout(&placement, &[display], &status, false)
            .into_iter()
            .find(|zone| zone.part == Part::Highlight)
            .unwrap();
        for dark in [false, true] {
            let mut draw_button = |checked, suspended| {
                let mut pixels = Pixmap::new(zone.rect.width(), zone.rect.height()).unwrap();
                draw(
                    &mut pixels,
                    zone,
                    &mut fonts,
                    &status,
                    Appearance {
                        dark,
                        hover: false,
                        pressed: false,
                        focused: false,
                        hint: None,
                        highlight: Highlight { checked, suspended },
                        highlight_error: false,
                    },
                );
                pixels
            };
            let off = draw_button(false, false);
            let on = draw_button(true, false);
            let paused = draw_button(true, true);
            assert_ne!(off.data(), on.data());
            assert_ne!(paused.data(), on.data());
        }
    }
}

fn sheet(dark: bool, output: &str) {
    let mut fonts = Fonts::default();
    let mut sheet = Pixmap::new(720, 960).unwrap();
    sheet.fill(Color::from_rgba8(229, 234, 242, 255));
    let screen = Display {
        id: 1,
        scale: 2.,
        bounds: IntRect::from_xywh(0, 0, 1800, 1200).unwrap(),
    };
    let mut top = 22;
    for (stage, gif, tip) in [
        (Stage::Countdown(3), true, false),
        (Stage::Starting, false, false),
        (Stage::Capturing, false, false),
        (Stage::Capturing, false, true),
        (Stage::Capturing, true, false),
        (Stage::Capturing, true, true),
        (
            Stage::Finishing {
                exit_requested: false,
            },
            true,
            false,
        ),
    ] {
        let status = Status {
            id: 1,
            is_gif: gif,
            stage,
            timer: (stage == Stage::Capturing).then(|| "01:23:45".to_owned()),
            audio: (!gif).then_some(AudioSources {
                microphone: false,
                system: false,
            }),
        };
        let mut placement = Placement::new(screen.id, IntRect::from_xywh(200, 300, 701, 501));
        placement.check(Some(screen)).unwrap();
        let controls = layout(&placement, &[screen], &status, false);
        assert_eq!(
            controls.len(),
            if matches!(stage, Stage::Finishing { .. }) {
                1
            } else if stage == Stage::Capturing && !gif {
                3
            } else {
                2
            }
        );
        let mut left = 24;
        for zone in controls {
            let mut pixels = Pixmap::new(zone.rect.width(), zone.rect.height()).unwrap();
            draw(
                &mut pixels,
                zone,
                &mut fonts,
                &status,
                Appearance {
                    dark,
                    hover: tip,
                    pressed: false,
                    focused: matches!(stage, Stage::Countdown(_)),
                    hint: tip.then_some(if gif {
                        "Стоп · Ctrl + Alt + G"
                    } else {
                        "Стоп · Ctrl + Alt + R"
                    }),
                    highlight: Highlight {
                        checked: tip,
                        suspended: false,
                    },
                    highlight_error: false,
                },
            );
            if zone.part == Part::Label {
                let red = pixels
                    .data()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|[r, g, b, _]| *r > 230 && *g < 90 && *b < 99);
                assert_eq!(red, stage == Stage::Capturing);
                assert!(
                    pixels
                        .data()
                        .chunks_exact(zone.rect.width() as usize * 4)
                        .all(|row| {
                            let r = row[row.len() - 16];
                            if dark { r < 120 } else { r > 120 }
                        })
                );
            }
            sheet.draw_pixmap(
                left,
                top,
                pixels.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
            left += zone.rect.width() as i32;
        }
        top += 132;
    }
    if let Some(output) = std::env::var_os(output) {
        sheet.save_png(output).unwrap();
    }
}
