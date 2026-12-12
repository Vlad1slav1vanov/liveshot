//! Cursor effects are composited onto the cropped recording, never onto a window.
use super::effects::{LIFETIME, Sample};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub(super) enum Channels {
    Rgba,
    Bgra,
}

/// Retain just the covered spans of the unmodified picture. A stationary
/// desktop may not deliver another frame while a ring is fading.
pub(super) struct Overlay {
    width: u32,
    height: u32,
    stride: usize,
    channels: Channels,
    highlight: Option<(i32, i32)>,
    rings: bool,
    spans: Vec<(usize, usize)>,
    original: Vec<u8>,
}

impl Overlay {
    pub(super) fn new((width, height): (u32, u32), stride: u32, channels: Channels) -> Self {
        Self {
            width,
            height,
            stride: stride as usize * 4,
            channels,
            highlight: None,
            rings: false,
            spans: Vec::new(),
            original: Vec::new(),
        }
    }

    pub(super) fn visible(&self) -> bool {
        !self.spans.is_empty()
    }

    pub(super) fn changes(&self, sample: &Sample) -> bool {
        self.rings || !sample.clicks.is_empty() || self.highlight != sample.pointer
    }

    pub(super) fn restore(&mut self, pixels: &mut [u8]) {
        // A click can overlap the highlight or another click. Undo in reverse.
        for (start, len) in self.spans.drain(..).rev() {
            let offset = self.original.len() - len;
            pixels[start..start + len].copy_from_slice(&self.original[offset..]);
            self.original.truncate(offset);
        }
    }

    pub(super) fn draw(&mut self, pixels: &mut [u8], sample: &Sample, at: Instant) {
        self.spans.clear();
        self.original.clear();
        self.highlight = sample.pointer;
        self.rings = !sample.clicks.is_empty();
        let scale = sample.scale;
        if let Some(position) = sample.pointer {
            let radius = 18.0 * scale;
            self.circle(pixels, position, radius, |distance| {
                ([255, 221, 24], coverage(radius - distance) * 0.34)
            });
        }

        for (i, click) in sample.clicks.iter().enumerate() {
            let Some(age) = at.checked_duration_since(click.at) else {
                continue;
            };
            if age >= LIFETIME {
                continue;
            }
            let progress = age.as_secs_f32() / LIFETIME.as_secs_f32();
            // Separate concentric rings even for two presses between GIF
            // samples. The newer ring always starts at its natural radius.
            let close = sample.clicks[i + 1..]
                .iter()
                .filter(|next| {
                    next.at <= at
                        && next.at.saturating_duration_since(click.at) < Duration::from_millis(110)
                        && click.position.0.abs_diff(next.position.0) as f32 <= 2.0 * scale
                        && click.position.1.abs_diff(next.position.1) as f32 <= 2.0 * scale
                })
                .count();
            let radius = (8.0 + 18.0 * progress + 5.0 * close as f32).min(26.0) * scale;
            self.circle(pixels, click.position, radius + 2.0 * scale, |distance| {
                let offset = (distance - radius).abs();
                let color = if offset < 1.25 * scale {
                    [255, 100, 34]
                } else {
                    [56, 23, 12]
                };
                (color, coverage(2.0 * scale - offset) * (1.0 - progress))
            });
        }
    }

    fn circle(
        &mut self,
        pixels: &mut [u8],
        (x, y): (i32, i32),
        radius: f32,
        brush: impl Fn(f32) -> ([u8; 3], f32),
    ) {
        if x < 0 || y < 0 || x as u32 >= self.width || y as u32 >= self.height {
            return;
        }
        let extent = radius.ceil() as i32;
        let left = (x - extent).max(0);
        let right = (x + extent + 1).min(self.width as i32);
        for row in (y - extent).max(0)..(y + extent + 1).min(self.height as i32) {
            let start = row as usize * self.stride + left as usize * 4;
            let len = (right - left) as usize * 4;
            let span = &mut pixels[start..start + len];
            self.spans.push((start, len));
            self.original.extend_from_slice(span);
            let dy = (row - y) as f32;
            for (col, pixel) in (left..right).zip(span.as_chunks_mut::<4>().0) {
                let dx = (col - x) as f32;
                let (mut color, alpha) = brush((dx * dx + dy * dy).sqrt());
                if alpha <= 0.0 {
                    continue;
                }
                if matches!(self.channels, Channels::Bgra) {
                    color.swap(0, 2);
                }
                for (channel, target) in pixel.iter_mut().zip(color) {
                    let old = f32::from(*channel);
                    *channel = (old + alpha * (f32::from(target) - old)).round() as u8;
                }
            }
        }
    }
}

fn coverage(distance_inside: f32) -> f32 {
    (distance_inside + 0.5).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests;
#[cfg(test)]
pub(super) use tests::Scene;
