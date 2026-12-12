use super::*;
use crate::recording::effects::Click;

/// One second of identical cursor motion and two presses for both encoders.
pub(in crate::recording) struct Scene {
    pub width: u32,
    pub height: u32,
    pub highlight: bool,
    pub clicks: bool,
    pub first: Instant,
    clean: Vec<u8>,
}

impl Scene {
    pub fn cases() -> impl Iterator<Item = Self> {
        [(1920, 1080), (3840, 2160)]
            .into_iter()
            .flat_map(|(width, height)| {
                [(false, false), (true, false), (false, true), (true, true)]
                    .map(|(highlight, clicks)| (width, height, highlight, clicks))
            })
            .map(|(width, height, highlight, clicks)| Self {
                width,
                height,
                highlight,
                clicks,
                clean: [32, 32, 32, 255].repeat((width * height) as usize),
                first: Instant::now(),
            })
    }

    pub fn frame(&self, ms: u64, pixels: &mut Vec<u8>) -> (Instant, Sample) {
        let at = self.first + Duration::from_millis(ms);
        let position = |ms: u64| (400 + ms as i32 / 2, 300);
        let (x, y) = position(ms);
        pixels.clone_from(&self.clean);
        for row in y..y + 4 {
            let start = (row as usize * self.width as usize + x as usize) * 4;
            pixels[start..start + 16].fill(255);
        }
        let mut sample = Sample {
            pointer: self.highlight.then_some((x, y)),
            scale: 1.0,
            ..Default::default()
        };
        for t in [210, 260] {
            let pressed = self.first + Duration::from_millis(t);
            if self.clicks && (pressed..pressed + LIFETIME).contains(&at) {
                sample.clicks.push(Click {
                    position: position(t),
                    at: pressed,
                });
            }
        }
        (at, sample)
    }

    pub fn report(&self, format: &str, bytes: u64, elapsed: Duration) {
        eprintln!(
            "{format} {}×{} highlight={} clicks={} {bytes} B {:.1} ms",
            self.width,
            self.height,
            self.highlight,
            self.clicks,
            elapsed.as_secs_f64() * 1000.
        );
    }
}

fn sample(at: Instant) -> Sample {
    Sample {
        pointer: Some((40, 40)),
        clicks: [0, 20]
            .map(|ms| Click {
                position: (40, 40),
                at: at + Duration::from_millis(ms),
            })
            .into(),
        scale: 1.0,
    }
}

#[test]
fn overlapping_effects_use_the_same_colors_and_restore_original_channels() {
    let start = Instant::now();
    let at = start + Duration::from_millis(100);
    let sample = sample(start);
    let mut rgba = [8, 36, 67, 255].repeat(80 * 80);
    let mut bgra = [67, 36, 8, 0].repeat(80 * 80);
    let mut rgb = Overlay::new((80, 80), 80, Channels::Rgba);
    let mut bgr = Overlay::new((80, 80), 80, Channels::Bgra);
    rgb.draw(&mut rgba, &sample, at);
    bgr.draw(&mut bgra, &sample, at);
    for (a, b) in rgba.as_chunks::<4>().0.iter().zip(bgra.as_chunks::<4>().0) {
        assert_eq!(*a, [b[2], b[1], b[0], 255]);
        assert_eq!(b[3], 0);
    }
    let red = |dx: usize| rgba[(40 * 80 + 40 + dx) * 4];
    assert!(red(0) > 8 && red(0) < 120);
    assert!(red(12) > 170 && red(18) > 170);
    assert_eq!(red(15), red(0));
    rgb.restore(&mut rgba);
    bgr.restore(&mut bgra);
    assert_eq!(rgba, [8, 36, 67, 255].repeat(80 * 80));
    assert_eq!(bgra, [67, 36, 8, 0].repeat(80 * 80));
}

#[test]
fn disabled_expired_and_future_clicks_leave_no_trace() {
    let start = Instant::now();
    let clean = [15, 30, 45, 255].repeat(80 * 80);
    let mut pixels = clean.clone();
    let mut paint = Overlay::new((80, 80), 80, Channels::Rgba);
    let mut effects = sample(start + Duration::from_millis(10));
    effects.pointer = None;
    for ms in [0, 100, 200, 500] {
        paint.restore(&mut pixels);
        if ms == 200 {
            effects.clicks.clear();
        } else if ms == 500 {
            effects.clicks = sample(start).clicks;
        }
        paint.draw(&mut pixels, &effects, start + Duration::from_millis(ms));
        assert_eq!(pixels == clean, ms != 100);
        assert_eq!(paint.visible(), ms == 100);
    }
}

#[test]
fn clipping_keeps_padded_pixels_untouched_and_ignores_outside_centers() {
    let start = Instant::now();
    let mut effects = sample(start);
    effects.scale = 1.5;
    let mut paint = Overlay::new((61, 43), 62, Channels::Bgra);
    let clean = [0, 0, 0, 255].repeat(62 * 44);
    let mut pixels = clean.clone();
    for point in [
        (0, 0),
        (60, 0),
        (0, 42),
        (60, 42),
        (-1, 0),
        (61, 42),
        (0, 43),
    ] {
        effects.pointer = Some(point);
        effects.clicks[0].position = point;
        paint.draw(&mut pixels, &effects, start);
        let inside = (0..61).contains(&point.0) && (0..43).contains(&point.1);
        assert_eq!(pixels != clean, inside);
        if point == (0, 0) {
            assert_ne!(pixels[26 * 4 + 2], 0);
            assert_eq!(pixels[28 * 4 + 2], 0);
        }
        for row in pixels.as_chunks::<{ 62 * 4 }>().0 {
            assert_eq!(&row[61 * 4..], &[0, 0, 0, 255]);
        }
        assert_eq!(&pixels[43 * 62 * 4..], &clean[43 * 62 * 4..]);
        paint.restore(&mut pixels);
        assert_eq!(pixels, clean);
    }
}
