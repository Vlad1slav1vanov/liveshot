use super::ITEMS;
use crate::{
    app::Event,
    icons::png_rgba,
    model::Command,
    recording_stage::Stage,
    settings::{AudioInput, AudioSources},
    video::Target,
};
use anyhow::{Context, Result};
use std::cell::Cell;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tray_icon::{
    Icon, TrayIconBuilder,
    menu::{CheckMenuItem, ContextMenu, Menu, MenuEvent, MenuItem},
};
use winit::event_loop::EventLoopProxy;

unsafe extern "C" {
    fn ls_watch_record_menu(menu: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    fn ls_unwatch_record_menu(observer: *mut std::ffi::c_void);
    fn ls_notify_saved(path: *const std::ffi::c_char, reason: *const std::ffi::c_char);
    fn ls_record_menu_display() -> u32;
}

pub struct TrayIcon {
    icon: tray_icon::TrayIcon,
    gif: MenuItem,
    video: MenuItem,
    mic: CheckMenuItem,
    system: CheckMenuItem,
    gif_active: Arc<AtomicBool>,
    video_active: Arc<AtomicBool>,
    recording_state: Cell<RecordingMenuState>,
    menu_observer: *mut std::ffi::c_void,
    idle_icon: Icon,
    recording_icon: Icon,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct RecordingMenuState {
    gif: Option<Stage>,
    video: Option<Stage>,
    capture_blocked: bool,
}

pub fn tray(proxy: EventLoopProxy<Event>) -> Result<TrayIcon> {
    let menu = Menu::new();
    let gif = MenuItem::with_id("gif", "Записать GIF", true, None);
    let video = MenuItem::with_id("video", "Записать весь экран", true, None);
    let mic = CheckMenuItem::with_id("microphone", "Микрофон", true, false, None);
    let system = CheckMenuItem::with_id("system", "Системный звук", true, true, None);
    for (_, id, label) in ITEMS {
        if id == "settings" {
            menu.append_items(&[&gif, &video, &mic, &system])?;
        }
        menu.append(&MenuItem::with_id(id, label, true, None))?;
    }
    let gif_active = Arc::new(AtomicBool::new(false));
    let video_active = Arc::new(AtomicBool::new(false));
    let gif_running = gif_active.clone();
    let video_running = video_active.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let event = match event.id.as_ref() {
            "gif" if gif_running.load(Ordering::Acquire) => Event::Menu(Command::StopGif),
            "gif" => Event::GifMenu(unsafe { ls_record_menu_display() }),
            "video" if video_running.load(Ordering::Acquire) => Event::Menu(Command::StopVideo),
            "video" => {
                let display = unsafe { ls_record_menu_display() };
                Event::VideoMenu(Target::menu_display(display))
            }
            "microphone" => Event::Menu(Command::ToggleAudio(AudioInput::Microphone)),
            "system" => Event::Menu(Command::ToggleAudio(AudioInput::System)),
            id => {
                let Some(&(command, _, _)) = ITEMS.iter().find(|(_, key, _)| *key == id) else {
                    return;
                };
                Event::Menu(command)
            }
        };
        let _ = proxy.send_event(event);
    })));
    let (rgba, w, h) = png_rgba(include_bytes!("../../../assets/icons/tray-light.png"))?;
    let idle_icon = Icon::from_rgba(rgba, w, h)?;
    let recording_icon = {
        let mut rgba = vec![0; (w * h * 4) as usize];
        let r = w.min(h) as f32 * 0.34;
        for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = (i as u32 % w) as f32 + 0.5 - w as f32 / 2.;
            let y = (i as u32 / w) as f32 + 0.5 - h as f32 / 2.;
            pixel.copy_from_slice(&[
                232,
                55,
                61,
                ((r + 0.5 - x.hypot(y)).clamp(0., 1.) * 255.) as u8,
            ]);
        }
        Icon::from_rgba(rgba, w, h)?
    };
    let native_menu = menu.ns_menu();
    let icon = TrayIconBuilder::new()
        .with_tooltip("Liveshot")
        .with_icon_templated(idle_icon.clone())
        .with_menu(Box::new(menu))
        .build()
        .context("Не удалось создать меню Liveshot")?;
    let menu_observer = unsafe { ls_watch_record_menu(native_menu) };
    Ok(TrayIcon {
        icon,
        gif,
        video,
        mic,
        system,
        gif_active,
        video_active,
        recording_state: Cell::default(),
        menu_observer,
        idle_icon,
        recording_icon,
    })
}

impl TrayIcon {
    pub fn notify_saved(&self, path: &std::path::Path, interrupted: Option<&str>) -> bool {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
            return false;
        };
        let reason = interrupted.and_then(|reason| CString::new(reason).ok());
        unsafe {
            ls_notify_saved(
                path.as_ptr(),
                reason.as_deref().map_or(std::ptr::null(), |s| s.as_ptr()),
            );
        }
        true
    }

    pub fn set_audio(&self, audio: AudioSources) {
        self.mic.set_checked(audio.microphone);
        self.system.set_checked(audio.system);
    }

    pub fn set_recording_state(
        &self,
        gif: Option<Stage>,
        video: Option<Stage>,
        capture_blocked: bool,
    ) {
        let state = RecordingMenuState {
            gif,
            video,
            capture_blocked,
        };
        let previous = self.recording_state.replace(state);
        if previous == state {
            return;
        }

        self.gif_active.store(gif.is_some(), Ordering::Release);
        self.video_active.store(video.is_some(), Ordering::Release);
        let (gif_label, gif_tooltip) = match gif {
            None => ("Записать GIF", Stage::tooltip(video.as_ref())),
            Some(Stage::Starting) => ("Остановить GIF", "Liveshot · Подготовка GIF"),
            Some(Stage::Capturing) => ("Остановить GIF", "Liveshot · Запись GIF"),
            Some(Stage::Finishing { .. }) => ("Сохранение GIF…", "Liveshot · Сохранение GIF"),
        };
        self.gif.set_text(gif_label);
        self.gif
            .set_enabled(recording_item_enabled(gif, video, capture_blocked));
        self.video.set_text(Stage::menu_label(video.as_ref()));
        self.video
            .set_enabled(recording_item_enabled(video, gif, capture_blocked));
        let _ = self.icon.set_tooltip(Some(gif_tooltip));

        let capturing =
            |state: RecordingMenuState| state.gif.or(state.video) == Some(Stage::Capturing);
        match (capturing(previous), capturing(state)) {
            (false, true) => {
                let _ = self.icon.set_icon(Some(self.recording_icon.clone()));
            }
            (true, false) => {
                let _ = self.icon.set_icon_templated(Some(self.idle_icon.clone()));
            }
            _ => {}
        }
    }
}

fn recording_item_enabled(
    stage: Option<Stage>,
    other: Option<Stage>,
    capture_blocked: bool,
) -> bool {
    match stage {
        None => other.is_none() && !capture_blocked,
        Some(Stage::Starting | Stage::Capturing) => true,
        Some(Stage::Finishing { .. }) => false,
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe { ls_unwatch_record_menu(self.menu_observer) }
    }
}
