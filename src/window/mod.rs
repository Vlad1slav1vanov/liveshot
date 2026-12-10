mod background;
mod controls;
mod damage;
pub(crate) mod interaction_trace;
#[cfg(any(test, windows, target_os = "macos"))]
pub(crate) mod live_recording;
mod overlay;
#[cfg(windows)]
pub(crate) mod picker;
mod settings;
mod surface;
mod toolbar;
mod widgets;

#[cfg(all(test, windows))]
pub(crate) use toolbar::tool_center;

use crate::{
    editor::{EditAction, Editor, View},
    fonts::Fonts,
    model::{Command, Point},
};
#[cfg(windows)]
use anyhow::Context;
use anyhow::Result;
use controls::{Interaction, Target, hit, target_at};
pub(crate) use controls::{KeyOutcome, Press};
pub(crate) use settings::SettingsPage;
use softbuffer::Surface;
use std::{rc::Rc, time::Instant};
use tiny_skia::{Pixmap, Rect};
use winit::keyboard::NamedKey;
use winit::{
    dpi::LogicalSize,
    event_loop::ActiveEventLoop,
    window::{CursorIcon, CustomCursor, Window, WindowLevel},
};

const MIN_SETTINGS_HEIGHT: f64 = if cfg!(windows) {
    502.
} else if cfg!(target_os = "macos") {
    440.
} else {
    380.
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Edit(EditAction),
    #[cfg(windows)]
    Copy,
    Save,
    #[cfg(any(windows, target_os = "macos"))]
    StartRecording,
    #[cfg(any(windows, target_os = "macos"))]
    RecordVideo,
    Close,
    TextField,
    PanelBackground,
    Palette(PaletteAction),
    Folder,
    Tab(SettingsPage),
    ScrollPath(bool),
    Key(usize),
    Command(Command),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteAction {
    Shade,
    Hue,
    Preset(usize),
    Hex,
    Background,
}

pub struct WindowUi {
    pub window: Rc<Window>,
    surface: Surface<Rc<Window>, Rc<Window>>,
    canvas: Pixmap,
    preview: overlay::Preview,
    preview_presented: bool,
    output_history: surface::OutputHistory,
    pub(crate) trace: Option<interaction_trace::Trace>,
    hits: Vec<Target>,
    interaction: Interaction,
    settings_view: settings::SettingsView,
    pub(crate) pointer: Option<Point>,
    pub(crate) control_update_at: Option<Instant>,
    cursor: Option<CursorIcon>,
    pipette: Option<CustomCursor>,
    pub fonts: Fonts,
}

#[cfg(windows)]
pub(crate) fn capture_attributes(
    attrs: winit::window::WindowAttributes,
    frame: &crate::model::Capture,
) -> Result<winit::window::WindowAttributes> {
    use winit::dpi::{PhysicalPosition, PhysicalSize};
    let (x, y) = match frame
        .display
        .as_ref()
        .context("Не удалось определить положение дисплея")?
    {
        crate::model::Display::Windows(display) => {
            let (_, _, [x, y, _, _]) = display.identity();
            (x, y)
        }
        crate::model::Display::Origin(x, y) => (*x, *y),
    };

    // Fullscreen placement can move the overlay to the primary display.
    // Use the physical bounds of the GDI source, including negative origins.
    Ok(attrs
        .with_position(PhysicalPosition::new(x, y))
        .with_inner_size(PhysicalSize::new(
            frame.pixels.width(),
            frame.pixels.height(),
        ))
        .with_resizable(false)
        .with_decorations(false))
}

fn selection_pointer(window: &Window, frame: &crate::model::Capture) -> Option<Point> {
    let size = window.inner_size();
    #[cfg(target_os = "macos")]
    {
        let crate::model::Display::Mac(id) = frame.display.as_ref()?;
        crate::capture::mac_cursor_on_display(*id, size.width, size.height)
    }
    #[cfg(not(target_os = "macos"))]
    {
        frame.display.as_ref()?;
        #[cfg(windows)]
        let (x, y) = crate::capture::physical_cursor().ok()?;
        #[cfg(target_os = "linux")]
        let (x, y) = crate::capture::x11_cursor().ok()?;
        let origin = window.inner_position().ok()?;
        let (x, y) = (x - origin.x, y - origin.y);
        ((0..i64::from(size.width)).contains(&i64::from(x))
            && (0..i64::from(size.height)).contains(&i64::from(y)))
        .then(|| Point::new(x as f32, y as f32))
    }
}

impl WindowUi {
    pub(crate) fn preload_editor_fonts(scale: f32) -> Fonts {
        Fonts::preload(["#0123456789ABCDEF"], 14. * scale)
    }

    pub fn new(el: &ActiveEventLoop, editor: Option<&Editor>) -> Result<Self> {
        let mut attrs = Window::default_attributes()
            .with_title("Liveshot · Настройки")
            .with_inner_size(LogicalSize::new(560., MIN_SETTINGS_HEIGHT + 20.))
            .with_min_inner_size(LogicalSize::new(520., MIN_SETTINGS_HEIGHT));

        if let Some(editor) = editor {
            attrs = Window::default_attributes()
                .with_title("Liveshot · Область")
                .with_window_level(WindowLevel::AlwaysOnTop);
            if editor.frame.selected {
                let w = editor.frame.pixels.width().clamp(580, 1100);
                let h = editor.frame.pixels.height().clamp(320, 800);
                attrs = attrs.with_inner_size(LogicalSize::new(w, h));
            } else {
                #[cfg(windows)]
                {
                    attrs = capture_attributes(attrs, &editor.frame)?;
                }
                #[cfg(not(windows))]
                {
                    let target = editor.frame.display.as_ref().and_then(|display| {
                        el.available_monitors().find(|monitor| match display {
                            #[cfg(target_os = "linux")]
                            crate::model::Display::Origin(x, y) => {
                                monitor.position() == winit::dpi::PhysicalPosition::new(*x, *y)
                            }
                            #[cfg(target_os = "macos")]
                            crate::model::Display::Mac(id) => {
                                use winit::platform::macos::MonitorHandleExtMacOS;
                                monitor.native_id() == *id
                            }
                        })
                    });
                    #[cfg(target_os = "linux")]
                    {
                        attrs = attrs
                            .with_decorations(false)
                            .with_fullscreen(Some(winit::window::Fullscreen::Borderless(target)));
                    }
                    #[cfg(target_os = "macos")]
                    {
                        let monitor = target
                            .ok_or_else(|| anyhow::anyhow!("Монитор выделения недоступен"))?;
                        // AppKit places new windows in global points even when the
                        // current screen and the capture screen have different scales.
                        let scale = monitor.scale_factor();
                        attrs = attrs
                            .with_decorations(false)
                            .with_resizable(false)
                            .with_position(monitor.position().to_logical::<f64>(scale))
                            .with_inner_size(monitor.size().to_logical::<f64>(scale));
                    }
                }
            }
        }
        #[cfg(windows)]
        if attrs.decorations {
            use winit::{
                platform::windows::{IconExtWindows, WindowAttributesExtWindows},
                window::Icon,
            };
            let icon = Icon::from_resource(crate::icons::APP, None)?;
            attrs = attrs
                .with_window_icon(Some(icon.clone()))
                .with_taskbar_icon(Some(icon));
        }
        #[cfg(target_os = "linux")]
        {
            use winit::platform::wayland::WindowAttributesExtWayland;
            attrs =
                WindowAttributesExtWayland::with_name(attrs, crate::portals::APP_ID, "liveshot");
            if attrs.decorations {
                let (rgba, width, height) =
                    crate::icons::png_rgba(include_bytes!("../../assets/icons/liveshot.png"))?;
                attrs = attrs
                    .with_window_icon(Some(winit::window::Icon::from_rgba(rgba, width, height)?));
            }
        }

        let trace = editor.and_then(|_| interaction_trace::Trace::from_env());
        let window = el.create_window(attrs)?;
        #[cfg(windows)]
        if editor.is_some_and(|editor| editor.gif_selection) {
            surface::disable_capture_transitions(&window)?;
        }
        let mut ui = Self::from_window(window)?;
        #[cfg(target_os = "macos")]
        if editor.is_some_and(|editor| !editor.frame.selected) {
            // Cover the source display in its current Space so recording can start
            // on the same desktop immediately after the editor disappears.
            use winit::platform::macos::WindowExtMacOS;
            ui.window.set_simple_fullscreen(true);
        }
        if let Some(editor) = editor {
            ui.set_cursor(CursorIcon::Crosshair);
            if editor.waiting_for_selection() {
                ui.pointer = selection_pointer(&ui.window, &editor.frame);
            }
        }
        ui.trace = trace;
        Ok(ui)
    }

    pub fn view(&self, editor: &Editor) -> View {
        let size = self.window.inner_size();
        View::fit(&editor.frame.pixels, size.width.max(1), size.height.max(1))
    }

    pub fn hit(&self, p: Point) -> Option<Action> {
        hit(&self.hits, p)
    }

    pub(crate) fn move_pointer(&mut self, point: Point, editor: bool) -> bool {
        if self.pointer == Some(point) {
            return false;
        }
        self.pointer = Some(point);
        self.interaction
            .pointer_moved(target_at(&self.hits, point), Instant::now(), editor)
    }

    pub(crate) fn pointer_left(&mut self) {
        self.pointer = None;
        self.interaction.pointer_moved(None, Instant::now(), true);
    }

    pub(crate) fn canvas_active(&mut self, active: bool) {
        self.interaction.canvas_active(active);
        if active {
            self.control_update_at = None;
        }
    }

    pub(crate) fn pointer_press(&mut self) -> Press {
        let target = self.pointer.and_then(|point| target_at(&self.hits, point));
        self.interaction.pointer_moved(target, Instant::now(), true);
        self.interaction.press(target)
    }

    pub(crate) fn pointer_release(&mut self) -> Option<Action> {
        self.interaction
            .release(self.pointer.and_then(|point| hit(&self.hits, point)))
    }

    pub(crate) fn cancel_press(&mut self) {
        self.interaction.cancel_press();
    }

    pub(crate) fn editor_key(
        &mut self,
        key: NamedKey,
        backwards: bool,
        repeat: bool,
    ) -> KeyOutcome {
        controls::editor_key(&self.hits, &mut self.interaction, key, backwards, repeat)
    }

    pub(crate) fn hit_bounds(&self, action: Action) -> Option<Rect> {
        self.hits
            .iter()
            .rev()
            .find(|target| target.action == action)
            .map(|target| target.bounds)
    }

    pub(crate) fn set_cursor(&mut self, cursor: CursorIcon) {
        if self.cursor != Some(cursor) {
            self.window.set_cursor(cursor);
            self.cursor = Some(cursor);
        }
    }

    pub(crate) fn set_pipette_cursor(&mut self, el: &ActiveEventLoop) {
        if self.cursor.is_none() {
            return;
        }
        if self.pipette.is_none() {
            self.pipette = widgets::pipette().map(|image| el.create_custom_cursor(image));
        }
        if let Some(cursor) = &self.pipette {
            self.window.set_cursor(cursor.clone());
            self.cursor = None;
        } else {
            self.set_cursor(CursorIcon::Crosshair);
        }
    }

    fn scale(&self) -> f32 {
        self.window.scale_factor() as f32
    }
}

#[cfg(target_os = "macos")]
impl Drop for WindowUi {
    fn drop(&mut self) {
        use winit::platform::macos::WindowExtMacOS;
        self.window.set_simple_fullscreen(false);
    }
}
