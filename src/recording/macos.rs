use super::Session;
use crate::{
    app::Event,
    model::{Capture, Display},
    settings::AudioSources,
    video::DisplayStream,
};
use anyhow::{Context, Result, ensure};
use std::path::PathBuf;
use tiny_skia::{IntRect, IntSize};
use winit::event_loop::EventLoopProxy;

impl Session {
    pub(crate) fn spawn(
        id: u64,
        region: Region,
        show_cursor: bool,
        directory: Option<PathBuf>,
        proxy: EventLoopProxy<Event>,
    ) -> Result<Self> {
        Self::spawn_with_source(id, region.size(), directory, proxy, move || {
            region.open(show_cursor)
        })
    }
}

pub(crate) struct Region {
    display: u32,
    display_size: IntSize,
    rect: IntRect,
}

impl Region {
    pub(crate) fn new(frame: &Capture, rect: IntRect) -> Result<Self> {
        let Some(Display::Mac(display)) = frame.display else {
            anyhow::bail!("Исходный монитор записи недоступен");
        };
        let display_size = IntSize::from_wh(frame.pixels.width(), frame.pixels.height())
            .context("Недопустимый размер дисплея")?;
        ensure!(
            display_size.to_int_rect(0, 0).contains(&rect),
            "Область записи выходит за границы монитора"
        );
        Ok(Self {
            display,
            display_size,
            rect,
        })
    }

    fn size(&self) -> (u32, u32) {
        (self.rect.width(), self.rect.height())
    }

    fn open(self, show_cursor: bool) -> Result<impl FnMut(&mut Vec<u8>) -> Result<bool>> {
        let mut stream = DisplayStream::open(
            self.display,
            Some(self.display_size),
            show_cursor,
            AudioSources {
                microphone: false,
                system: false,
            },
        )?;
        Ok(move |rgba: &mut Vec<u8>| {
            stream.poll_screen(|bgra, stride| copy_rgba_region(self.rect, bgra, stride, rgba))
        })
    }
}

fn copy_rgba_region(rect: IntRect, bgra: &[u8], stride: usize, rgba: &mut Vec<u8>) {
    let start = rect.x() as usize * 4;
    let row_bytes = rect.width() as usize * 4;
    rgba.resize(row_bytes * rect.height() as usize, 0);

    let rows = bgra.chunks_exact(stride).skip(rect.y() as usize);
    for (input, output) in rows.zip(rgba.chunks_exact_mut(row_bytes)) {
        let pixels = &input[start..start + row_bytes];
        for (&[blue, green, red, _], rgba) in pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(output.as_chunks_mut::<4>().0)
        {
            *rgba = [red, green, blue, 255];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::gif::GifEncoder;
    use std::time::Duration;

    #[test]
    fn odd_region_encodes_exact_edges_and_colors_from_padded_bgra_rows() {
        let width = 605;
        let height = 404;
        let stride = width * 4 + 16;
        let rect = IntRect::from_xywh(2, 1, 601, 401).unwrap();
        let mut bgra = vec![0; stride * height];
        for (y, row) in bgra.chunks_exact_mut(stride).enumerate() {
            for (x, pixel) in row[..width * 4]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .enumerate()
            {
                *pixel = match (x, y) {
                    (_, 401) => [255, 0, 0, 0],
                    (602, _) => [0, 0, 255, 0],
                    _ => [0, 255, 0, 0],
                };
            }
        }
        let mut rgba = Vec::new();
        copy_rgba_region(rect, &bgra, stride, &mut rgba);
        let mut bytes = Vec::new();
        let mut encoder = GifEncoder::new(&mut bytes, 601, 401).unwrap();
        encoder.push_frame(&mut rgba, Duration::ZERO).unwrap();
        encoder.finish(Duration::from_millis(100)).unwrap();

        let mut options = ::gif::DecodeOptions::new();
        options.set_color_output(::gif::ColorOutput::RGBA);
        let mut decoder = options.read_info(bytes.as_slice()).unwrap();
        assert_eq!((decoder.width(), decoder.height()), (601, 401));
        let frame = decoder.read_next_frame().unwrap().unwrap();
        for (y, row) in frame.buffer.as_chunks::<{ 601 * 4 }>().0.iter().enumerate() {
            for (x, pixel) in row.as_chunks::<4>().0.iter().enumerate() {
                let expected = match (x, y) {
                    (_, 400) => [0, 0, 255, 255],
                    (600, _) => [255, 0, 0, 255],
                    _ => [0, 255, 0, 255],
                };
                assert_eq!(*pixel, expected, "pixel ({x}, {y})");
            }
        }
    }
}
