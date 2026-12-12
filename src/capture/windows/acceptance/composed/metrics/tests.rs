use super::*;
#[test]
fn cadence_counts_missed_updates_and_excludes_a_pause() {
    let mode = Mode {
        width: 1920,
        height: 1080,
        vblank: 100,
        period: 10,
    };
    let samples =
        [(101, true), (111, true), (121, false), (131, true)].map(|(ticks, changed)| Sample {
            ticks,
            tag: 0,
            phase: Phase::Move,
            changed,
            point: None,
        });
    assert_eq!(cadence(mode, &samples, &[110, 140]), (3, 2, 30));
}

#[test]
fn matching_sample_prefers_the_tag_even_outside_the_coordinate_window() {
    let samples = [(100, 1, (5, 5)), (199, 2, (10, 10))].map(|(ticks, tag, point)| Sample {
        ticks,
        tag,
        phase: Phase::Move,
        changed: true,
        point: Some(point),
    });
    let by_tag = samples.iter().map(|sample| (sample.tag, sample)).collect();
    assert_eq!(
        matching_sample(&samples, &by_tag, 1, (10., 10.), 200, 10).map(|sample| sample.ticks),
        Some(100)
    );
}

#[test]
fn matching_sample_uses_the_latest_coordinate_at_or_before_arrival() {
    let samples = [(101, 1), (105, 2), (106, 3)].map(|(ticks, tag)| Sample {
        ticks,
        tag,
        phase: Phase::Move,
        changed: true,
        point: Some((10, 10)),
    });
    let by_tag = samples.iter().map(|sample| (sample.tag, sample)).collect();
    assert_eq!(
        matching_sample(&samples, &by_tag, 999, (10., 10.), 105, 10).map(|sample| sample.tag),
        Some(2)
    );
}

#[test]
fn matching_sample_excludes_a_coordinate_exactly_two_periods_old() {
    let samples = [Sample {
        ticks: 100,
        tag: 1,
        phase: Phase::Move,
        changed: true,
        point: Some((10, 10)),
    }];
    let by_tag = samples.iter().map(|sample| (sample.tag, sample)).collect();
    assert!(matching_sample(&samples, &by_tag, 999, (10., 10.), 120, 10).is_none());
}

#[test]
fn matching_sample_includes_a_coordinate_just_inside_two_periods() {
    let samples = [Sample {
        ticks: 100,
        tag: 1,
        phase: Phase::Move,
        changed: true,
        point: Some((10, 10)),
    }];
    let by_tag = samples.iter().map(|sample| (sample.tag, sample)).collect();
    assert_eq!(
        matching_sample(&samples, &by_tag, 999, (10., 10.), 119, 10).map(|sample| sample.tag),
        Some(1)
    );
}

#[test]
fn matching_sample_does_not_invent_coordinates_for_an_unlocated_sample() {
    let samples = [Sample {
        ticks: 100,
        tag: 1,
        phase: Phase::Move,
        changed: true,
        point: None,
    }];
    let by_tag = samples.iter().map(|sample| (sample.tag, sample)).collect();
    assert!(matching_sample(&samples, &by_tag, 999, (0., 0.), 101, 10).is_none());
}

#[test]
fn composed_trace_uses_the_first_shown_timestamp_and_reports_the_gap() -> Result<()> {
    use std::io::Write;

    let mut trace = tempfile::NamedTempFile::new()?;
    writeln!(
        trace,
        r#"{{"event":"capture_requested","ticks":90}}
{{"event":"input","ticks":102,"tag":1,"gesture":1,"x":5,"y":5}}
{{"event":"input","ticks":105,"tag":2,"gesture":1,"x":10,"y":10}}
{{"event":"redraw_requested","ticks":106}}
{{"event":"composition_started","ticks":107,"frame":1,"gesture":1,"input_ticks":105,"geometry_ticks":105}}
{{"event":"buffer_acquired","started":108,"ticks":108,"frame":1}}
{{"event":"presented","ticks":109,"frame":1,"reason":"full_composition","ok":true}}
{{"event":"input","ticks":132,"tag":5,"gesture":1,"x":20,"y":20}}
{{"event":"composition_started","ticks":133,"frame":2,"gesture":1,"input_ticks":132,"geometry_ticks":132}}
{{"event":"input","ticks":143,"tag":6,"gesture":1,"x":20,"y":20}}
{{"event":"composition_started","ticks":144,"frame":3,"gesture":1,"input_ticks":143,"geometry_ticks":132}}"#
    )?;
    let samples = [
        (100, Phase::Press, false),
        (101, Phase::Move, true),
        (111, Phase::Move, true),
        (121, Phase::Move, false),
        (131, Phase::Move, true),
        (142, Phase::Release, false),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (ticks, phase, changed))| Sample {
        ticks,
        tag: index + 1,
        phase,
        changed,
        point: None,
    })
    .collect::<Vec<_>>();
    let desktop = [(110, 1), (119, 1), (140, 2), (150, 3)].map(|(ticks, marker)| DesktopFrame {
        ticks,
        marker: Some(marker),
        accumulated: 1,
    });
    let mode = Mode {
        width: 1920,
        height: 1080,
        vblank: 100,
        period: 10,
    };
    let mut stats = Measurements::default();
    stats.include(trace.path(), &samples, &desktop, mode, true)?;
    assert_eq!(stats.input_to_screen, [9, 9]);
    assert_eq!(stats.release, [0]);
    assert_eq!(
        (stats.expected, stats.updated, stats.longest_gap),
        (3, 2, 30)
    );
    assert_eq!(stats.full, BTreeSet::from(["full_composition".to_owned()]));
    Ok(())
}

