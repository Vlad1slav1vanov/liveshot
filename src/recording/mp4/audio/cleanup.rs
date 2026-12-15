use super::RATE;

#[derive(Default)]
struct HighPass {
    z1: f32,
    z2: f32,
}

impl HighPass {
    fn process(&mut self, input: f32) -> f32 {
        // Second-order Butterworth high-pass at 80 Hz, sampled at 48 kHz.
        let output = 0.992_622_55 * input + self.z1;
        self.z1 = -1.985_245_1 * input + 1.985_190_6 * output + self.z2;
        self.z2 = 0.992_622_55 * input - 0.985_299_66 * output;
        output
    }
}

pub(super) struct Cleanup {
    filter: [HighPass; 2],
    detector: [HighPass; 2],
    level: f32,
    floor: f32,
    gain: f32,
    hold: usize,
    active: bool,
}

impl Default for Cleanup {
    fn default() -> Self {
        Self {
            filter: Default::default(),
            detector: Default::default(),
            level: 0.,
            floor: 0.0025,
            gain: 1.,
            hold: 0,
            active: false,
        }
    }
}

impl Cleanup {
    pub(super) const LOOKAHEAD: i64 = RATE / 100;

    pub(super) fn process(&mut self, frame: Option<[f32; 2]>, ahead: [f32; 2]) -> [f32; 2] {
        let Some(frame) = frame else {
            if self.active {
                *self = Self::default();
            }
            return [0.; 2];
        };
        if !self.active {
            self.active = true;
            self.gain = 1.;
        }
        let a = self.detector[0].process(ahead[0]);
        let b = self.detector[1].process(ahead[1]);
        // Use the louder channel for both gains so stereo balance stays stable.
        self.level += 0.002 * (a.abs().max(b.abs()) - self.level);
        let threshold = (2.5 * self.floor).clamp(0.003, 0.012);
        if self.level >= threshold {
            self.hold = RATE as usize / 10;
        } else {
            self.hold = self.hold.saturating_sub(1);
            if self.hold == 0 {
                self.floor += 0.00004 * (self.level - self.floor);
            }
        }
        // A soft knee and a 12 dB attenuation floor avoid chopping off pauses.
        let target = if self.hold > 0 {
            1.
        } else {
            let openness = (self.level / threshold).clamp(0., 1.);
            0.25 + 0.75 * openness.powi(3)
        };
        let speed = if target > self.gain { 0.02 } else { 0.00042 };
        self.gain += speed * (target - self.gain);
        std::array::from_fn(|ch| self.filter[ch].process(frame[ch]) * self.gain)
    }
}
