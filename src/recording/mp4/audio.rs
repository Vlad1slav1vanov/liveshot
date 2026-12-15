mod cleanup;
mod input;
#[cfg(test)]
mod quality_tests;

use crate::settings::{AudioMix, AudioSources};
use cleanup::Cleanup;
use input::Input;

pub(super) const RATE: i64 = 48_000;
pub(super) const SECOND: i64 = 10_000_000;

pub(super) struct Packet {
    pub time: i64,
    pub rate: u32,
    pub samples: Vec<[f32; 2]>,
    pub position: Option<u64>,
    pub reliable: bool,
    pub discontinuity: bool,
}

impl Packet {
    pub fn new(time: i64, rate: u32, samples: Vec<[f32; 2]>) -> Self {
        Self {
            time,
            rate,
            samples,
            position: None,
            reliable: true,
            discontinuity: false,
        }
    }
}

pub(super) struct Mixer {
    sources: AudioSources,
    mic: Input,
    system: Input,
    cleanup: Option<Cleanup>,
    gains: [f32; 2],
    pub written: i64,
}

impl Mixer {
    #[cfg(test)]
    pub fn new(sources: AudioSources) -> Self {
        Self::with_mix(
            sources,
            AudioMix {
                cleanup: false,
                ..Default::default()
            },
        )
    }

    pub fn with_mix(sources: AudioSources, mix: AudioMix) -> Self {
        let headroom = if sources.system && sources.microphone {
            0.5
        } else {
            1.
        };
        Self {
            sources,
            mic: Input::default(),
            system: Input::default(),
            cleanup: (sources.microphone && mix.cleanup).then(Cleanup::default),
            gains: [mix.microphone, mix.system].map(|level| f32::from(level) / 100. * headroom),
            written: 0,
        }
    }

    pub fn push(&mut self, microphone: bool, packet: Packet) {
        if microphone && self.sources.microphone {
            self.mic.push(packet);
        } else if !microphone && self.sources.system {
            self.system.push(packet);
        }
    }

    pub fn caught_up(&self, end: i64) -> bool {
        (!self.sources.microphone || self.mic.covers(end))
            && (!self.sources.system || self.system.covers(end))
    }

