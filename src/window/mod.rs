mod background;
mod damage;
pub(crate) mod interaction_trace;
mod overlay;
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
use softbuffer::Surface;
use std::rc::Rc;
use tiny_skia::{Pixmap, Rect};
use winit::{
    dpi::LogicalSize,
    event_loop::ActiveEventLoop,
    window::{CursorIcon, CustomCursor, Window, WindowLevel},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Edit(EditAction),
    #[cfg(windows)]
    Copy,
    Save,
    Close,
    TextField,
    Palette(PaletteAction),
    Folder,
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
    hits: Vec<(Rect, Action)>,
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
    let crate::model::Display::Origin(x, y) = frame
        .display
        .as_ref()
        .context("Не удалось определить положение дисплея")?;

    // Fullscreen placement can move the overlay to the primary display.
    // Use the physical bounds of the GDI source, including negative origins.
    Ok(attrs
        .with_position(PhysicalPosition::new(*x, *y))
        .with_inner_size(PhysicalSize::new(
            frame.pixels.width(),
            frame.pixels.height(),
        ))
        .with_resizable(false)
        .with_decorations(false))
}

impl WindowUi {
    pub(crate) fn preload_editor_fonts(scale: f32) -> Fonts {
        Fonts::preload(["#0123456789ABCDEF"], 14. * scale)
    }

    pub fn new(el: &ActiveEventLoop, editor: Option<&Editor>) -> Result<Self> {
        let mut attrs = Window::default_attributes()
            .with_title("Liveshot · Настройки")
            .with_inner_size(LogicalSize::new(560., 400.))
            .with_min_inner_size(LogicalSize::new(520., 380.));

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
                    attrs = attrs
                        .with_decorations(false)
                        .with_fullscreen(Some(winit::window::Fullscreen::Borderless(target)));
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
        let mut ui = Self::from_window(window)?;
        if editor.is_some() {
            ui.set_cursor(CursorIcon::Crosshair);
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

    pub(crate) fn hit_bounds(&self, action: Action) -> Option<Rect> {
        self.hits
            .iter()
            .rev()
            .find(|(_, candidate)| *candidate == action)
            .map(|(bounds, _)| *bounds)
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

fn hit(hits: &[(Rect, Action)], p: Point) -> Option<Action> {
    hits.iter()
        .rev()
        .find(|(r, _)| p.x >= r.left() && p.x < r.right() && p.y >= r.top() && p.y < r.bottom())
        .map(|(_, action)| *action)
}
