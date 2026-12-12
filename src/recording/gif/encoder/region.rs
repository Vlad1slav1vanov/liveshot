use gif::Frame;

/// A full 256-entry palette can be the result of quantization. Only reuse
/// pixels when the local palette is known to represent every color exactly.
pub(super) fn lossless(frame: &Frame<'_>) -> bool {
    frame.transparent.is_none() && frame.palette.as_ref().is_some_and(|p| p.len() < 3 * 256)
}

pub(super) struct Region {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
}

impl Region {
    pub(super) fn changed(previous: &[u8], next: &[u8], width: u16) -> Option<Self> {
        let stride = usize::from(width) * 4;
        let mut rows = previous.chunks_exact(stride).zip(next.chunks_exact(stride));
        let y = rows.clone().position(|(a, b)| a != b)?;
        let bottom = rows.rposition(|(a, b)| a != b)? + 1;
        let height = bottom - y;
        // A small cursor changes few rows. Avoid scanning the whole screen on
        // scrolling and cap the working copy even on very large displays.
        let limit = (previous.len() / 16).min(32 * 1024);
        if height >= previous.len() / stride / 2 {
            return None;
        }
        let mut x = usize::from(width);
        let mut right = 0;
        for i in y..bottom {
            let row = i * stride..(i + 1) * stride;
            let a = &previous[row.clone()];
            let b = &next[row];
            if a == b {
                continue;
            }
            let mut pixels = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0);
            x = x.min(pixels.clone().position(|(a, b)| a != b)?);
            right = right.max(pixels.rposition(|(a, b)| a != b)? + 1);
            if (right - x) * height >= limit {
                return None;
            }
        }
        Some(Self {
            x,
            y,
            width: right - x,
            height,
        })
    }

    pub(super) fn frame(&self, image: &[u8], width: u16) -> Option<Frame<'static>> {
        let mut bytes = Vec::with_capacity(self.width * self.height * 4);
        for row in image
            .chunks_exact(usize::from(width) * 4)
            .skip(self.y)
            .take(self.height)
        {
            bytes.extend_from_slice(&row[self.x * 4..(self.x + self.width) * 4]);
        }
        let mut frame =
            Frame::from_rgba_speed(self.width as u16, self.height as u16, &mut bytes, 30);
        frame.left = self.x as u16;
        frame.top = self.y as u16;
        lossless(&frame).then_some(frame)
    }
}
