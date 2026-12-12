use super::*;
use tiny_skia::Pixmap;
#[test]
fn each_action_uses_the_published_file_and_close_is_non_destructive() {
    let directory = tempfile::tempdir().unwrap();
    let image = Pixmap::new(500, 200).unwrap();
    let path = directory.path().join("Файл-2.png");
    image.save_png(&path).unwrap();
    let output = Outcome {
        path: Some(path.clone()),
        kind: Kind::Png,
        warning: None,
        images: Default::default(),
    };
    for (command, destination) in [
        (Action::Folder, directory.path()),
        (Action::Open, path.as_path()),
    ] {
        let mut called = false;
        output
            .execute(
                command,
                |actual| {
                    assert_eq!(actual, destination);
                    called = true;
                    Ok(())
                },
                |_| unreachable!(),
            )
            .unwrap();
        assert!(called);
    }
    let mut copied = false;
    output
        .execute(
            Action::Copy,
            |_| unreachable!(),
            |actual| {
                actions::prepare(actual)?;
                assert_eq!(Pixmap::load_png(actual).unwrap(), image);
                copied = true;
                Ok(())
            },
        )
        .unwrap();
    assert!(copied);
    output
        .execute(Action::Close, |_| unreachable!(), |_| unreachable!())
        .unwrap();
    assert!(path.exists());
    std::fs::rename(&path, directory.path().join("Перенесён.png")).unwrap();
    for command in [Action::Copy, Action::Open] {
        let error = output
            .execute(
                command,
                |_| unreachable!(),
                |path| actions::prepare(path).map(drop),
            )
            .unwrap_err();
        assert!(format!("{error:#}").contains("перемещён"));
    }
    assert_eq!(Card::actions(Kind::Clipboard), &[Action::Close]);
}

#[test]
fn only_ordinary_idle_results_expire() {
    let now = Instant::now();
    assert_eq!(
        deadline(Some(now), false, false),
        Some(now + Duration::from_secs(5))
    );
    assert_eq!(deadline(Some(now), true, false), None);
    assert_eq!(deadline(Some(now), false, true), None);
    let mut results = Results::default();
    let fragment = |warning| Outcome {
        path: Some("actual-2.mp4".into()),
        kind: Kind::Mp4,
        warning,
        images: Thumbnails {
            size: Some((602, 402)),
            duration: Some(Duration::from_secs(3665)),
            ..Default::default()
        },
    };
    results.publish(fragment(None), false);
    assert!(results.pending.is_none());
    results.publish(fragment(Some("Потерян дисплей".into())), false);
    let outcome = results.pending.as_ref().unwrap();
    assert_eq!(outcome.title(), "Сохранён фрагмент");
    assert!(outcome.details().contains("602 × 402   ·   01:01:05"));
    let previous = results.generation;
    results.dismiss();
    results.thumbnail(previous, Default::default());
    assert!(results.pending.is_none() && results.card.is_none());
}

#[test]
fn first_frame_has_final_metadata_before_preview_and_stale_events_are_harmless() {
    use crate::recording::{Format, Saved};
    let mut results = Results::default();
    let gif = || {
        Outcome::recording(Saved {
            format: Format::Gif,
            path: "animation.gif".into(),
            size: (320, 180),
            duration: Duration::from_secs(12),
            interrupted: None,
            preview: None,
        })
    };
    results.publish(gif(), false);
    assert!(results.pending.is_none());
    results.publish(gif(), true);
    let initial = results.pending.as_ref().unwrap();
    assert_eq!(initial.details(), "GIF   ·   320 × 180   ·   00:12");
    assert!(initial.images.frames.is_empty());
    let old = results.generation;
    let copy_id = start_test_copy(&mut results);
    results.publish(
        Outcome::recording(Saved {
            format: Format::Mp4,
            path: "fragment.mp4".into(),
            size: (602, 402),
            duration: Duration::from_secs(3),
            interrupted: Some("Потерян дисплей".into()),
            preview: None,
        }),
        false,
    );
    results.thumbnail(old, vec![(Pixmap::new(1, 1).unwrap(), Duration::ZERO)]);
    results.finish_copy(copy_id, Err(anyhow::anyhow!("old copy")));
    let next = results.pending.as_ref().unwrap();
    assert_eq!(next.details(), "MP4   ·   602 × 402   ·   00:03");
    assert_eq!(
        next.path.as_deref(),
        Some(std::path::Path::new("fragment.mp4"))
    );
    assert_eq!(next.warning.as_deref(), Some("Потерян дисплей"));
    assert_eq!(
        Card::actions(next.kind),
        &[Action::Open, Action::Folder, Action::Close]
    );
    assert!(next.images.frames.is_empty() && !results.copy.pending);
}

fn start_test_copy(results: &mut Results) -> u64 {
    let mut id = None;
    results
        .copy
        .start(|serial| {
            id = Some(serial);
            Ok(())
        })
        .unwrap();
    id.unwrap()
}

#[test]
fn copying_a_path_supersedes_a_png_even_when_the_same_card_is_used_again() {
    let mut results = Results::default();
    let first = start_test_copy(&mut results);
    results.cancel_copy();
    assert!(!results.copy.pending);
    let second = start_test_copy(&mut results);
    assert_ne!(first, second);
    results.finish_copy(first, Err(anyhow::anyhow!("late response")));
    assert!(results.copy.pending);
    results.finish_copy(second, Err(anyhow::anyhow!("current response")));
    assert!(!results.copy.pending);
    assert!(
        results
            .copy
            .start(|_| anyhow::bail!("thread unavailable"))
            .is_err()
    );
    assert!(!results.copy.pending);
}
