use super::{
    Target,
    audio::{Mixer, Packet},
    frame::{Frame, Rotation},
};
use crate::recording::{
    Format,
    macos::{DisplayStream, check},
};
use crate::settings::AudioSources;
use anyhow::{Result, ensure};
use std::{
    ffi::{CString, c_char, c_void},
    os::unix::ffi::OsStrExt,
    path::Path,
    ptr,
};
use tiny_skia::IntSize;

unsafe extern "C" {
    fn ls_host_time() -> i64;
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
}
pub(super) fn clock() -> i64 {
    unsafe { ls_host_time() }
}
pub(super) struct Source {
    stream: DisplayStream,
    pub frame: Frame,
}

impl Source {
    pub fn new(target: Target, audio: AudioSources, show_cursor: bool) -> Result<Self> {
        let stream = DisplayStream::open(
            target.display,
            target.expected_size,
            show_cursor,
            audio,
            Format::Mp4,
        )?;
        let frame = Frame::new(stream.display_size, target.selection)?;
        Ok(Self { stream, frame })
    }

    pub fn poll(&mut self, mixer: &mut Mixer) -> Result<bool> {
        let frame = &mut self.frame;
        self.stream.poll(
            |bytes, stride| {
                let rect = frame.rect;
                let offset = rect.y() as usize * stride + rect.x() as usize * 4;
                frame.copy_region(&bytes[offset..], stride, Rotation::Upright)
            },
            Some(&mut collect_audio(mixer)),
        )
    }
    pub fn poll_audio(&mut self, mixer: &mut Mixer) -> Result<()> {
        self.stream.poll_audio(&mut collect_audio(mixer))
    }
}

fn collect_audio(mixer: &mut Mixer) -> impl FnMut(bool, i64, u32, Vec<[f32; 2]>, bool) + '_ {
    |microphone, time, rate, samples, discontinuity| {
        let mut packet = Packet::new(time, rate, samples);
        packet.discontinuity = discontinuity;
        mixer.push(microphone, packet);
    }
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
