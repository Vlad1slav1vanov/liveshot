use super::desktop::{DesktopFrame, Mode};
use crate::window::interaction_trace::frequency;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{BufRead, BufReader},
    path::Path,
};

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Phase {
    Press,
    Move,
    Release,
}

#[derive(Serialize)]
pub(super) struct Sample {
    pub ticks: u64,
    pub tag: usize,
    pub phase: Phase,
    pub changed: bool,
    pub point: Option<(i32, i32)>,
}

#[derive(Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
enum TraceEvent {
    CaptureRequested {
        ticks: u64,
    },
    Input {
        ticks: u64,
        tag: usize,
        gesture: u32,
        x: f32,
        y: f32,
    },
    RedrawRequested {
        ticks: u64,
    },
    CompositionStarted {
        ticks: u64,
        frame: u32,
        gesture: u32,
        input_ticks: Option<u64>,
        geometry_ticks: Option<u64>,
    },
    BufferAcquired {
        started: u64,
        ticks: u64,
        frame: u32,
    },
    Presented {
        ticks: u64,
        frame: u32,
        reason: String,
        ok: bool,
    },
    #[serde(other)]
    Other,
}

#[derive(Default)]
pub(super) struct Measurements {
    pub input_to_screen: Vec<u64>,
    pub first: Vec<u64>,
    pub release: Vec<u64>,
    pub open: Vec<u64>,
    pub input_delivery: Vec<u64>,
    pub redraw_wait: Vec<u64>,
    pub compose: Vec<u64>,
    pub buffer_wait: Vec<u64>,
    pub submit_to_screen: Vec<u64>,
    pub full: BTreeSet<String>,
    pub expected: usize,
    pub updated: usize,
    pub longest_gap: u64,
    pub observer_drops: u32,
    pub unmatched_geometry: usize,
}

impl Measurements {
    pub(super) fn include(
        &mut self,
        file: &Path,
        samples: &[Sample],
        desktop: &[DesktopFrame],
        mode: Mode,
        continuous: bool,
    ) -> Result<()> {
        let trace: Vec<TraceEvent> = BufReader::new(File::open(file)?)
            .lines()
            .map(|line| Ok(serde_json::from_str(&line?)?))
            .collect::<Result<_>>()?;
        let press = samples.first().context("No press")?;
        let release = samples.last().context("No release")?;
        let first = samples
            .iter()
            .find(|sample| sample.changed)
            .context("No geometry changes")?;
        let gesture = trace
            .iter()
            .find_map(|event| match event {
                TraceEvent::Input { tag, gesture, .. } if *tag == press.tag => Some(*gesture),
                _ => None,
            })
            .context("Press did not reach the editor")?;

        let mut visible_geometry = Vec::new();
        let mut final_geometry = None;
        let mut first_desktop = None;
        let mut opened = false;
        let mut shown = BTreeSet::new();
        let mut frame_ids = BTreeMap::new();
        for screen in desktop {
            if let Some(marker) = screen.marker {
                frame_ids.entry(marker).or_insert(screen);
            }
        }
        let samples_by_tag: BTreeMap<_, _> =
            samples.iter().map(|sample| (sample.tag, sample)).collect();
        let received: BTreeMap<_, _> = trace
            .iter()
            .filter_map(|event| match event {
                TraceEvent::Input {
                    ticks, tag, x, y, ..
                } => Some((*ticks, (*tag, (*x, *y)))),
                _ => None,
            })
            .collect();
        let mut requested = None;
        let mut composed = None;
        for event in &trace {
            match event {
                TraceEvent::CaptureRequested { ticks } => first_desktop = Some(*ticks),
                TraceEvent::RedrawRequested { ticks } => {
                    requested.get_or_insert(*ticks);
                }
                TraceEvent::CompositionStarted {
                    ticks,
                    frame,
                    gesture: frame_gesture,
                    input_ticks,
                    geometry_ticks,
                } => {
                    let request = requested.take();
                    let Some(&screen) = frame_ids.get(frame) else {
                        continue;
                    };
                    if !opened {
                        if let Some(started) = first_desktop {
                            self.open.push(screen.ticks.saturating_sub(started));
                        }
                        opened = true;
                    }
                    if *frame_gesture != gesture {
                        continue;
                    }
                    composed = Some((*frame, *ticks, screen.ticks));
                    if let Some(request) = request {
                        self.redraw_wait.push(ticks.saturating_sub(request));
                    }
                    let Some(geometry_ticks) = geometry_ticks else {
                        continue;
                    };
                    if shown.insert(*geometry_ticks)
                        && let Some(&(tag, (x, y))) = received.get(geometry_ticks)
                    {
                        let input = samples_by_tag.get(&tag).copied().or_else(|| {
                            let arrived =
                                samples.partition_point(|sample| sample.ticks <= *geometry_ticks);
                            samples[..arrived]
                                .iter()
                                .rev()
                                .take_while(|sample| {
                                    geometry_ticks.saturating_sub(sample.ticks) < mode.period * 2
                                })
                                .find(|sample| {
                                    sample
                                        .point
                                        .is_some_and(|(px, py)| (px as f32, py as f32) == (x, y))
                                })
                        });
                        if let Some(input) = input {
                            self.input_delivery
                                .push(geometry_ticks.saturating_sub(input.ticks));
                            self.input_to_screen
                                .push(screen.ticks.saturating_sub(input.ticks));
                            visible_geometry.push(screen.ticks);
                        } else {
                            self.unmatched_geometry += 1;
                        }
                    }
                    if input_ticks
                        .and_then(|ticks| received.get(&ticks))
                        .is_some_and(|(tag, _)| *tag == release.tag)
                    {
                        final_geometry.get_or_insert(*geometry_ticks);
                    }
                }
                TraceEvent::BufferAcquired {
                    started,
                    ticks,
                    frame,
                } => {
                    if let Some((composed_frame, compose_started, _)) = composed
                        && composed_frame == *frame
                    {
                        self.compose.push(started.saturating_sub(compose_started));
                        self.buffer_wait.push(ticks.saturating_sub(*started));
                    }
                }
                TraceEvent::Presented {
                    ticks,
                    frame,
                    reason,
                    ok,
                } => {
                    if let Some((composed_frame, _, display)) = composed
                        && composed_frame == *frame
                    {
                        ensure!(*ok, "The editor failed to present frame {frame}");
                        self.submit_to_screen.push(display.saturating_sub(*ticks));
                        if reason != "partial" {
                            self.full.insert(reason.clone());
                        }
                    }
                }
                _ => {}
            }
        }
        let first_shown = visible_geometry
            .first()
            .context("No geometry reached the desktop")?;
        let final_geometry =
            final_geometry.context("No frame was seen after releasing the button")?;
        let final_shown = trace
            .iter()
            .find_map(|event| match event {
                TraceEvent::CompositionStarted {
                    frame,
                    gesture: observed,
                    geometry_ticks: Some(ticks),
                    ..
                } if *observed == gesture && *ticks == final_geometry => {
                    Some(frame_ids.get(frame)?.ticks)
                }
                _ => None,
            })
            .context("Final geometry was not displayed")?;
        self.first.push(first_shown.saturating_sub(first.ticks));
        self.release.push(final_shown.saturating_sub(release.ticks));
        if continuous {
            let (expected, updated, longest) = cadence(mode, samples, &visible_geometry);
            self.expected += expected;
            self.updated += updated;
            self.longest_gap = self.longest_gap.max(longest);
            self.observer_drops += desktop
                .iter()
                .filter(|frame| (first.ticks..=final_shown).contains(&frame.ticks))
                .map(|frame| frame.accumulated.saturating_sub(1))
                .sum::<u32>();
        }
        Ok(())
    }

