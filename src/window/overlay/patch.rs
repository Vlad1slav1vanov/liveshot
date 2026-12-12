use super::fill_rect;
use tiny_skia::{Color, IntRect, Pixmap, PixmapMut, Rect};

pub(super) struct Patch<'a> {
    pub(super) pixels: PixmapMut<'a>,
    pub(super) bounds: IntRect,
}

pub(super) fn fill_bounds(rect: Rect, clip: IntRect) -> Option<IntRect> {
    rect.round()?.intersect(&clip)
}

impl Patch<'_> {
    pub(super) fn icon(&mut self, icon: &Pixmap, at: (i32, i32)) {
        let Some(region) = IntRect::from_xywh(at.0, at.1, icon.width(), icon.height())
            .and_then(|bounds| bounds.intersect(&self.bounds))
        else {
            return;
        };
        let stride = self.pixels.width() as usize;
        for y in region.top()..region.bottom() {
            for x in region.left()..region.right() {
                let source =
                    4 * ((y - at.1) as usize * icon.width() as usize + (x - at.0) as usize);
                let target = 4
                    * ((y - self.bounds.top()) as usize * stride
                        + (x - self.bounds.left()) as usize);
                let source = &icon.data()[source..source + 4];
                let remaining = 255 - u16::from(source[3]);
                for (target, source) in self.pixels.data_mut()[target..target + 4]
                    .iter_mut()
                    .zip(source)
                {
                    *target =
                        (u16::from(*source) + (u16::from(*target) * remaining + 127) / 255) as u8;
                }
            }
        }
    }

    pub(super) fn intersects(&self, rect: Rect) -> bool {
        rect.intersect(&self.bounds.to_rect()).is_some()
    }

    pub(super) fn fill(&mut self, rect: Option<Rect>, color: Color) {
        if let Some(local) = self.local_bounds(rect) {
            fill_rect(&mut self.pixels, local.to_rect(), color);
        }
    }

    pub(super) fn rounded_rect(&mut self, rect: Rect, radius: f32, color: Color) {
        let Some(bounds) = rect.round() else { return };
        let Some(region) = bounds.intersect(&self.bounds) else {
            return;
        };
        let radius = radius.min(bounds.width().min(bounds.height()) as f32 / 2.);
        let stride = self.pixels.width() as usize * 4;
        let pixels = self.pixels.data_mut();
        let [red, green, blue] =
            [color.red(), color.green(), color.blue()].map(|v| (v * 255.).round() as u16);
        let edge = |position: i32, start: i32, end: i32| {
            (radius - (position - start).min(end - 1 - position) as f32 - 0.5).max(0.)
        };
        // Evaluate corner coverage in window coordinates so cropping to a patch
        // does not change subpixel coverage or leave a seam at the crop boundary.
        for y in region.top()..region.bottom() {
            let start = (y - self.bounds.top()) as usize * stride
                + (region.left() - self.bounds.left()) as usize * 4;
            let end = start + region.width() as usize * 4;
            let dy = edge(y, bounds.top(), bounds.bottom());
            for (offset, pixel) in pixels[start..end]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .enumerate()
            {
                let dx = edge(region.left() + offset as i32, bounds.left(), bounds.right());
                let coverage = if dx == 0. || dy == 0. {
                    255
                } else {
                    ((radius + 0.5 - dx.hypot(dy)).clamp(0., 1.) * 255.).round() as u16
                };
                let alpha = ((color.alpha() * 255.).round() as u16 * coverage + 127) / 255;
                if alpha == 255 {
                    *pixel = [red as u8, green as u8, blue as u8, 255];
                    continue;
                }
                for (value, input) in pixel.iter_mut().zip([red, green, blue, 255]) {
                    *value =
                        ((input * alpha + u16::from(*value) * (255 - alpha) + 127) / 255) as u8;
                }
            }
        }
    }

    pub(super) fn dashes(&mut self, rect: Rect, horizontal: bool, segment: i32) {
        let Some(border) = rect.round() else { return };
        let Some(region) = border.intersect(&self.bounds) else {
            return;
        };
        let stride = self.pixels.width() as usize * 4;
        let pixels = self.pixels.data_mut();
        for y in region.top()..region.bottom() {
            if !horizontal && (y - border.top()) / segment % 2 != 0 {
                continue;
            }
            let start = (y - self.bounds.top()) as usize * stride
                + (region.left() - self.bounds.left()) as usize * 4;
            let end = start + region.width() as usize * 4;
            for (i, pixel) in pixels[start..end]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .enumerate()
            {
                if !horizontal || (region.left() + i as i32 - border.left()) / segment % 2 == 0 {
                    *pixel = [255; 4];
                }
            }
        }
    }

    pub(super) fn gradient(&mut self, rect: Rect, color: impl Fn(f32, f32) -> [u8; 3]) {
        let Some(bounds) = rect.round() else { return };
        let Some(region) = bounds.intersect(&self.bounds) else {
            return;
        };
        let stride = self.pixels.width() as usize * 4;
        let pixels = self.pixels.data_mut();
        let width = bounds.width().saturating_sub(1).max(1) as f32;
        let height = bounds.height().saturating_sub(1).max(1) as f32;
        for y in region.top()..region.bottom() {
            let start = (y - self.bounds.top()) as usize * stride
                + (region.left() - self.bounds.left()) as usize * 4;
            let end = start + region.width() as usize * 4;
            let fy = (y - bounds.top()) as f32 / height;
            for (i, pixel) in pixels[start..end]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .enumerate()
            {
                let fx = (region.left() + i as i32 - bounds.left()) as f32 / width;
                let [r, g, b] = color(fx, fy);
                *pixel = [r, g, b, 255];
            }
        }
    }

    pub(super) fn shade(&mut self, rect: Option<Rect>) {
        let Some(rect) = self.local_bounds(rect) else {
            return;
        };
        let stride = self.pixels.width() as usize * 4;
        let offset = rect.left() as usize * 4;
        let width_bytes = rect.width() as usize * 4;
        let pixels = self.pixels.data_mut();
        for y in rect.top() as usize..rect.bottom() as usize {
            let start = y * stride + offset;
            shade_pixels(&mut pixels[start..start + width_bytes]);
        }
    }

    pub(super) fn restore(&mut self, rect: Rect, source: &Pixmap) {
        if let Some(region) = rect.round() {
            self.copy_from(region, source, (0, 0));
        }
    }

    fn copy_from(&mut self, region: IntRect, source: &Pixmap, origin: (i32, i32)) {
        let Some(region) = region.intersect(&self.bounds) else {
            return;
        };
        let stride = self.pixels.width() as usize * 4;
        let source_stride = source.width() as usize * 4;
        let width_bytes = region.width() as usize * 4;
        let dst = (region.top() - self.bounds.top()) as usize * stride
            + (region.left() - self.bounds.left()) as usize * 4;
        let src = (region.top() - origin.1) as usize * source_stride
            + (region.left() - origin.0) as usize * 4;
        let target = self.pixels.data_mut();
        let source = source.data();
        for row in 0..region.height() as usize {
            let start = dst + row * stride;
            let origin = src + row * source_stride;
            target[start..start + width_bytes]
                .copy_from_slice(&source[origin..origin + width_bytes]);
        }
    }

    pub(super) fn local_bounds(&self, rect: Option<Rect>) -> Option<IntRect> {
        // Match the full-size non-antialiased rectangle before clipping to a patch.
        fill_bounds(rect?, self.bounds)?.translate(-self.bounds.left(), -self.bounds.top())
    }
}

pub(super) fn shade_pixels(bytes: &mut [u8]) {
    // The selection tint is premultiplied RGBA [6, 8, 11, 128]. Keep the
    // same integer source-over rounding as the tiny-skia solid fill.
    let remaining = |channel: u8| ((u16::from(channel) * 127 + 255) >> 8) as u8;
    for [r, g, b, a] in bytes.as_chunks_mut::<4>().0 {
        *r = 6 + remaining(*r);
        *g = 8 + remaining(*g);
        *b = 11 + remaining(*b);
        *a = 128 + remaining(*a);
    }
}
