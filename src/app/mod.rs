mod capture;
mod commands;
mod events;
mod input;
mod menu;
#[cfg(windows)]
mod picker;
#[cfg(any(windows, target_os = "macos"))]
mod placement;
mod preferences;
#[cfg(any(windows, target_os = "macos"))]
mod recording;
#[cfg(any(windows, target_os = "macos"))]
mod result;
mod shortcuts;

use events::Event;
use shortcuts::ShortcutEdit;

#[cfg(target_os = "linux")]
use crate::capture::is_wayland;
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

pub(crate) fn run(initial: Option<Command>, background: bool) -> Result<()> {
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
        builder
            .with_activation_policy(ActivationPolicy::Accessory)
            .with_activate_ignoring_other_apps(false);
    }

    let el = builder.build()?;
    el.set_control_flow(ControlFlow::Wait);
    let proxy = el.create_proxy();
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    let Some(_instance) = instance::Instance::acquire(
        initial.unwrap_or(Command::Settings),
        {
            let proxy = proxy.clone();
            move |command| proxy.send_event(Event::Command(command)).is_ok()
        },
        background,
    )?
    else {
        return Ok(());
    };

    #[cfg(target_os = "macos")]
    let Some(_instance) = crate::instance::Instance::acquire()? else {
        return Ok(());
    };
    let mut app = App::new(proxy, initial)?;
    app.background = background;
    el.run_app(&mut app)?;
    Ok(())
}

struct App {
    proxy: EventLoopProxy<Event>,
    initial: Option<Command>,
    initialized: bool,
    background: bool,
    settings_page: crate::window::SettingsPage,
    #[cfg(any(windows, target_os = "macos"))]
    results: result::Results,
    #[cfg(any(windows, target_os = "macos"))]
    menu_state: menu::State,

    tray: Option<TrayIcon>,
    keys: Option<NativeKeys>,
    #[cfg(target_os = "linux")]
    portal: Option<tokio::sync::mpsc::UnboundedSender<()>>,
    labels: [String; SHORTCUT_COUNT],
    shortcut_edit: Option<ShortcutEdit>,
    binding_errors: [Option<String>; SHORTCUT_COUNT],

    settings: Settings,
    config: PathBuf,
    #[cfg(target_os = "linux")]
    access_required: bool,

    ui: Option<WindowUi>,
    editor: Option<Editor>,
    capture: capture::Operation,
    #[cfg(windows)]
    picker: picker::Picker,
    #[cfg(windows)]
    next_picker_id: u64,
    #[cfg(any(windows, target_os = "macos"))]
    active_recording: recording::Recording,
    #[cfg(any(windows, target_os = "macos"))]
    next_recording_id: u64,

    pointer: Point,
    pressed: bool,
    modifiers: ModifiersState,
    notice: String,
    timing: Option<Instant>,
}

impl App {
    fn new(proxy: EventLoopProxy<Event>, initial: Option<Command>) -> Result<Self> {
        let config = Settings::location()?;
        let settings = Settings::load(&config)?;

        Ok(Self {
            proxy,
            initialized: false,
            background: false,
            settings_page: Default::default(),
            #[cfg(any(windows, target_os = "macos"))]
            results: Default::default(),
            #[cfg(any(windows, target_os = "macos"))]
            menu_state: Default::default(),
            initial,
            tray: None,
            keys: None,
            #[cfg(target_os = "linux")]
            portal: None,
            labels: std::array::from_fn(|_| "Не назначено".into()),
            shortcut_edit: None,
            binding_errors: Default::default(),
            settings,
            config,
            #[cfg(target_os = "linux")]
            access_required: false,
            ui: None,
            editor: None,
            capture: Default::default(),
            #[cfg(windows)]
            picker: picker::Picker::Idle,
            #[cfg(windows)]
            next_picker_id: 0,
            #[cfg(any(windows, target_os = "macos"))]
            active_recording: recording::Recording::Idle,
            #[cfg(any(windows, target_os = "macos"))]
            next_recording_id: 0,
            pointer: Point::default(),
            pressed: false,
            modifiers: ModifiersState::empty(),
            notice: String::new(),
            timing: None,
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
                Ok(mut ui) => {
                    self.prepare_preferences(&mut ui);
                    self.ui = Some(ui);
                }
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
        self.ui = None;
        self.editor = None;
        self.pressed = false;
        self.shortcut_edit = None;
        self.notice.clear();
        self.modifiers = ModifiersState::empty();
    }

    fn draw(&mut self) -> Result<()> {
        let Some(ui) = &mut self.ui else {
            return Ok(());
        };

        ui.theme = self.settings.theme;
        if let Some(editor) = &mut self.editor {
            #[cfg(any(windows, target_os = "macos"))]
            {
                editor.audio = self.settings.audio;
                editor.highlight_cursor = self.settings.highlight_cursor;
                editor.show_cursor = self.settings.show_cursor;
            }
            ui.present_editor(editor, &self.notice)?;
        } else {
            let path = self
                .settings
                .folder()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "Выберите папку".into());

            let notice = self.notice.as_str();
            #[cfg(target_os = "linux")]
            let notice = if notice.is_empty() && is_wayland() && self.portal.is_none() {
                "Назначьте команды в настройках клавиатуры рабочего стола."
            } else {
                notice
            };

            let can_bind = self.keys.is_some();
            #[cfg(target_os = "linux")]
            let can_bind = can_bind || self.portal.is_some();
            #[cfg(any(windows, target_os = "macos"))]
            ui.set_recording_cursor(self.active_recording.cursor());
            ui.present_settings(
                &self.settings,
                &path,
                &self.labels,
                self.shortcut_edit.as_ref().map(ShortcutEdit::label),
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
