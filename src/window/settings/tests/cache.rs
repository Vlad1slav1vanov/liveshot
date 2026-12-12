use super::*;

#[test]
fn cached_text_and_targets_match_full_layout_across_hover_and_invalidation() {
    let mut fonts = Fonts::default();
    let mut view = SettingsView::default();
    let mut data = Fixture::default();
    let mut canvas = Pixmap::new(720, 648).unwrap();
    let mut scale = 1.;
    let mut dark = false;
    let mut state = still();
    let mut pointer = None;
    for step in 0..10 {
        let rebuild = match step {
            0 => true,
            1 => false, // Only hover changed.
            2 => {
                dark = true;
                false
            }
            3 => {
                data.path = "Изображения/Снимки экрана".into();
                true
            }
            4 => {
                data.profile.notifications = false;
                true
            }
            5 => {
                scale = 1.25;
                true
            }
            6 => {
                canvas = Pixmap::new(640, 500).unwrap();
                true
            }
            7 => {
                fonts = Fonts::preload(["Liveshot"], 14.);
                true
            }
            8 => {
                view.page = Shortcuts;
                true
            }
            _ => {
                data.errors[0] = Some("Занято".into());
                true
            }
        };
        let builds = view.builds;
        let shapes = fonts.shaping_count;
        let hits = view.draw(
            &mut canvas,
            &mut fonts,
            &mut state,
            pointer,
            scale,
            dark,
            data.content(),
        );
        assert_eq!(view.builds - builds, usize::from(rebuild), "step {step}");
        if !rebuild {
            assert_eq!(fonts.shaping_count, shapes);
        }
        let mut reference = SettingsView {
            page: view.page,
            ..Default::default()
        };
        let mut fresh = Pixmap::new(canvas.width(), canvas.height()).unwrap();
        let expected = reference.draw(
            &mut fresh,
            &mut fonts,
            &mut still(),
            pointer,
            scale,
            dark,
            data.content(),
        );
        assert_eq!(hits, expected, "step {step}");
        assert_eq!(canvas, fresh, "step {step}");
        let next = match step {
            0 => &hits[1], // Tab next to General.
            1 => {
                save_preview(&canvas, "tab-hover", dark);
                hits.iter().find(|t| t.action == NOTIFICATIONS).unwrap()
            }
            2 => {
                save_preview(&canvas, "toggle-hover", dark);
                &hits[0]
            }
            _ => &hits[step % hits.len()],
        };
        pointer = Some(center(next));
    }
}

#[test]
#[ignore = "release measurement of settings hover, raster and RGB output"]
fn measure_settings_hover() {
    const N: usize = 120;
    let data = Fixture::default();
    let mut fonts = Fonts::default();
    for (width, height) in [(1920, 1080), (3840, 2160)] {
        let mut canvas = Pixmap::new(width, height).unwrap();
        let mut output = vec![0_u32; (width * height) as usize];
        let mut view = SettingsView::default();
        let mut state = still();
        let hits = view.draw(
            &mut canvas,
            &mut fonts,
            &mut state,
            None,
            1.,
            false,
            data.content(),
        );
        crate::window::surface::copy_rgb(&mut output, canvas.data().as_chunks::<4>().0);
        for run in 0..3 {
            for cached in [run % 2 != 0, run % 2 == 0] {
                let mut times = Vec::with_capacity(N);
                let before = (view.builds, fonts.shaping_count);
                for i in 0..N {
                    let pointer = Some(center(&hits[i % hits.len()]));
                    let start = Instant::now();
                    if !cached {
                        view.cache = None;
                    }
                    let current = view.draw(
                        &mut canvas,
                        &mut fonts,
                        &mut state,
                        pointer,
                        1.,
                        false,
                        data.content(),
                    );
                    crate::window::surface::copy_rgb(&mut output, canvas.data().as_chunks::<4>().0);
                    times.push(start.elapsed());
                    assert_eq!(current, hits);
                    std::hint::black_box(&output);
                }
                times.sort_unstable();
                let builds = view.builds - before.0;
                let shapes = fonts.shaping_count - before.1;
                eprintln!(
                    "settings {width}x{height} run={run} cached={cached} n={N} builds={builds} shapes={shapes} p95={:?}",
                    times[113]
                );
                assert_eq!(builds, if cached { 0 } else { N });
                if cached {
                    assert_eq!(shapes, 0);
                }
            }
        }
    }
}