    pub(super) fn report(&self, label: &str) {
        println!("{label}:");
        for (name, samples) in [
            ("input_to_screen", &self.input_to_screen),
            ("first", &self.first),
            ("release", &self.release),
            ("opening", &self.open),
            ("input_delivery", &self.input_delivery),
            ("redraw_wait", &self.redraw_wait),
            ("composition", &self.compose),
            ("buffer_wait", &self.buffer_wait),
            ("submit_to_screen", &self.submit_to_screen),
        ] {
            if !samples.is_empty() {
                let mut sorted = samples.clone();
                sorted.sort_unstable();
                let percentile = |p: usize| ms(sorted[(sorted.len() * p).div_ceil(100) - 1]);
                println!(
                    "  {name} n={} p95={:.2} p99={:.2} ms",
                    sorted.len(),
                    percentile(95),
                    percentile(99)
                );
            }
        }
        if self.expected > 0 {
            println!(
                "  visible={}/{} ({:.2}%) longest_gap={:.2} ms observer_drops={} unmatched_geometry={} full={:?}",
                self.updated,
                self.expected,
                self.updated as f64 * 100. / self.expected as f64,
                ms(self.longest_gap),
                self.observer_drops,
                self.unmatched_geometry,
                self.full
            );
        }
    }
}

fn ms(ticks: u64) -> f64 {
    ticks as f64 * 1000. / frequency() as f64
}

fn cadence(mode: Mode, samples: &[Sample], visible: &[u64]) -> (usize, usize, u64) {
    let relative = |ticks| i128::from(ticks) - i128::from(mode.vblank);
    let period = i128::from(mode.period);
    let expected: BTreeSet<_> = samples
        .iter()
        .filter(|sample| sample.phase == Phase::Move && sample.changed)
        .map(|sample| (relative(sample.ticks) + period - 1).div_euclid(period))
        .collect();
    let observed: BTreeSet<_> = visible
        .iter()
        .map(|&ticks| (relative(ticks) + period / 2).div_euclid(period))
        .collect();
    let longest = visible
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .max()
        .unwrap_or(0);
    (
        expected.len(),
        expected.intersection(&observed).count(),
        longest,
    )
}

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
