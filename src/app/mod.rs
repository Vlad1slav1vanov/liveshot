mod commands;
mod events;
mod input;
#[cfg(windows)]
mod picker;
#[cfg(windows)]
mod recording;
mod shortcuts;
#[cfg(any(windows, target_os = "macos"))]
mod video;

pub(crate) use events::Event;
use shortcuts::ShortcutEdit;

#[cfg(target_os = "linux")]
use crate::capture;
#[cfg(any(target_os = "linux", windows))]
use crate::instance;
use crate::{
    controls::{NativeKeys, TrayIcon},
    editor::Editor,
    model::{Command, Point},
    settings::{SHORTCUT_COUNT, Settings},
    window::WindowUi,
};
use anyhow::Result;
use std::{path::PathBuf, time::Instant};
use winit::{
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    keyboard::ModifiersState,
};

pub(crate) fn run(initial: Option<Command>) -> Result<()> {
    #[cfg(target_os = "windows")]
    unsafe {
        windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
    }

    let mut builder = EventLoop::<Event>::with_user_event();
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        builder.with_activation_policy(ActivationPolicy::Accessory);
    }

    let el = builder.build()?;
    el.set_control_flow(ControlFlow::Wait);
    let proxy = el.create_proxy();
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    let Some(_instance) =
        instance::Instance::acquire(initial.unwrap_or(Command::Settings), proxy.clone())?
    else {
        return Ok(());
    };

    let mut app = App::new(proxy, initial)?;
    el.run_app(&mut app)?;
    Ok(())
}

struct App {
    proxy: EventLoopProxy<Event>,
    initial: Option<Command>,
    initialized: bool,

    tray: Option<TrayIcon>,
    keys: Option<NativeKeys>,
    #[cfg(target_os = "linux")]
    portal: Option<tokio::sync::mpsc::UnboundedSender<()>>,
    labels: [String; SHORTCUT_COUNT],
    recording: Option<ShortcutEdit>,
    binding_errors: [Option<String>; SHORTCUT_COUNT],

    settings: Settings,
    config: PathBuf,
    #[cfg(target_os = "linux")]
    access_required: bool,

    ui: Option<WindowUi>,
    editor: Option<Editor>,
    busy: bool,
    #[cfg(windows)]
    picker: picker::Picker,
    #[cfg(windows)]
    next_picker_id: u64,
    #[cfg(windows)]
    gif: recording::Recording,
    #[cfg(any(windows, target_os = "macos"))]
    video: Option<crate::video::Session>,
    #[cfg(any(windows, target_os = "macos"))]
    next_recording_id: u64,

    pointer: Point,
    pressed: bool,
    modifiers: ModifiersState,
    notice: String,
    timing: Option<Instant>,
    trace_capture_started: Option<u64>,
}

impl App {
    fn new(proxy: EventLoopProxy<Event>, initial: Option<Command>) -> Result<Self> {
        let config = Settings::location()?;
        let settings = Settings::load(&config)?;

        Ok(Self {
            proxy,
            initialized: false,
            initial,
            tray: None,
            keys: None,
            #[cfg(target_os = "linux")]
            portal: None,
            labels: std::array::from_fn(|_| "Не назначено".into()),
            recording: None,
            binding_errors: Default::default(),
            settings,
            config,
            #[cfg(target_os = "linux")]
            access_required: false,
            ui: None,
            editor: None,
            busy: false,
            #[cfg(windows)]
            picker: picker::Picker::Idle,
            #[cfg(windows)]
            next_picker_id: 0,
            #[cfg(windows)]
            gif: recording::Recording::Idle,
            #[cfg(any(windows, target_os = "macos"))]
            video: None,
            #[cfg(any(windows, target_os = "macos"))]
            next_recording_id: 0,
            pointer: Point::default(),
            pressed: false,
            modifiers: ModifiersState::empty(),
            notice: String::new(),
            timing: None,
            trace_capture_started: None,
        })
    }

    fn notice(&mut self, el: &ActiveEventLoop, message: String) {
        eprintln!("{message}");
        self.notice = message;

        if self.ui.is_none() {
            self.show_settings(el);
        } else {
            self.redraw();
        }
    }

    fn redraw(&mut self) {
        if let Some(ui) = &mut self.ui {
            if let Some(trace) = &mut ui.trace {
                trace.redraw_requested();
            }
            ui.window.request_redraw();
        }
    }

    fn show_settings(&mut self, el: &ActiveEventLoop) {
        if self.ui.is_none() {
            match WindowUi::new(el, None) {
                Ok(ui) => self.ui = Some(ui),
                Err(e) => {
                    eprintln!("{e:#}");
                    return;
                }
            }
        }

        if let Some(ui) = &self.ui {
            ui.window.focus_window();
            ui.window.request_redraw();
        }
    }

    fn close(&mut self) {
        #[cfg(windows)]
        if matches!(self.gif, recording::Recording::Selecting(_)) {
            self.gif = recording::Recording::Idle;
        }
        self.ui = None;
        self.editor = None;
        self.pressed = false;
        self.recording = None;
        self.notice.clear();
        self.modifiers = ModifiersState::empty();
    }

    fn draw(&mut self) -> Result<()> {
        let Some(ui) = &mut self.ui else {
            return Ok(());
        };

        if let Some(editor) = &self.editor {
            ui.present_editor(editor, &self.notice)?;
        } else {
            let path = self
                .settings
                .folder()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "Выберите папку".into());

            let notice = self.notice.as_str();
            #[cfg(target_os = "linux")]
            let notice = if notice.is_empty() && capture::is_wayland() && self.portal.is_none() {
                "Назначьте команды в настройках клавиатуры рабочего стола."
            } else {
                notice
            };

            let can_bind = self.keys.is_some();
            #[cfg(target_os = "linux")]
            let can_bind = can_bind || self.portal.is_some();
            #[cfg(any(windows, target_os = "macos"))]
            ui.set_audio(self.settings.audio);
            ui.present_settings(
                &path,
                &self.labels,
                self.recording.as_ref().map(ShortcutEdit::label),
                can_bind,
                &self.binding_errors,
                notice,
            )?;
        }

        if self.editor.is_some()
            && let Some(start) = self.timing.take()
        {
            eprintln!("area-ready-ms {:.2}", start.elapsed().as_secs_f64() * 1000.);
        }

        Ok(())
    }
}
