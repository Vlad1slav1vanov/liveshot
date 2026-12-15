mod audio;
mod cursorless;
mod desktop;
mod writer;
use super::{
    Target,
    audio::{Mixer, SECOND},
    frame::Frame,
};
use crate::settings::AudioSources;
use anyhow::{Context, Result};
use audio::Capture;
use desktop::Desktop;
use std::sync::OnceLock;
use windows::Win32::System::Com::*;
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
pub(super) use writer::Writer;
#[cfg(test)]
pub(super) use writer::verify::{
    controls as verify_controls, decoded_audio, effects as verify_effects, motion as verify_motion,
    video_flashes,
};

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

enum Screen {
    Desktop(Desktop),
    Cursorless(cursorless::Cursorless),
}

pub(super) struct Source {
    desktop: Screen,
    audio: Option<Capture>,
    pub frame: Frame,
    ready: bool,
}

impl Source {
    pub fn new(target: Target, audio: AudioSources, show_cursor: bool) -> Result<Self> {
        let (desktop, frame) = if show_cursor {
            let (desktop, frame) = Desktop::new(target).context("Монитор записи")?;
            (Screen::Desktop(desktop), frame)
        } else {
            let (source, frame) = cursorless::Cursorless::new(target)
                .context("Запись без курсора недоступна. Проверьте монитор или включите «Записывать курсор» в настройках записи и повторите попытку.")?;
            (Screen::Cursorless(source), frame)
        };
        let audio = Capture::start(audio)?;
        Ok(Self {
            desktop,
            audio,
            frame,
            ready: false,
        })
    }

    pub fn poll_audio(&mut self, mixer: &mut Mixer) -> Result<()> {
        if let Some(audio) = &mut self.audio {
            audio.poll(mixer)?;
        }
        Ok(())
    }

    pub fn poll(&mut self, mixer: &mut Mixer) -> Result<bool> {
        self.poll_audio(mixer)?;
        match &mut self.desktop {
            Screen::Desktop(desktop) => desktop.poll(&mut self.frame, &mut self.ready),
            Screen::Cursorless(source) => source.poll(&mut self.frame),
        }
        .context("Монитор записи")
    }
}