#[test]
fn composed_trace_preserves_all_metrics_with_coalescing_fallback_and_observer_loss() -> Result<()> {
    use std::io::Write;

    let mut trace = tempfile::NamedTempFile::new()?;
    trace.write_all(
        br#"{"event":"capture_requested","ticks":90}
{"event":"input","ticks":102,"tag":1,"gesture":1,"x":5,"y":5}
{"event":"input","ticks":105,"tag":2,"gesture":1,"x":10,"y":10}
{"event":"redraw_requested","ticks":106}
{"event":"redraw_requested","ticks":107}
{"event":"composition_started","ticks":108,"frame":1,"gesture":1,"input_ticks":105,"geometry_ticks":105}
{"event":"buffer_acquired","started":109,"ticks":109,"frame":1}
{"event":"presented","ticks":110,"frame":1,"reason":"full_composition","ok":true}
{"event":"redraw_requested","ticks":112}
{"event":"input","ticks":113,"tag":999,"gesture":1,"x":20,"y":20}
{"event":"composition_started","ticks":114,"frame":2,"gesture":1,"input_ticks":113,"geometry_ticks":113}
{"event":"buffer_acquired","started":115,"ticks":116,"frame":2}
{"event":"presented","ticks":117,"frame":2,"reason":"partial","ok":true}
{"event":"input","ticks":123,"tag":998,"gesture":1,"x":99,"y":99}
{"event":"composition_started","ticks":124,"frame":3,"gesture":1,"input_ticks":123,"geometry_ticks":123}
{"event":"buffer_acquired","started":125,"ticks":126,"frame":3}
{"event":"presented","ticks":127,"frame":3,"reason":"partial","ok":true}
{"event":"input","ticks":132,"tag":6,"gesture":1,"x":40,"y":40}
{"event":"composition_started","ticks":133,"frame":4,"gesture":1,"input_ticks":132,"geometry_ticks":132}
{"event":"buffer_acquired","started":134,"ticks":135,"frame":4}
{"event":"presented","ticks":137,"frame":4,"reason":"partial","ok":true}
{"event":"input","ticks":143,"tag":7,"gesture":1,"x":40,"y":40}
{"event":"composition_started","ticks":144,"frame":5,"gesture":1,"input_ticks":143,"geometry_ticks":132}
{"event":"buffer_acquired","started":145,"ticks":146,"frame":5}
{"event":"presented","ticks":147,"frame":5,"reason":"partial","ok":true}
"#,
    )?;
    let samples = [
        (100, Phase::Press, false, (5, 5)),
        (101, Phase::Move, true, (10, 10)),
        (104, Phase::Move, true, (10, 10)),
        (111, Phase::Move, true, (20, 20)),
        (121, Phase::Move, false, (30, 30)),
        (131, Phase::Move, true, (40, 40)),
        (142, Phase::Release, false, (40, 40)),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (ticks, phase, changed, point))| Sample {
        ticks,
        tag: index + 1,
        phase,
        changed,
        point: Some(point),
    })
    .collect::<Vec<_>>();
    let desktop = [
        (110, 1, 1),
        (119, 1, 1),
        (120, 2, 1),
        (130, 3, 3),
        (140, 4, 1),
        (150, 5, 4),
    ]
    .map(|(ticks, marker, accumulated)| DesktopFrame {
        ticks,
        marker: Some(marker),
        accumulated,
    });
    let mode = Mode {
        width: 1920,
        height: 1080,
        vblank: 100,
        period: 10,
    };
    let mut stats = Measurements::default();
    stats.include(trace.path(), &samples, &desktop, mode, true)?;
    assert_eq!(stats.input_to_screen, [9, 9, 9]);
    assert_eq!(stats.input_delivery, [4, 2, 1]);
    assert_eq!(stats.first, [9]);
    assert_eq!(stats.release, [0]);
    assert_eq!(stats.open, [20]);
    assert_eq!(stats.redraw_wait, [2, 2]);
    assert_eq!(stats.compose, [1, 1, 1, 1, 1]);
    assert_eq!(stats.buffer_wait, [0, 1, 1, 1, 1]);
    assert_eq!(stats.submit_to_screen, [0, 3, 3, 3, 3]);
    assert_eq!(stats.full, BTreeSet::from(["full_composition".to_owned()]));
    assert_eq!(
        (
            stats.expected,
            stats.updated,
            stats.longest_gap,
            stats.observer_drops,
            stats.unmatched_geometry,
        ),
        (3, 3, 20, 2, 1)
    );
    Ok(())
}
