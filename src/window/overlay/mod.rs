mod badge;
mod buttons;
mod field;
mod layout;
mod messages;
mod paint;
mod palette;
mod patch;
mod redraw;

use super::{
    Action, WindowUi,
    background::{Background, BackgroundUpdate},
    controls::{Group, Interaction, Target, target_at},
    damage::{Damage, pixel_bounds},
    surface::FrameUpdate,
    toolbar::{Toolbar, ToolbarIcons, place},
    widgets::{LIGHT, fill_rect, outline, rgb},
};
use crate::{
    editor::{CaptureMode, Editor, Handle, View},
    graphics::fonts::Fonts,
    model::Point,
};
use anyhow::{Context, Result};
use badge::{SizeBadge, SizeDigits};
use buttons::paint_panel;
use field::Field;
use messages::{Notice, Tooltip};
use palette::PaletteLayout;
use patch::Patch;
use std::time::Instant;
#[cfg(test)]
use tiny_skia::Color;
use tiny_skia::{IntRect, Pixmap, Rect};
use winit::dpi::{PhysicalPosition, PhysicalSize};

#[cfg(test)]
mod tests;

#[cfg(test)]
use patch::shade_pixels;

impl WindowUi {
    pub(crate) fn editor_focus(&self) -> Option<Action> {
        self.interaction.focus
    }

    pub fn present_editor(&mut self, editor: &Editor, notice: &str) -> Result<()> {
        self.present_editor_with(editor, notice, || {})
    }

    pub(crate) fn present_editor_with(
        &mut self,
        editor: &Editor,
        notice: &str,
        composed: impl FnOnce(),
    ) -> Result<()> {
        if let Some(trace) = &mut self.trace {
            trace.composition_started();
        }
        let preview_presented = std::mem::take(&mut self.preview_presented);
        let prepared = self
            .trace
            .as_ref()
            .map(|_| super::interaction_trace::ticks());
        self.prepare()?;
        if let Some(trace) = &mut self.trace
            && let Some(started) = prepared
        {
            trace.stage("canvas", started, super::interaction_trace::ticks());
        }
        let now = Instant::now();
        self.preview.light = !self.theme.dark(self.window.theme());
        self.preview.awaiting_fonts = !self.fonts.ready();
        #[cfg(any(windows, target_os = "macos"))]
        if self.preview.stop_keys != self.stop_keys {
            self.preview.stop_keys.clone_from(&self.stop_keys);
        }
        let damage = self.preview.render_with_controls(
            &mut self.canvas,
            &mut self.fonts,
            editor,
            &mut self.hits,
            FrameOptions {
                notice,
                scale: self.window.scale_factor(),
                controls: &mut self.interaction,
                pointer: self.pointer,
                now,
            },
        )?;
        self.control_update_at = self.interaction.next_update(now, true);
        if let Some(layout) = &self.preview.layout {
            let mut field = layout.text.as_ref();
            if let Some(palette) = &layout.palette
                && palette.focused
            {
                field = Some(&palette.hex);
            }
            if let Some(field) = field {
                let bounds = field.bounds;
                self.window.set_ime_cursor_area(
                    PhysicalPosition::new(bounds.left() as i32, bounds.top() as i32),
                    PhysicalSize::new(bounds.width() as u32, bounds.height() as u32),
                );
            }
        }
        composed();
        Self::present_pixels(
            &mut self.surface,
            &self.window,
            &self.canvas,
            if !preview_presented {
                FrameUpdate::Full("preview_invalidated")
            } else if damage.full {
                FrameUpdate::Full("full_composition")
            } else {
                FrameUpdate::Partial(&damage.regions)
            },
            &mut self.output_history,
            self.trace.as_mut(),
        )?;
        self.preview_presented = true;
        Ok(())
    }

    pub(crate) fn text_index_at(&mut self, point: Point) -> Option<usize> {
        let field = self.preview.layout.as_ref()?.text.as_ref()?;
        Some(field.index_at(point.x, &mut self.fonts))
    }

    pub(crate) fn hex_index_at(&mut self, point: Point) -> Option<usize> {
        let palette = self.preview.layout.as_ref()?.palette.as_ref()?;
        Some(palette.hex.index_at(point.x, &mut self.fonts))
    }
}

