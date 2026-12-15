use super::super::audio::{RATE, SECOND};
use anyhow::{Context, Result, ensure};
use libloading::os::windows::{LOAD_LIBRARY_SEARCH_SYSTEM32, Library};
use std::{ffi::c_void, os::windows::ffi::OsStrExt, path::Path, ptr, slice};
use tiny_skia::IntSize;
use windows::{
    Win32::Media::MediaFoundation::*,
    core::{GUID, HRESULT, Interface},
};

#[cfg(test)]
#[path = "verify.rs"]
pub(in crate::recording::mp4) mod verify;

type Object = *mut c_void;
type Create = unsafe extern "system" fn(*mut Object) -> HRESULT;
type CreateBuffer = unsafe extern "system" fn(u32, *mut Object) -> HRESULT;
type CreateAttributes = unsafe extern "system" fn(*mut Object, u32) -> HRESULT;
type CreateWriter = unsafe extern "system" fn(*const u16, Object, Object, *mut Object) -> HRESULT;
type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
type Shutdown = unsafe extern "system" fn() -> HRESULT;

// Load these only for an explicitly requested video. Windows N installations
// without the Media Feature Pack can still launch the tray, capture PNGs and GIFs.
struct MediaFoundation {
    media_type: Create,
    attributes: CreateAttributes,
    writer: CreateWriter,
    buffer: CreateBuffer,
    sample: Create,
    shutdown: Shutdown,
    _platform: Library,
    _read_write: Library,
}

impl MediaFoundation {
    fn open() -> Result<Self> {
        unsafe {
            let platform = Library::load_with_flags("mfplat.dll", LOAD_LIBRARY_SEARCH_SYSTEM32)?;
            let read_write =
                Library::load_with_flags("mfreadwrite.dll", LOAD_LIBRARY_SEARCH_SYSTEM32)?;
            let startup: Startup = *platform.get(b"MFStartup\0")?;
            let media_type = *platform.get(b"MFCreateMediaType\0")?;
            let attributes = *platform.get(b"MFCreateAttributes\0")?;
            let buffer = *platform.get(b"MFCreateMemoryBuffer\0")?;
            let sample = *platform.get(b"MFCreateSample\0")?;
            let shutdown = *platform.get(b"MFShutdown\0")?;
            let writer = *read_write.get(b"MFCreateSinkWriterFromURL\0")?;
            startup(MF_VERSION, MFSTARTUP_FULL).ok()?;
            let api = Self {
                media_type,
                attributes,
                buffer,
                sample,
                shutdown,
                writer,
                _platform: platform,
                _read_write: read_write,
            };
            Ok(api)
        }
    }

    fn media_type(&self, major: &GUID, subtype: &GUID) -> Result<IMFMediaType> {
        let media: IMFMediaType = object(|out| unsafe { (self.media_type)(out) })?;
        unsafe {
            media.SetGUID(&MF_MT_MAJOR_TYPE, major)?;
            media.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        }
        Ok(media)
    }

    fn video_type(&self, size: IntSize, subtype: &GUID) -> Result<IMFMediaType> {
        let media = self.media_type(&MFMediaType_Video, subtype)?;
        unsafe {
            media.SetUINT64(
                &MF_MT_FRAME_SIZE,
                (u64::from(size.width()) << 32) | u64::from(size.height()),
            )?;
            media.SetUINT64(&MF_MT_FRAME_RATE, (30u64 << 32) | 1)?;
            media.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)?;
            media.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            media.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        }
        Ok(media)
    }

    fn audio_type(&self, subtype: &GUID) -> Result<IMFMediaType> {
        let media = self.media_type(&MFMediaType_Audio, subtype)?;
        unsafe {
            media.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            media.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE as u32)?;
            media.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
            if subtype == &MFAudioFormat_PCM {
                media.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
                media.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE as u32 * 4)?;
            } else {
                media.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 20000)?;
            }
        }
        Ok(media)
    }
}
impl Drop for MediaFoundation {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.shutdown)();
        }
    }
}

// Each creation function transfers one reference to the requested interface.
fn object<T: Interface>(create: impl FnOnce(*mut Object) -> HRESULT) -> Result<T> {
    let mut raw = ptr::null_mut();
    create(&mut raw).ok()?;
    ensure!(!raw.is_null(), "Media Foundation не вернул объект");
    Ok(unsafe { T::from_raw(raw) })
}

pub(in crate::recording::mp4) struct Writer {
    sink: IMFSinkWriter,
    video: u32,
    audio: Option<u32>,
    size: IntSize,
    // COM interfaces must be released before MFShutdown and DLL unload.
    api: MediaFoundation,
}

