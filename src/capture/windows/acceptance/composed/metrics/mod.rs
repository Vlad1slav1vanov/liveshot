mod matching;
mod tests;
mod trace;
use super::desktop::{DesktopFrame, Mode};
use crate::window::interaction_trace::frequency;
use anyhow::{Context, Result, ensure};
use matching::matching_sample;
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use trace::{TraceEvent, read_trace};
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
        let trace = read_trace(file)?;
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
                        let input = matching_sample(
                            samples,
                            &samples_by_tag,
                            tag,
                            (x, y),
                            *geometry_ticks,
                            mode.period,
                        );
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
