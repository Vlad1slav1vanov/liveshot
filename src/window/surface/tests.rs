use super::*;

#[test]
fn copying_dirty_rows_into_the_previous_buffer_matches_a_full_update() {
    let mut source = [[20, 50, 90, 255]; 35];
    let mut partial = [0; 35];
    copy_rgb(&mut partial, &source);
    let regions = [
        IntRect::from_xywh(3, 1, 2, 2).unwrap(),
        IntRect::from_xywh(1, 4, 6, 1).unwrap(),
    ];
    for index in [10, 11, 17, 18, 29, 30, 31, 32, 33, 34] {
        source[index] = [243, 20, 10, 255];
    }
    let (current, _) = FrameUpdate::Partial(&regions)
        .repair_regions(1, None)
        .unwrap();
    copy_regions(&mut partial, &source, 7, current);

    let mut full = [0; 35];
    copy_rgb(&mut full, &source);
    assert_eq!(partial, full);
}

#[test]
fn new_or_stale_buffers_and_unspecified_redraws_need_a_full_update() {
    let regions = [IntRect::from_xywh(3, 1, 2, 2).unwrap()];
    assert_eq!(
        FrameUpdate::Partial(&regions).repair_regions(0, None),
        Err("buffer_age")
    );
    assert_eq!(
        FrameUpdate::Partial(&regions).repair_regions(2, None),
        Err("unknown_buffer_history")
    );
    assert_eq!(
        FrameUpdate::Partial(&[]).repair_regions(1, None),
        Err("empty_damage")
    );
    assert_eq!(
        FrameUpdate::Full("preview_invalidated").repair_regions(1, None),
        Err("preview_invalidated")
    );
}

#[test]
fn alternating_buffers_receive_changes_from_both_frames() {
    let width = 8;
    let mut source = [[20, 50, 90, 255]; 24];
    let mut buffers = [[0; 24]; 2];
    for buffer in &mut buffers {
        copy_rgb(buffer, &source);
    }
    let mut history = OutputHistory::default();
    for (frame, (index, color)) in [(1, 200), (18, 147), (7, 32), (14, 89)]
        .into_iter()
        .enumerate()
    {
        source[index] = [color, 0, 0, 255];
        let region =
            [IntRect::from_xywh((index % width) as i32, (index / width) as i32, 1, 1).unwrap()];
        let update = FrameUpdate::Partial(&region);
        let buffer = &mut buffers[frame % 2];
        if let Ok((current, previous)) = update.repair_regions(2, history.previous.as_deref()) {
            assert_eq!(current, &region);
            copy_regions(buffer, &source, width, previous);
            copy_regions(buffer, &source, width, current);
        } else {
            copy_rgb(buffer, &source);
        }
        history.record(update, true);
        let mut reference = [0; 24];
        copy_rgb(&mut reference, &source);
        assert_eq!(buffer, &reference);
    }
}

#[test]
fn full_update_or_failed_present_invalidates_previous_rectangles() {
    let rects = [IntRect::from_xywh(0, 0, 1, 1).unwrap()];
    let partial = FrameUpdate::Partial(&rects);
    let mut history = OutputHistory::default();
    history.record(partial, true);
    history.record(FrameUpdate::Full("scale_factor_changed"), true);
    assert!(
        partial
            .repair_regions(2, history.previous.as_deref())
            .is_err()
    );

    history.record(partial, true);
    history.record(partial, false);
    assert!(
        partial
            .repair_regions(2, history.previous.as_deref())
            .is_err()
    );
}

#[test]
fn resized_frame_rejects_previous_geometry_even_with_a_reusable_buffer() {
    let old = [IntRect::from_xywh(100, 100, 5, 5).unwrap()];
    let mut history = OutputHistory::default();
    history.record(FrameUpdate::Partial(&old), true);
    let resized = FrameUpdate::Full("full_composition");
    for age in [0, 1, 2, 3] {
        assert_eq!(
            resized.repair_regions(age, history.previous.as_deref()),
            Err("full_composition")
        );
    }
    history.record(resized, true);
    assert!(history.previous.is_none());
}
