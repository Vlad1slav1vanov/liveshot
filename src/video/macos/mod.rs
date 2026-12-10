use super::{
    Target,
    audio::{Mixer, Packet},
    frame::{Frame, Rotation},
};
use crate::settings::AudioSources;
use anyhow::{Context, Result, ensure};
use std::{
    ffi::{CStr, CString, c_char, c_void},
    os::unix::ffi::OsStrExt,
    path::Path,
    ptr, slice,
};
use tiny_skia::IntSize;

type VideoCallback = extern "C" fn(*mut c_void, *const u8, usize, usize, usize);
type AudioCallback =
    extern "C" fn(*mut c_void, bool, i64, u32, *const f32, *const f32, usize, usize);

unsafe extern "C" {
    fn ls_host_time() -> i64;
    fn ls_capture_open(
        id: u32,
        system: bool,
        mic: bool,
        out: &mut *mut c_void,
        width: &mut u32,
        height: &mut u32,
    ) -> *mut c_char;
    fn ls_capture_poll(
        handle: *mut c_void,
        ctx: *mut c_void,
        video: VideoCallback,
        audio: AudioCallback,
    ) -> *mut c_char;
    fn ls_capture_close(handle: *mut c_void);
    fn ls_writer_open(
        path: *const c_char,
        width: u32,
        height: u32,
        audio: bool,
        out: &mut *mut c_void,
    ) -> *mut c_char;
    fn ls_writer_video(
        handle: *mut c_void,
        pixels: *const u8,
        w: usize,
        h: usize,
        pts: i64,
    ) -> *mut c_char;
    fn ls_writer_audio(
        handle: *mut c_void,
        pcm: *const i16,
        count: usize,
        start: i64,
    ) -> *mut c_char;
    fn ls_writer_finish(handle: *mut c_void, end: i64) -> *mut c_char;
    fn ls_writer_close(handle: *mut c_void);
    fn free(pointer: *mut c_void);
}

fn check(error: *mut c_char) -> Result<()> {
    if !error.is_null() {
        // The native layer returns a strdup-owned UTF-8 message on failure.
        let message = unsafe { CStr::from_ptr(error) }
            .to_string_lossy()
            .into_owned();
        unsafe { free(error.cast()) };
        anyhow::bail!(message);
    }
    Ok(())
}

pub(super) fn clock() -> i64 {
    unsafe { ls_host_time() }
}

struct CaptureHandle(*mut c_void);
impl Drop for CaptureHandle {
    fn drop(&mut self) {
        unsafe { ls_capture_close(self.0) }
    }
}

pub(super) struct Source {
    handle: CaptureHandle,
    display_size: IntSize,
    pub frame: Frame,
}

impl Source {
    pub fn new(target: Target, audio: AudioSources) -> Result<Self> {
        let (mut width, mut height, mut handle) = (0, 0, ptr::null_mut());
        check(unsafe {
            ls_capture_open(
                target.display,
                audio.system,
                audio.microphone,
                &mut handle,
                &mut width,
                &mut height,
            )
        })?;
        let handle = CaptureHandle(handle);
        let display_size =
            IntSize::from_wh(width, height).context("Недопустимый размер дисплея")?;
        ensure!(
            target.expected_size.is_none_or(|size| size == display_size),
            "Разрешение исходного монитора изменилось"
        );
        Ok(Self {
            handle,
            display_size,
            frame: Frame::new(display_size, target.selection)?,
        })
    }

    pub fn poll(&mut self, mixer: &mut Mixer) -> Result<bool> {
        // Both callbacks run synchronously inside ls_capture_poll. No Rust borrow escapes.
        let handle = self.handle.0;
        let mut batch = Batch {
            source: self,
            mixer,
            result: Ok(false),
        };
        check(unsafe {
            ls_capture_poll(
                handle,
                (&raw mut batch).cast(),
                receive_frame,
                receive_audio,
            )
        })?;
        batch.result
    }
}

struct Batch<'a> {
    source: &'a mut Source,
    mixer: &'a mut Mixer,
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
    let source = &mut batch.source;
    batch.result = (|| {
        ensure!(
            (width, height)
                == (
                    source.display_size.width() as usize,
                    source.display_size.height() as usize
                ),
            "Изменился размер дисплея"
        );
        ensure!(
            !pixels.is_null() && stride >= width * 4,
            "Недопустимая поверхность экрана"
        );
        let bytes = unsafe { slice::from_raw_parts(pixels, stride * height) };
        let rect = source.frame.rect;
        let offset = rect.y() as usize * stride + rect.x() as usize * 4;
        source
            .frame
            .copy_region(&bytes[offset..], stride, Rotation::Upright)?;
        Ok(true)
    })();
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
) {
    let batch = unsafe { &mut *ctx.cast::<Batch>() };
    let samples = (0..count)
        .map(|i| unsafe { [*left.add(i * stride), *right.add(i * stride)] })
        .collect();
    batch.mixer.push(
        microphone,
        Packet {
            time,
            rate,
            samples,
        },
    );
}

pub(super) struct Writer {
    handle: *mut c_void,
    size: IntSize,
}

impl Writer {
    pub fn new(path: &Path, size: IntSize, audio: bool) -> Result<Self> {
        let path = CString::new(path.as_os_str().as_bytes())?;
        let mut handle = ptr::null_mut();
        check(unsafe {
            ls_writer_open(
                path.as_ptr(),
                size.width(),
                size.height(),
                audio,
                &mut handle,
            )
        })?;
        Ok(Self { handle, size })
    }

    pub fn video(&mut self, pixels: &[u8], pts: i64, _duration: i64) -> Result<()> {
        let (w, h) = (self.size.width() as usize, self.size.height() as usize);
        ensure!(pixels.len() == w * h * 4, "Недопустимый размер видеокадра");
        check(unsafe { ls_writer_video(self.handle, pixels.as_ptr(), w, h, pts) })
    }

    pub fn audio(&mut self, pcm: &[[i16; 2]], start: i64) -> Result<()> {
        check(unsafe { ls_writer_audio(self.handle, pcm.as_ptr().cast(), pcm.len(), start) })
    }

    pub fn finish(self, end: i64) -> Result<()> {
        check(unsafe { ls_writer_finish(self.handle, end) })
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        unsafe { ls_writer_close(self.handle) }
    }
}
