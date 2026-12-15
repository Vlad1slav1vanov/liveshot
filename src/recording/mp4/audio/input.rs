use super::{Packet, SECOND};
use std::collections::VecDeque;

struct TimedPacket {
    start: f64,
    end: f64,
    ticks_per_frame: f64,
    samples: Vec<[f32; 2]>,
}

struct End {
    time: f64,
    position: Option<u64>,
    rate: u32,
}

#[derive(Default)]
pub(super) struct Input {
    packets: VecDeque<TimedPacket>,
    end: Option<End>,
    phase_error: f64,
    has_clock: bool,
    rendered: Option<f64>,
}

impl Input {
    pub(super) fn push(&mut self, mut packet: Packet) {
        if packet.rate == 0 || packet.samples.is_empty() {
            return;
        }

        let ticks_per_frame = SECOND as f64 / f64::from(packet.rate);
        let duration = ticks_per_frame * packet.samples.len() as f64;
        let observed = packet.time as f64;
        let mut start = observed;
        if let Some(last) = &mut self.end {
            let frame_delta = packet
                .position
                .zip(last.position)
                .map(|(now, end)| (i128::from(now) - i128::from(end)) as f64);
            if packet.reliable
                && !self.has_clock
                && !packet.discontinuity
                && frame_delta.is_none_or(|delta| delta == 0.)
            {
                let shift = observed - last.time;
                // Refine the estimate for an unreliable first packet before
                // any queued audio has become part of the track.
                if self.packets.front().is_some_and(|first| {
                    self.rendered
                        .is_none_or(|time| time < first.start.min(first.start + shift))
                }) {
                    last.time += shift;
                    for item in &mut self.packets {
                        item.start += shift;
                        item.end += shift;
                    }
                }
            }
            let residual = observed - last.time;
            // A monotonic device position can count silent frames during inactivity,
            // or restart after the endpoint transitions. Cross-check with host time.
            let new_span = last.rate != packet.rate
                || packet.reliable && residual > (3. * duration).max(SECOND as f64 / 50.)
                || packet.discontinuity && frame_delta.is_none_or(|delta| delta < 0.);
            if new_span {
                start = if packet.reliable {
                    observed.max(last.time)
                } else {
                    last.time
                };
                self.phase_error = 0.;
            } else {
                start = last.time;
                match frame_delta {
                    Some(delta) if delta > 0. => {
                        start += delta * ticks_per_frame;
                        self.phase_error = 0.;
                    }
                    Some(delta) if delta < 0. => {
                        let overlap = (-delta) as usize;
                        if overlap >= packet.samples.len() {
                            return;
                        }
                        packet.samples.drain(..overlap);
                        packet.position = last.position;
                    }
                    _ if packet.reliable && residual.abs() < SECOND as f64 / 250. => {
                        // Slow clock changes belong in the resampler. A single
                        // timestamp wobble should barely affect the audio phase.
                        let weight = (duration / (SECOND as f64 / 2.)).min(1.);
                        self.phase_error += (residual - self.phase_error) * weight;
                    }
                    _ => {}
                }
            }
        }

        self.has_clock |= packet.reliable;
        let correction = (self.phase_error / SECOND as f64).clamp(-0.001, 0.001);
        let ticks_per_frame = ticks_per_frame * (1. + correction);
        let end = start + packet.samples.len() as f64 * ticks_per_frame;
        self.end = Some(End {
            time: end,
            rate: packet.rate,
            position: packet
                .position
                .and_then(|pos| pos.checked_add(packet.samples.len() as u64)),
        });
        while self
            .packets
            .front()
            .is_some_and(|p| p.end <= end - 2. * SECOND as f64)
            || self.packets.len() >= 512
        {
            self.packets.pop_front();
        }
        self.packets.push_back(TimedPacket {
            start,
            end,
            ticks_per_frame,
            samples: packet.samples,
        });
    }

    pub(super) fn covers(&self, end: i64) -> bool {
        self.end
            .as_ref()
            .is_some_and(|last| last.time >= end as f64)
    }

    pub(super) fn at(&mut self, time: f64) -> Option<[f32; 2]> {
        self.rendered = Some(time);
        // Keep the first future packet so intrinsic silence remains on the timeline.
        while self.packets.front().is_some_and(|p| p.end <= time) {
            self.packets.pop_front();
        }
        self.peek(time)
    }

    pub(super) fn peek(&self, time: f64) -> Option<[f32; 2]> {
        let mut packets = self.packets.iter();
        let packet = packets.find(|p| p.end > time).filter(|p| p.start <= time)?;
        let position = (time - packet.start) / packet.ticks_per_frame;
        let i = (position as usize).min(packet.samples.len() - 1);
        let a = packet.samples[i];
        let b = packet
            .samples
            .get(i + 1)
            .or_else(|| {
                packets
                    .next()
                    .filter(|next| next.start == packet.end)
                    .map(|next| &next.samples[0])
            })
            .copied()
            .unwrap_or(a);
        Some(std::array::from_fn(|ch| {
            a[ch] + (b[ch] - a[ch]) * position.fract() as f32
        }))
    }
}
