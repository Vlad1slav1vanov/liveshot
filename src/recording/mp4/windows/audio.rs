use super::{
    super::audio::{Mixer, Packet, SECOND},
    clock,
};
use anyhow::{Context, Result, ensure};
use std::slice;

#[cfg(test)]
mod probe;
mod worker;
use windows::{
    Win32::{
        Media::Audio::*,
        System::Com::{CLSCTX_ALL, CoTaskMemFree},
    },
    core::GUID,
};
pub(super) use worker::Capture;

struct Format {
    rate: u32,
    bytes: usize,
    float: bool,
    stride: usize,
    weights: Vec<[f32; 2]>,
}

impl Format {
    unsafe fn read(pointer: *const WAVEFORMATEX) -> Result<Self> {
        let f = unsafe { pointer.read_unaligned() };
        let mut tag = u32::from(f.wFormatTag);
        let mut mask = 0;
        if tag == 0xfffe {
            ensure!(f.cbSize >= 22, "Неполный формат WASAPI");
            let ext = unsafe { pointer.cast::<WAVEFORMATEXTENSIBLE>().read_unaligned() };
            let sub = ext.SubFormat;
            tag = match sub {
                g if g == GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71) => 3,
                g if g == GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71) => 1,
                _ => anyhow::bail!("Неподдерживаемый тип звука WASAPI"),
            };
            mask = ext.dwChannelMask;
        }
        let float = tag == 3;
        let bits = f.wBitsPerSample;
        ensure!(
            float && bits == 32 || tag == 1 && matches!(bits, 8 | 16 | 24 | 32),
            "Неподдерживаемый формат WASAPI: {bits} бит"
        );
        let bytes = usize::from(bits / 8);
        let channels = usize::from(f.nChannels);
        let stride = usize::from(f.nBlockAlign);
        ensure!(
            channels > 0 && channels <= 32 && stride >= channels * bytes && f.nSamplesPerSec > 0,
            "Некорректный формат WASAPI"
        );
        let mut speakers = (0..32).filter(|i| mask & (1u32 << i) != 0);
        let weights = (0..channels)
            .map(|i| {
                if channels == 1 {
                    return [1., 1.];
                }
                match speakers.next().unwrap_or(i as u32) {
                    0 => [1., 0.],
                    1 => [0., 1.],
                    4 | 6 | 9 | 12 | 15 => [0.707, 0.],
                    5 | 7 | 10 | 14 | 17 => [0., 0.707],
                    3 => [0.25, 0.25],
                    _ => [0.707, 0.707],
                }
            })
            .collect();
        Ok(Self {
            rate: f.nSamplesPerSec,
            bytes,
            float,
            stride,
            weights,
        })
    }

    fn stereo(&self, frame: &[u8]) -> [f32; 2] {
        let mut stereo = [0.; 2];
        for (src, w) in frame.chunks_exact(self.bytes).zip(&self.weights) {
            let v = match (self.float, src) {
                (true, [a, b, c, d]) => f32::from_le_bytes([*a, *b, *c, *d]),
                (_, [a]) => (f32::from(*a) - 128.) / 128.,
                (_, [a, b]) => f32::from(i16::from_le_bytes([*a, *b])) / 32768.,
                (_, [a, b, c]) => i32::from_le_bytes([0, *a, *b, *c]) as f32 / 2147483648.,
                (_, [a, b, c, d]) => i32::from_le_bytes([*a, *b, *c, *d]) as f32 / 2147483648.,
                _ => unreachable!(),
            };
            stereo[0] += v * w[0];
            stereo[1] += v * w[1];
        }
        stereo
    }
}

pub(super) struct Input {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    format: Format,
    pub microphone: bool,
}

impl Input {
    pub fn new(devices: &IMMDeviceEnumerator, microphone: bool) -> Result<Self> {
        unsafe {
            let flow = if microphone { eCapture } else { eRender };
            let device = devices.GetDefaultAudioEndpoint(flow, eConsole)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let pointer = client.GetMixFormat()?;
            ensure!(
                !pointer.is_null(),
                "Устройство не предоставило формат звука"
            );
            let setup = (|| -> Result<Format> {
                let format = Format::read(pointer)?;
                let flags = if microphone {
                    0
                } else {
                    AUDCLNT_STREAMFLAGS_LOOPBACK
                };
                client.Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    flags,
                    SECOND / 2,
                    0,
                    pointer,
                    None,
                )?;
                Ok(format)
            })();
            CoTaskMemFree(Some(pointer.cast()));
            let format = setup?;
            let capture = client.GetService()?;
            client.Start()?;
            Ok(Self {
                client,
                capture,
                format,
                microphone,
            })
        }
    }

    #[cfg(test)]
    pub fn drain(&mut self, mixer: &mut Mixer) -> Result<()> {
        self.read(|mic, packet, _, _, _| mixer.push(mic, packet))
    }

    fn read(&mut self, mut receive: impl FnMut(bool, Packet, u64, u64, u32)) -> Result<()> {
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let (mut data, mut count, mut flags, mut time) = (std::ptr::null_mut(), 0, 0, 0);
                let mut position = 0;
                self.capture.GetBuffer(
                    &mut data,
                    &mut count,
                    &mut flags,
                    Some(&mut position),
                    Some(&mut time),
                )?;
                let read = if count == 0 || flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    Ok(vec![[0.; 2]; count as usize])
                } else {
                    std::ptr::NonNull::new(data)
                        .context("Пустой пакет WASAPI")
                        .map(|data| {
                            slice::from_raw_parts(
                                data.as_ptr(),
                                count as usize * self.format.stride,
                            )
                            .chunks_exact(self.format.stride)
                            .map(|s| self.format.stereo(s))
                            .collect()
                        })
                };
                self.capture.ReleaseBuffer(count)?;
                let samples = read?;
                let raw_time = time;
                let duration = i64::from(count) * SECOND / i64::from(self.format.rate);
                let reliable = flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 == 0;
                let time = if reliable {
                    i64::try_from(time)?
                } else {
                    clock() - duration
                };
                receive(
                    self.microphone,
                    Packet {
                        position: Some(position),
                        reliable,
                        discontinuity: flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0 as u32 != 0,
                        ..Packet::new(time, self.format.rate, samples)
                    },
                    position,
                    raw_time,
                    flags,
                );
            }
        }
        Ok(())
    }
}
impl Drop for Input {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}