    pub fn render(&mut self, origin: i64, buffer: &mut [[i16; 2]]) {
        for frame in buffer {
            let time = origin as f64 + self.written as f64 * (SECOND as f64 / RATE as f64);
            let mic = self.mic.at(time);
            let a = if let Some(cleanup) = &mut self.cleanup {
                let ahead = self
                    .mic
                    .peek(time + (Cleanup::LOOKAHEAD * SECOND / RATE) as f64);
                cleanup.process(mic, ahead.unwrap_or_default())
            } else {
                mic.unwrap_or_default()
            };
            let b = self.system.at(time).unwrap_or_default();
            *frame = std::array::from_fn(|ch| {
                let mixed = a[ch] * self.gains[0] + b[ch] * self.gains[1];
                (mixed.clamp(-1., 1.) * 32767.).round() as i16
            });
            self.written += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    #[test]
    fn continuous_tone_survives_wandering_and_repeated_timestamps() {
        use super::super::audio_probe::{tone_packet, tone_stats};
        for positioned in [false, true] {
            for jitter in [-32, 0, 32, -480] {
                let mut mixer = Mixer::new(AudioSources {
                    system: true,
                    microphone: false,
                });
                let mut output = vec![[0; 2]; RATE as usize * 10];
                for batch in 0..100 {
                    for i in batch * 10..(batch + 1) * 10 {
                        let mut packet = tone_packet(i, jitter);
                        packet.position = positioned.then_some(i as u64 * 480);
                        mixer.push(false, packet);
                    }
                    // Retain a packet of look-ahead for interpolation.
                    let end = if batch == 99 {
                        output.len()
                    } else {
                        (batch as usize + 1) * 4800 - 480
                    };
                    let start = mixer.written as usize;
                    mixer.render(0, &mut output[start..end]);
                }
                let stats = tone_stats(output.iter().map(|s| f64::from(s[0])));
                assert!(
                    stats.dips.is_empty() && stats.highest_db < 1.,
                    "{positioned} {jitter} {}",
                    stats.lowest_db
                );
                assert!(output.windows(2).all(|p| p[0][0].abs_diff(p[1][0]) < 1800));
            }
        }
    }

    #[test]
    fn independent_clocks_stay_aligned_for_ten_minutes() {
        for (rate, drift, delay) in [(44_100, 1.0002, 0.05), (48_000, 0.9998, 0.3)] {
            let count = rate / 100;
            let mut input = Input::default();
            let measure = [1., 599.];
            let anchors =
                measure.map(|seconds| ((seconds - delay) / drift * f64::from(rate)) as u64);
            let mut observed = [None; 2];
            for index in 0..60_000 {
                let position = (index * count) as u64;
                let seconds = delay + f64::from(index) / 100. * drift;
                let mut data = vec![[0.; 2]; count as usize];
                for anchor in anchors {
                    if (position..position + u64::from(count)).contains(&anchor) {
                        data[(anchor - position) as usize..].fill([1.; 2]);
                    }
                }
                let mut packet = Packet::new((seconds * SECOND as f64) as i64, rate, data);
                packet.position = Some(position);
                input.push(packet);
                for (i, &time) in measure.iter().enumerate() {
                    if (time - 0.15..time + 0.15).contains(&seconds) && observed[i].is_none() {
                        observed[i] = (0..480).find_map(|frame| {
                            let t = seconds + f64::from(frame) / RATE as f64;
                            (input.at(t * SECOND as f64)?.first().copied()? > 0.5).then_some(t)
                        });
                    }
                }
            }
            for (at, expected) in observed.into_iter().zip(measure) {
                assert!((at.unwrap() - expected).abs() <= 0.1);
            }
        }
    }

    #[test]
    fn position_distinguishes_overlaps_gaps_and_clock_resets() {
        let mut input = Input::default();
        for (position, time_ms, reliable, discontinuity, value) in [
            (0, 0, false, false, 1.),
            (450, 10, true, false, 2.),
            (3360, 70, true, true, 3.),
            (0, 2080, true, true, 4.),
        ] {
            // Consume aged packets before adding two seconds of future data.
            if position == 0 && discontinuity {
                assert_eq!(input.at(9.5 * 10_000.), Some([1.; 2]));
                assert_eq!(input.at(11. * 10_000.), Some([2.; 2]));
                assert_eq!(input.at(65. * 10_000.), None);
                assert_eq!(input.at(71. * 10_000.), Some([3.; 2]));
                assert_eq!(input.at(1000. * 10_000.), None);
            }
            let mut packet = Packet::new(time_ms * 10_000, RATE as u32, vec![[value; 2]; 480]);
            packet.position = Some(position);
            packet.reliable = reliable;
            packet.discontinuity = discontinuity;
            input.push(packet);
        }
        assert_eq!(input.at(2081. * 10_000.), Some([4.; 2]));
    }

    #[test]
    fn separate_clocks_resample_and_mix_only_selected_tones() {
        for microphone in [false, true] {
            for system in [false, true] {
                let mut mix = Mixer::new(AudioSources { microphone, system });
                for (mic, rate, delay, frequency, drift) in [
                    (true, 44_100, 0, 1000., 1.0002),
                    (false, 32_000, SECOND / 10, 500., 0.9998),
                ] {
                    for packet in 0..40 {
                        if (20..25).contains(&packet) {
                            continue;
                        }
                        let n = rate / 100;
                        let samples = (0..n)
                            .map(|i| {
                                let s = (TAU * frequency * f64::from(packet * n + i)
                                    / f64::from(rate))
                                .sin() as f32;
                                [s, s]
                            })
                            .collect();
                        mix.push(
                            mic,
                            Packet::new(
                                delay + (f64::from(packet) * 100000. * drift) as i64,
                                rate,
                                samples,
                            ),
                        );
                    }
                }
                let mut samples = vec![[0; 2]; 24_000];
                mix.render(0, &mut samples);
                let amplitude = |start: usize, frequency: f64| {
                    let part = &samples[start..start + 960];
                    let (a, b) = part.iter().enumerate().fold((0., 0.), |(a, b), (i, s)| {
                        let phase = i as f64 * TAU * frequency / RATE as f64;
                        (
                            a + f64::from(s[0]) * phase.cos(),
                            b + f64::from(s[0]) * phase.sin(),
                        )
                    });
                    a.hypot(b) / 960.
                };
                assert_eq!(amplitude(960, 1000.) > 4000., microphone);
                assert!(amplitude(960, 500.) < 100.);
                assert_eq!(amplitude(7200, 500.) > 4000., system);
                assert_eq!(amplitude(7200, 1000.) > 4000., microphone);
                assert!(amplitude(10_300, 1000.) < 100.);
                assert!(samples.iter().all(|s| s[0] == s[1]));
            }
        }
    }
}
