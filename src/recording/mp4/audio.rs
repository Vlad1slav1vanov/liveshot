use crate::settings::AudioSources;
use std::collections::VecDeque;

pub(super) const RATE: i64 = 48_000;
pub(super) const SECOND: i64 = 10_000_000;

pub(super) struct Packet {
    pub time: i64,
    pub rate: u32,
    pub samples: Vec<[f32; 2]>,
}

#[derive(Default)]
struct Input(VecDeque<Packet>);

impl Input {
    fn push(&mut self, packet: Packet) {
        if packet.rate == 0
            || packet.samples.is_empty()
            || self.0.back().is_some_and(|p| p.time >= packet.time)
        {
            return;
        }
        // Real-time sources can outrun an encoder. Drop old packets, never their timestamps.
        while self
            .0
            .front()
            .is_some_and(|p| p.time < packet.time - 2 * SECOND)
            || self.0.len() >= 512
        {
            self.0.pop_front();
        }
        self.0.push_back(packet);
    }

    fn at(&mut self, time: i64) -> [f32; 2] {
        while self.0.get(1).is_some_and(|next| next.time <= time) {
            self.0.pop_front();
        }
        let Some(p) = self.0.front().filter(|p| p.time <= time) else {
            return [0.; 2];
        };
        let duration = p.samples.len() as f64 * SECOND as f64 / f64::from(p.rate);
        // Follow the measured endpoint clock across adjacent packets. A real gap is silence.
        let span = self
            .0
            .get(1)
            .map(|next| (next.time - p.time) as f64)
            .filter(|&span| (span - duration).abs() <= duration * 0.02 + 20.)
            .unwrap_or(duration);
        let x = (time - p.time) as f64 * p.samples.len() as f64 / span;
        let i = x as usize;
        let Some(a) = p.samples.get(i) else {
            return [0.; 2];
        };
        let b = p.samples.get(i + 1).unwrap_or(a);
        std::array::from_fn(|ch| a[ch] + (b[ch] - a[ch]) * x.fract() as f32)
    }
}

pub(super) struct Mixer {
    sources: AudioSources,
    mic: Input,
    system: Input,
    pub written: i64,
}

impl Mixer {
    pub fn new(sources: AudioSources) -> Self {
        Self {
            sources,
            mic: Input::default(),
            system: Input::default(),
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

    pub fn render(&mut self, origin: i64, buffer: &mut [[i16; 2]]) {
        let gain = if self.sources.system && self.sources.microphone {
            0.5
        } else {
            1.
        };
        for frame in buffer {
            let time = origin + self.written * SECOND / RATE;
            let a = self.mic.at(time);
            let b = self.system.at(time);
            *frame = std::array::from_fn(|ch| ((a[ch] + b[ch]) * gain * 32767.).round() as i16);
            self.written += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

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
                            Packet {
                                time: delay + (f64::from(packet) * 100000. * drift) as i64,
                                rate,
                                samples,
                            },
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
