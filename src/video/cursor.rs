use super::frame::Frame;
use anyhow::{Result, ensure};

#[derive(Clone, Copy)]
pub(super) enum Shape {
    Mono,
    Color,
    Masked,
}

pub(super) struct Cursor {
    pub shape: Shape,
    pub width: usize,
    pub height: usize,
    pub pitch: usize,
    pub data: Vec<u8>,
}

impl Cursor {
    pub fn draw(&self, frame: &mut Frame, (x, y): (i32, i32)) -> Result<()> {
        let mono = matches!(self.shape, Shape::Mono);
        let height = if mono { self.height / 2 } else { self.height };
        let row = if mono {
            self.width.div_ceil(8)
        } else {
            self.width * 4
        };
        ensure!(
            self.pitch >= row
                && self
                    .pitch
                    .checked_mul(self.height)
                    .is_some_and(|len| len <= self.data.len()),
            "Некорректная форма курсора DXGI"
        );
        let (x, y) = (
            i64::from(x) - i64::from(frame.rect.x()),
            i64::from(y) - i64::from(frame.rect.y()),
        );
        for dy in y.max(0)..(y + height as i64).min(i64::from(frame.rect.height())) {
            for dx in x.max(0)..(x + self.width as i64).min(i64::from(frame.rect.width())) {
                let (sx, sy) = ((dx - x) as usize, (dy - y) as usize);
                let out = (dy as usize * frame.size.width() as usize + dx as usize) * 4;
                let dst = &mut frame.pixels[out..out + 3];
                if mono {
                    let i = sy * self.pitch + sx / 8;
                    let bit = 0x80 >> (sx % 8);
                    let and = if self.data[i] & bit != 0 { 255 } else { 0 };
                    let xor = if self.data[i + height * self.pitch] & bit != 0 {
                        255
                    } else {
                        0
                    };
                    for d in dst {
                        *d = (*d & and) ^ xor;
                    }
                } else {
                    let i = sy * self.pitch + sx * 4;
                    let alpha = u32::from(self.data[i + 3]);
                    for (dst, src) in dst.iter_mut().zip(&self.data[i..i + 3]) {
                        *dst = match self.shape {
                            Shape::Masked if alpha != 0 => *dst ^ src,
                            Shape::Masked => *src,
                            Shape::Color => {
                                ((u32::from(*src) * alpha + u32::from(*dst) * (255 - alpha) + 127)
                                    / 255) as u8
                            }
                            Shape::Mono => unreachable!(),
                        };
                    }
                }
            }
        }
        frame.pad_edges();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_skia::{IntRect, IntSize};
    #[test]
    fn pointer_only_updates_clip_masks_restore_background_and_pad_edges() {
        let mut frame = Frame::new(
            IntSize::from_wh(100, 100).unwrap(),
            IntRect::from_xywh(10, 12, 3, 3),
        )
        .unwrap();
        let pos = ((2 * frame.size.width() + 2) * 4) as usize;
        for (shape, data, pitch, height, expected) in [
            (Shape::Color, vec![200, 0, 0, 255, 1, 1, 1, 255], 8, 1, 200),
            (Shape::Masked, vec![255, 0, 0, 255, 1, 1, 1, 0], 8, 1, 215),
            (Shape::Mono, vec![0xff, 0x80], 1, 2, 215),
        ] {
            let cursor = Cursor {
                shape,
                width: 2,
                height,
                pitch,
                data,
            };
            frame.pixels.fill(40);
            cursor.draw(&mut frame, (12, 14)).unwrap();
            assert_eq!(frame.pixels[pos], expected);
            assert_eq!(frame.pixels[pos + 4], expected);
            frame.pixels.fill(40);
            cursor.draw(&mut frame, (13, 15)).unwrap();
            assert!(frame.pixels.iter().all(|&b| b == 40));
        }
    }
}
