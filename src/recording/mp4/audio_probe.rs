use super::audio::{Packet, RATE, SECOND};
use std::f64::consts::TAU;

pub(super) fn tone_packet(index: i64, jitter: i64) -> Packet {
    let count = RATE / 100;
    let start = index * count;
    Packet::new(
        (start + if index % 12 == 11 { jitter } else { 0 }) * SECOND / RATE,
        RATE as u32,
        (start..start + count)
            .map(|frame| {
                let sample = (TAU * frame as f64 / 48.).sin() as f32 * 0.4;
                [sample, -sample]
            })
            .collect(),
    )
}

/// For a 1 kHz control signal, a 24-frame window at 48 kHz spans half a cycle.
pub(super) struct ToneStats {
    pub median: f64,
    pub lowest_db: f64,
    pub highest_db: f64,
    pub dips: Vec<usize>,
}

pub(super) fn tone_stats(samples: impl IntoIterator<Item = f64>) -> ToneStats {
    let mut squares = [0.; 24];
    let mut sum = 0.;
    let mut powers = Vec::new();
    for (i, sample) in samples.into_iter().enumerate() {
        let slot = &mut squares[i % 24];
        sum -= *slot;
        *slot = sample * sample;
        sum += *slot;
        if i >= 23 {
            powers.push((sum / 24.).max(0.));
        }
    }
    assert!(!powers.is_empty());
    let mut sorted = powers.clone();
    sorted.sort_unstable_by(f64::total_cmp);
    let median = sorted[sorted.len() / 2];
    let db = |power: f64| 10. * (power / median.max(f64::EPSILON)).max(1e-12).log10();
    let mut dips = Vec::new();
    let mut dipping = false;
    for (frame, power) in powers.into_iter().enumerate() {
        let below = db(power) < -3.;
        if below && !dipping {
            dips.push(frame);
        }
        dipping = below;
    }
    ToneStats {
        median,
        lowest_db: db(sorted[0]),
        highest_db: db(sorted[sorted.len() - 1]),
        dips,
    }
}