struct FrameOptions<'a> {
    notice: &'a str,
    scale: f64,
    controls: &'a mut Interaction,
    pointer: Option<Point>,
    now: Instant,
}

#[derive(Default)]
pub(super) struct Preview {
    background: Background,
    layout: Option<Layout>,
    icons: ToolbarIcons,
    patch: Vec<u8>,
    light: bool,
    stop_keys: [Option<String>; 2],
    awaiting_fonts: bool,
    digits: Option<SizeDigits>,
}

impl Preview {
    #[cfg(test)]
    fn buttons(&self) -> impl Iterator<Item = &super::toolbar::Button> {
        self.layout
            .iter()
            .flat_map(|layout| layout.toolbar.buttons())
    }

    #[cfg(test)]
    fn render(
        &mut self,
        canvas: &mut Pixmap,
        fonts: &mut Fonts,
        editor: &Editor,
        notice: &str,
        scale: f64,
    ) -> Result<Damage> {
        self.render_with_controls(
            canvas,
            fonts,
            editor,
            &mut Vec::new(),
            FrameOptions {
                notice,
                scale,
                controls: &mut Interaction::default(),
                pointer: None,
                now: Instant::now(),
            },
        )
    }

    fn render_with_controls(
        &mut self,
        canvas: &mut Pixmap,
        fonts: &mut Fonts,
        editor: &Editor,
        targets: &mut Vec<Target>,
        FrameOptions {
            notice,
            scale,
            controls,
            pointer,
            now,
        }: FrameOptions<'_>,
    ) -> Result<Damage> {
        let size = (canvas.width(), canvas.height());
        let window = IntRect::from_xywh(0, 0, size.0, size.1).context("Window is too large")?;
        let view = View::fit(&editor.frame.pixels, size.0, size.1);
        let update = self.background.update(editor, fonts, view, size, scale)?;
        let mut layout = Layout::new(editor, view, window, scale as f32);
        layout.dark = !self.light;
        if !notice.is_empty() {
            layout.notice = Notice::new(&layout, notice, fonts);
        }
        if let Some(size) = &mut layout.size
            && !self.awaiting_fonts
        {
            if self
                .digits
                .as_ref()
                .is_none_or(|digits| digits.scale != layout.scale)
            {
                self.digits = SizeDigits::new(fonts, layout.scale);
            }
            size.system_font = self.digits.is_some();
        }
        targets.clear();
        targets.extend(layout.targets());
        layout.update_controls(controls, targets, pointer, now, fonts, &self.stop_keys);
        if editor.waiting_for_selection()
            && layout.tooltip.is_none()
            && let Some(point) = pointer
        {
            layout.tooltip = Tooltip::selection_hint(point, &layout, fonts, editor.after_selection);
        }
        self.icons.update(&layout.toolbar, layout.dark);
        let base = if editor.mode == CaptureMode::Snapshot {
            self.background.image(editor)
        } else {
            // Keep the annotated background intact for a return to the snapshot.
            self.background.source(editor)
        };
        let content = Content {
            editor,
            view,
            source: self.background.source(editor),
            icons: &self.icons,
            digits: self.digits.as_ref(),
        };
        let mut damage = Damage::default();

        if let Some(previous) = &self.layout
            && !matches!(update, BackgroundUpdate::Rebuilt)
            && previous.dark == layout.dark
        {
            layout.add_damage(previous, &mut damage);
            if let BackgroundUpdate::Updated(bounds) = update {
                damage.add(pixel_bounds(bounds, window));
            }
            damage.prefer_full(window);
        } else {
            damage.full = true;
        }

        layout.redraw(canvas, fonts, &content, &damage, base, &mut self.patch)?;

        self.layout = Some(layout);
        Ok(damage)
    }
}

struct Layout {
    window: IntRect,
    scale: f32,
    selection: Option<Rect>,
    handles: [Option<Rect>; 8],
    size: Option<SizeBadge>,
    toolbar: Toolbar,
    dark: bool,
    mode: CaptureMode,
    draft: Option<(u64, Rect)>,
    text: Option<Field>,
    palette: Option<PaletteLayout>,
    notice: Option<Notice>,
    tooltip: Option<Tooltip>,
}

struct Content<'a> {
    editor: &'a Editor,
    view: View,
    source: &'a Pixmap,
    icons: &'a ToolbarIcons,
    digits: Option<&'a SizeDigits>,
}
