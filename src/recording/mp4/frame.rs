use anyhow::{Result, ensure};
use tiny_skia::{IntRect, IntSize};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Rotation {
    Upright,
    #[cfg(any(windows, test))]
    Right,
    #[cfg(any(windows, test))]
    Inverted,
    #[cfg(any(windows, test))]
    Left,
}

pub(super) struct Frame {
    pub rect: IntRect,
    pub size: IntSize,
    pub pixels: Vec<u8>,
}

impl Frame {
    pub fn new(display: IntSize, selection: Option<IntRect>) -> Result<Self> {
        let screen = display.to_int_rect(0, 0);
        let rect = selection.unwrap_or(screen);
        ensure!(
            screen.contains(&rect),
            "Область записи выходит за границы монитора"
        );
        let size = IntSize::from_wh(
            rect.width().next_multiple_of(2),
            rect.height().next_multiple_of(2),
        )
        .ok_or_else(|| anyhow::anyhow!("Недопустимый размер видео"))?;
        let bytes = (size.width() as usize)
            .checked_mul(size.height() as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| anyhow::anyhow!("Размер кадра слишком велик"))?;
        Ok(Self {
            rect,
            size,
            pixels: vec![0; bytes],
        })
    }

    // DXGI returns the surface in its unrotated coordinate system.
    #[cfg(any(windows, test))]
    pub fn surface_rect(&self, display: IntSize, rotation: Rotation) -> IntRect {
        let r = self.rect;
        let (w, h) = (display.width() as i32, display.height() as i32);
        match rotation {
            Rotation::Upright => r,
            Rotation::Right => {
                IntRect::from_xywh(r.y(), w - r.right(), r.height(), r.width()).unwrap()
            }
            Rotation::Inverted => {
                IntRect::from_xywh(w - r.right(), h - r.bottom(), r.width(), r.height()).unwrap()
            }
            Rotation::Left => {
                IntRect::from_xywh(h - r.bottom(), r.x(), r.height(), r.width()).unwrap()
            }
        }
    }

    pub fn copy_region(&mut self, input: &[u8], stride: usize, rotation: Rotation) -> Result<()> {
        let (w, h) = (self.rect.width() as usize, self.rect.height() as usize);
        let (cols, rows) = match rotation {
            #[cfg(any(windows, test))]
            Rotation::Right | Rotation::Left => (h, w),
            _ => (w, h),
        };
        ensure!(
            stride >= cols * 4 && input.len() >= (rows - 1) * stride + cols * 4,
            "Неполный кадр дисплея"
        );
        for (y, row) in self
            .pixels
            .chunks_exact_mut(self.size.width() as usize * 4)
            .take(h)
            .enumerate()
        {
            if rotation == Rotation::Upright {
                row[..w * 4].copy_from_slice(&input[y * stride..y * stride + w * 4]);
            } else {
                for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().take(w).enumerate() {
                    let (sx, sy) = match rotation {
                        Rotation::Upright => (x, y),
                        #[cfg(any(windows, test))]
                        Rotation::Right => (y, w - 1 - x),
                        #[cfg(any(windows, test))]
                        Rotation::Inverted => (w - 1 - x, h - 1 - y),
                        #[cfg(any(windows, test))]
                        Rotation::Left => (h - 1 - y, x),
                    };
                    let pos = sy * stride + sx * 4;
                    pixel.copy_from_slice(&input[pos..pos + 4]);
                }
            }
        }
        self.pad_edges();
        Ok(())
    }

    pub fn pad_edges(&mut self) {
        let stride = self.size.width() as usize * 4;
        let w = self.rect.width() as usize * 4;
        let h = self.rect.height() as usize;
        if w != stride {
            for row in self.pixels.chunks_exact_mut(stride).take(h) {
                row.copy_within(w - 4..w, w);
            }
        }
        if h != self.size.height() as usize {
            self.pixels
                .copy_within((h - 1) * stride..h * stride, h * stride);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotated_physical_crop_keeps_all_four_edges_and_only_pads_from_inside() {
        let display = IntSize::from_wh(900, 620).unwrap();
        // Source pixels are already physical: a 100-point offset at 150% on a left display.
        let left = (-1920 + (100.0_f32 * 1.5) as i32) - (-1920);
        for (w, h) in [(600, 400), (601, 401)] {
            let rect = IntRect::from_xywh(left, 80, w, h).unwrap();
            for rotation in [
                Rotation::Upright,
                Rotation::Right,
                Rotation::Inverted,
                Rotation::Left,
            ] {
                let mut out = Frame::new(display, Some(rect)).unwrap();
                let region = out.surface_rect(display, rotation);
                let pitch = region.width() as usize * 4 + 8;
                let mut source = vec![0xc7; pitch * region.height() as usize];
                let markers = [(0, 0, 1), (w - 1, 0, 2), (0, h - 1, 3), (w - 1, h - 1, 4)];
                for (x, y, value) in markers {
                    let (x, y) = (x + rect.left() as u32, y + rect.top() as u32);
                    let (sx, sy) = match rotation {
                        Rotation::Upright => (x, y),
                        Rotation::Right => (y, display.width() - 1 - x),
                        Rotation::Inverted => (display.width() - 1 - x, display.height() - 1 - y),
                        Rotation::Left => (display.height() - 1 - y, x),
                    };
                    let pos = (sy - region.y() as u32) as usize * pitch
                        + (sx - region.x() as u32) as usize * 4;
                    source[pos..pos + 4].fill(value);
                }
                out.copy_region(&source, pitch, rotation).unwrap();
                for (x, y, value) in markers {
                    assert_eq!(out.pixels[((y * out.size.width() + x) * 4) as usize], value);
                }
                assert_eq!(*out.pixels.last().unwrap(), 4);
                assert_eq!(out.size.width(), w.next_multiple_of(2));
                assert_eq!(out.size.height(), h.next_multiple_of(2));
            }
        }
    }
}
