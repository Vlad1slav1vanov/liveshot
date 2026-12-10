mod audio;
mod desktop;
mod writer;
use super::{
    Target,
    audio::{Mixer, SECOND},
    frame::Frame,
};
use crate::settings::AudioSources;
use anyhow::{Context, Result};
use audio::Input;
use desktop::Desktop;
use std::sync::OnceLock;
use windows::Win32::{
    Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator},
    System::Com::*,
};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
pub(super) use writer::Writer;
#[cfg(test)]
pub(super) use writer::verify::controls as verify_controls;

pub(super) struct Apartment;
impl Apartment {
    pub fn new() -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

pub(super) fn clock() -> i64 {
    static FREQUENCY: OnceLock<i64> = OnceLock::new();
    let frequency = *FREQUENCY.get_or_init(|| {
        let mut n = 0;
        unsafe {
            QueryPerformanceFrequency(&mut n);
        }
        n
    });
    let mut counter = 0;
    unsafe {
        QueryPerformanceCounter(&mut counter);
    }
    (i128::from(counter) * i128::from(SECOND) / i128::from(frequency)) as i64
}

pub(super) struct Source {
    desktop: Desktop,
    inputs: Vec<Input>,
    pub frame: Frame,
    ready: bool,
}

impl Source {
    pub fn new(target: Target, audio: AudioSources) -> Result<Self> {
        let (desktop, frame) = Desktop::new(target).context("Монитор записи")?;
        let mut inputs = Vec::new();
        if audio.microphone || audio.system {
            let devices: IMMDeviceEnumerator =
                unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
            for (enabled, mic, name) in [
                (audio.microphone, true, "Микрофон"),
                (audio.system, false, "Системный звук"),
            ] {
                if enabled {
                    inputs.push(Input::new(&devices, mic).context(name)?);
                }
            }
        }
        Ok(Self {
            desktop,
            inputs,
            frame,
            ready: false,
        })
    }

    pub fn poll(&mut self, mixer: &mut Mixer) -> Result<bool> {
        for input in &mut self.inputs {
            let name = if input.microphone {
                "Микрофон"
            } else {
                "Системный звук"
            };
            input.drain(mixer).context(name)?;
        }
        self.desktop
            .poll(&mut self.frame, &mut self.ready)
            .context("Монитор записи")
    }
}
