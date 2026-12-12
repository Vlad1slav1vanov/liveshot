use super::*;
use crate::window::result::Thumbnails;
use std::{path::PathBuf, time::Duration};

#[test]
fn card_layout_reserves_room_for_every_keyboard_target_and_limits_filename_width() {
    let mut fonts = Fonts::default();
    for kind in [Kind::Png, Kind::Gif, Kind::Mp4, Kind::Clipboard] {
        let buttons: Vec<_> = buttons(kind).collect();
        let compact = kind == Kind::Clipboard;
        let (width, height) = if compact {
            (394., 88.)
        } else {
            (WIDTH, HEIGHT)
        };
        for (action, rect) in &buttons {
            assert!(rect.right() < width && rect.bottom() < height);
            assert!(fonts.width(action.label(), 13.) + 14. <= rect.width());
            assert!(rect.height() >= 36.);
        }
        assert!(
            buttons
                .windows(2)
                .all(|pair| pair[0].1.right() + 6. <= pair[1].1.left())
        );
        let output = Outcome {
            path: (!compact).then(|| {
                PathBuf::from(match kind {
                    Kind::Png => "Снимок — окно выбора области.png",
                    Kind::Gif => "Liveshot-1797068000.gif",
                    _ => "Liveshot-1797069000-2.mp4",
                })
            }),
            kind,
            warning: (kind == Kind::Mp4)
                .then(|| "Дисплей отключён. Сохранена доступная часть видео.".into()),
            images: Thumbnails {
                frames: if kind == Kind::Png {
                    let icon =
                        Pixmap::decode_png(include_bytes!("../../../../assets/icons/liveshot.png"))
                            .unwrap();
                    let mut preview = Pixmap::new(160, 90).unwrap();
                    preview.fill(Color::from_rgba8(32, 43, 60, 255));
                    let scale = 64. / icon.width() as f32;
                    preview.draw_pixmap(
                        0,
                        0,
                        icon.as_ref(),
                        &Default::default(),
                        Transform::from_row(scale, 0., 0., scale, 48., 13.),
                        None,
                    );
                    vec![(preview, Duration::ZERO)]
                } else {
                    vec![]
                },
                size: Some((1920, 1080)),
                duration: matches!(kind, Kind::Mp4 | Kind::Gif).then(|| Duration::from_secs(156)),
            },
        };
        for dark in [true, false] {
            let mut canvas = Pixmap::new(width as u32 * 2, height as u32 * 2).unwrap();
            let mut state = CardView::default();
            state.paint(&mut canvas, &mut fonts, &output, 2., dark);
            let before = canvas.clone();
            state.focus = Some(Action::Close);
            state.paint(&mut canvas, &mut fonts, &output, 2., dark);
            assert_ne!(before.data(), canvas.data());
            if let Some(dir) = std::env::var_os("LIVESHOT_RESULT_PREVIEWS") {
                canvas
                    .save_png(PathBuf::from(dir).join(format!(
                        "result-{kind:?}-{}.png",
                        if dark { "dark" } else { "light" }
                    )))
                    .unwrap();
            }
        }
    }
    let name = fit(
        &mut fonts,
        &format!("{}-2.mp4", "очень длинное имя".repeat(4)),
        14.,
        280.,
    );
    assert!(name.ends_with("-2.mp4") && fonts.width(&name, 14.) <= 280.);
}
