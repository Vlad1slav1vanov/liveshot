use super::check;
use crate::recording::Format;
use crate::settings::AudioSources;
use anyhow::{Context, Result, ensure};
use std::{
    ffi::{c_char, c_void},
    ptr, slice,
};
use tiny_skia::IntSize;

type VideoCallback = extern "C" fn(*mut c_void, *const u8, usize, usize, usize);
type AudioCallback =
    extern "C" fn(*mut c_void, bool, i64, u32, *const f32, *const f32, usize, usize, bool);

unsafe extern "C" {
    fn ls_capture_close(handle: *mut c_void);
    fn ls_capture_open(
        id: u32,
        system: bool,
        mic: bool,
        cursor: bool,
        require_exclusion: bool,
        out: &mut *mut c_void,
        width: &mut u32,
        height: &mut u32,
    ) -> *mut c_char;
    fn ls_capture_poll(
        handle: *mut c_void,
        ctx: *mut c_void,
        video: Option<VideoCallback>,
        audio: Option<AudioCallback>,
    ) -> *mut c_char;
}

struct CaptureHandle(*mut c_void);
impl Drop for CaptureHandle {
    fn drop(&mut self) {
        unsafe { ls_capture_close(self.0) }
    }
}

pub(in crate::recording) struct DisplayStream {
    handle: CaptureHandle,
    pub(in crate::recording) display_size: IntSize,
}

impl DisplayStream {
    pub(in crate::recording) fn open_gif(
        display: u32,
        expected_size: IntSize,
        show_cursor: bool,
    ) -> Result<Self> {
        Self::open(
            display,
            Some(expected_size),
            show_cursor,
            AudioSources {
                microphone: false,
                system: false,
            },
            Format::Gif,
        )
    }

    pub(in crate::recording) fn open(
        display: u32,
        expected_size: Option<IntSize>,
        show_cursor: bool,
        audio: AudioSources,
        format: Format,
    ) -> Result<Self> {
        let (mut width, mut height, mut handle) = (0, 0, ptr::null_mut());
        check(unsafe {
            ls_capture_open(
                display,
                audio.system,
                audio.microphone,
                show_cursor,
                format == Format::Gif,
                &mut handle,
                &mut width,
                &mut height,
            )
        })?;
        let handle = CaptureHandle(handle);
        let display_size =
            IntSize::from_wh(width, height).context("Недопустимый размер дисплея")?;
        ensure!(
            expected_size.is_none_or(|size| size == display_size),
            "Разрешение исходного монитора изменилось"
        );
        Ok(Self {
            handle,
            display_size,
        })
    }

    pub(in crate::recording) fn poll(
        &mut self,
        mut picture: impl FnMut(&[u8], usize) -> Result<()>,
        audio: Option<&mut AudioSink<'_>>,
    ) -> Result<bool> {
        self.poll_inner(&mut picture, Some(receive_frame), audio)
    }

    pub(in crate::recording) fn poll_audio(&mut self, audio: &mut AudioSink<'_>) -> Result<()> {
        self.poll_inner(&mut |_, _| Ok(()), None, Some(audio))?;
        Ok(())
    }

    fn poll_inner(
        &mut self,
        picture: &mut dyn FnMut(&[u8], usize) -> Result<()>,
        video: Option<VideoCallback>,
        audio: Option<&mut AudioSink<'_>>,
    ) -> Result<bool> {
        let callback = audio.is_some().then_some(receive_audio as AudioCallback);
        let mut batch = Batch {
            display_size: self.display_size,
            picture,
            audio,
            result: Ok(false),
        };
        // Both callbacks are synchronous. No borrow survives the native poll.
        check(unsafe { ls_capture_poll(self.handle.0, (&raw mut batch).cast(), video, callback) })?;
        batch.result
    }
}

type AudioSink<'a> = dyn FnMut(bool, i64, u32, Vec<[f32; 2]>, bool) + 'a;

struct Batch<'a, 'b> {
    display_size: IntSize,
    picture: &'a mut dyn FnMut(&[u8], usize) -> Result<()>,
    audio: Option<&'a mut AudioSink<'b>>,
    result: Result<bool>,
}

extern "C" fn receive_frame(
    ctx: *mut c_void,
    pixels: *const u8,
    stride: usize,
    width: usize,
    height: usize,
) {
    let batch = unsafe { &mut *ctx.cast::<Batch>() };

    // The pixel buffer remains locked until this callback returns.
    batch.result = unsafe {
        read_bgra(pixels, stride, width, height, batch.display_size, |bytes| {
            (batch.picture)(bytes, stride)
        })
    };
}

/// The caller must pass the base address and layout of a locked BGRA pixel buffer.
unsafe fn read_bgra(
    pixels: *const u8,
    stride: usize,
    width: usize,
    height: usize,
    display_size: IntSize,
    copy: impl FnOnce(&[u8]) -> Result<()>,
) -> Result<bool> {
    ensure!(
        (width, height)
            == (
                display_size.width() as usize,
                display_size.height() as usize
            ),
        "Изменился размер дисплея"
    );
    let len = stride
        .checked_mul(height)
        .filter(|&len| len <= isize::MAX as usize)
        .context("Недопустимый размер кадра экрана")?;
    ensure!(
        !pixels.is_null() && stride >= width * 4,
        "Недопустимая поверхность экрана"
    );
    copy(unsafe { slice::from_raw_parts(pixels, len) })?;
    Ok(true)
}

extern "C" fn receive_audio(
    ctx: *mut c_void,
    microphone: bool,
    time: i64,
    rate: u32,
    left: *const f32,
    right: *const f32,
    stride: usize,
    count: usize,
    discontinuity: bool,
) {
    let batch = unsafe { &mut *ctx.cast::<Batch>() };

    let Some(sink) = &mut batch.audio else { return };
    let samples = (0..count)
        .map(|i| unsafe { [*left.add(i * stride), *right.add(i * stride)] })
        .collect();

    sink(microphone, time, rate, samples, discontinuity);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_poll_accepts_padded_screen_with_and_without_audio_and_rejects_resolution_change() {
        let display_size = IntSize::from_wh(3, 2).unwrap();
        let pixels = [0x33u8; 32];
        for with_audio in [false, true] {
            let mut rows = Vec::new();
            let mut packets = Vec::new();
            let mut sound =
                |mic, time, rate, samples, lost| packets.push((mic, time, rate, samples, lost));
            let mut picture = |data: &[u8], stride| {
                rows.extend_from_slice(&data[stride..stride + 12]);
                Ok(())
            };
            let mut batch = Batch {
                display_size,
                picture: &mut picture,
                audio: if with_audio { Some(&mut sound) } else { None },
                result: Ok(false),
            };
            let ctx = (&raw mut batch).cast();
            receive_frame(ctx, pixels.as_ptr(), 16, 3, 2);
            assert!(matches!(batch.result, Ok(true)));
            let pcm = [0.25f32, 0.75];
            if with_audio {
                receive_audio(
                    ctx,
                    true,
                    43,
                    48_000,
                    pcm.as_ptr(),
                    pcm.as_ptr(),
                    1,
                    2,
                    true,
                );
            }
            receive_frame(ctx, pixels.as_ptr(), 16, 2, 2);
            assert!(batch.result.is_err());
            assert_eq!(rows, [0x33; 12]);
            if with_audio {
                assert_eq!(
                    packets,
                    [(true, 43, 48_000, vec![[0.25; 2], [0.75; 2]], true)]
                );
            } else {
                assert!(packets.is_empty());
            }
        }
    }
}
