use super::{Event, EventLoopProxy, Frames};
use crate::graphics::thumbnail::thumbnail;
use anyhow::{Result, ensure};
use std::{
    fs::File,
    io::Read,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

const LIMIT: usize = 20;
pub(super) fn spawn(
    proxy: EventLoopProxy<Event>,
    id: u64,
    path: PathBuf,
    cancel: Arc<AtomicBool>,
    still: bool,
) {
    let _ = std::thread::Builder::new()
        .name("liveshot-preview".into())
        .spawn(move || {
            if !cancel.load(Ordering::Relaxed)
                && let Ok(file) = File::open(path)
                && let Ok(images) = decode(file, still, &cancel)
                && !cancel.load(Ordering::Relaxed)
            {
                let _ = proxy.send_event(Event::Thumbnail(id, images));
            }
        });
}

fn decode(source: impl Read, still: bool, cancel: &AtomicBool) -> Result<Frames> {
    ensure!(!cancel.load(Ordering::Relaxed), "Отменено");
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    let mut decoder = options.read_info(source)?;
    let (w, h) = (u32::from(decoder.width()), u32::from(decoder.height()));
    let mut canvas = thumbnail(w, h)?;
    let mut frames = vec![];
    while frames.len() < if still { 1 } else { LIMIT } && !cancel.load(Ordering::Relaxed) {
        let Some(frame) = decoder.read_next_frame()? else {
            break;
        };
        // Liveshot writes changed subrectangles. Composite directly onto the
        // small canvas so only the decoder ever retains a full source frame.
        let (left, top) = (u32::from(frame.left), u32::from(frame.top));
        let (fw, fh) = (u32::from(frame.width), u32::from(frame.height));
        let (tw, th) = (canvas.width(), canvas.height());
        for y in 0..th {
            let sy = (y * h / th).wrapping_sub(top);
            if sy >= fh {
                continue;
            }
            for x in 0..tw {
                let sx = (x * w / tw).wrapping_sub(left);
                if sx >= fw {
                    continue;
                }
                let src = ((sy * fw + sx) * 4) as usize;
                if frame.buffer[src + 3] != 0 {
                    let dst = ((y * tw + x) * 4) as usize;
                    canvas.data_mut()[dst..dst + 4].copy_from_slice(&frame.buffer[src..src + 4]);
                }
            }
        }
        frames.push((
            canvas.clone(),
            Duration::from_millis((u64::from(frame.delay) * 10).max(40)),
        ));
    }
    Ok(frames)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    // A read past the last complete preview frame must not be necessary.
    struct Prefix<'a>(&'a [u8]);
    impl Read for Prefix<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            assert!(
                !self.0.is_empty(),
                "preview requested the rest of the recording"
            );
            self.0.read(buf)
        }
    }

    #[test]
    fn gif_preview_needs_only_one_or_twenty_complete_frames() {
        let mut writer = gif::Encoder::new(Vec::new(), 320, 180, &[255, 0, 0, 0, 255, 0]).unwrap();
        let mut ends = Vec::new();
        for index in 0..120 {
            writer
                .write_frame(&gif::Frame {
                    width: 320,
                    height: 180,
                    delay: 10,
                    buffer: vec![index % 2; 320 * 180].into(),
                    ..Default::default()
                })
                .unwrap();
            ends.push(writer.get_ref().len());
        }
        let bytes = writer.into_inner().unwrap();
        for count in [1, 20] {
            let prefix = Prefix(&bytes[..ends[count - 1]]);
            let frames = decode(prefix, count == 1, &AtomicBool::default()).unwrap();
            assert_eq!(frames.len(), count);
            assert_eq!(frames[0].0.data().len(), 160 * 90 * 4);
            assert_eq!(frames[0].1, Duration::from_millis(100));
        }
        assert!(decode(Prefix(&[]), false, &AtomicBool::new(true)).is_err());
    }
}