impl Writer {
    pub fn new(path: &Path, size: IntSize, audio: bool) -> Result<Self> {
        let api = MediaFoundation::open()
            .context("Media Foundation недоступен. Проверьте установку Media Feature Pack")?;
        let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let attributes: IMFAttributes = object(|out| unsafe { (api.attributes)(out, 2) })?;
        unsafe {
            attributes.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
            attributes.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            let sink: IMFSinkWriter = object(|out| {
                (api.writer)(path.as_ptr(), ptr::null_mut(), attributes.as_raw(), out)
            })?;
            let output = api.video_type(size, &MFVideoFormat_H264)?;
            output.SetUINT32(
                &MF_MT_AVG_BITRATE,
                (u64::from(size.width()) * u64::from(size.height()) * 5).clamp(1500000, 50000000)
                    as u32,
            )?;
            let video = sink.AddStream(&output)?;
            let input = api.video_type(size, &MFVideoFormat_NV12)?;
            input.SetUINT32(&MF_MT_DEFAULT_STRIDE, size.width())?;
            sink.SetInputMediaType(video, &input, None)
                .context("Недоступен кодировщик H.264 для этого размера")?;
            let audio = if audio {
                let index = sink.AddStream(&api.audio_type(&MFAudioFormat_AAC)?)?;
                sink.SetInputMediaType(index, &api.audio_type(&MFAudioFormat_PCM)?, None)
                    .context("Кодировщик AAC недоступен")?;
                Some(index)
            } else {
                None
            };
            sink.BeginWriting()?;
            Ok(Self {
                sink,
                video,
                audio,
                size,
                api,
            })
        }
    }

    fn write(
        &self,
        stream: u32,
        bytes: usize,
        pts: i64,
        duration: i64,
        fill: impl FnOnce(&mut [u8]),
    ) -> Result<()> {
        let length = u32::try_from(bytes)?;
        let buffer: IMFMediaBuffer = object(|out| unsafe { (self.api.buffer)(length, out) })?;
        unsafe {
            let mut raw = ptr::null_mut();
            buffer.Lock(&mut raw, None, None)?;
            fill(slice::from_raw_parts_mut(raw, bytes));
            buffer.Unlock()?;
            buffer.SetCurrentLength(length)?;
            let sample: IMFSample = object(|out| (self.api.sample)(out))?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(pts)?;
            sample.SetSampleDuration(duration)?;
            self.sink.WriteSample(stream, &sample)?;
        }
        Ok(())
    }

    pub fn video(&mut self, pixels: &[u8], pts: i64, duration: i64) -> Result<()> {
        let (w, h) = (self.size.width() as usize, self.size.height() as usize);
        ensure!(pixels.len() == w * h * 4, "Неполный кадр H.264");
        self.write(self.video, w * h * 3 / 2, pts, duration, |out| {
            nv12(pixels, w, h, out)
        })
    }

    pub fn audio(&mut self, pcm: &[[i16; 2]], start: i64) -> Result<()> {
        let stream = self.audio.context("Дорожка AAC недоступна")?;
        let pts = start * SECOND / RATE;
        let end = (start + pcm.len() as i64) * SECOND / RATE;
        let bytes =
            unsafe { slice::from_raw_parts(pcm.as_ptr().cast::<u8>(), std::mem::size_of_val(pcm)) };
        self.write(stream, bytes.len(), pts, end - pts, |dest| {
            dest.copy_from_slice(bytes)
        })
    }

    pub fn finish(self, _end: i64) -> Result<()> {
        unsafe {
            self.sink.Finalize()?;
        }
        Ok(())
    }
}

// BT.709 studio-range luma with one averaged chroma pair for each 2x2 block.
fn nv12(bgra: &[u8], w: usize, h: usize, out: &mut [u8]) {
    let (luma, chroma) = out.split_at_mut(w * h);
    for (row, (block, uv)) in bgra
        .chunks_exact(w * 8)
        .zip(chroma.chunks_exact_mut(w))
        .enumerate()
    {
        let (top, bottom) = block.split_at(w * 4);
        for (x, (a, b)) in top
            .as_chunks::<8>()
            .0
            .iter()
            .zip(bottom.as_chunks::<8>().0)
            .enumerate()
        {
            let mut sum = [0; 3];
            for (p, offset) in [(&a[..4], 0), (&a[4..], 1), (&b[..4], w), (&b[4..], w + 1)] {
                let (blue, g, r) = (i32::from(p[0]), i32::from(p[1]), i32::from(p[2]));
                luma[row * 2 * w + x * 2 + offset] =
                    (16 + ((47 * r + 157 * g + 16 * blue + 128) >> 8)) as u8;
                sum[0] += blue;
                sum[1] += g;
                sum[2] += r;
            }
            let [b, g, r] = sum;
            uv[x * 2] = (128 + ((-26 * r - 87 * g + 113 * b + 512) >> 10)).clamp(16, 240) as u8;
            uv[x * 2 + 1] = (128 + ((112 * r - 102 * g - 10 * b + 512) >> 10)).clamp(16, 240) as u8;
        }
    }
}
