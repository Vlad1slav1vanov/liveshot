mod field;
mod palette;
#[cfg(any(windows, target_os = "macos"))]
mod recording;

use super::{
    Action, WindowUi,
    background::{Background, BackgroundUpdate},
    controls::{Group, Interaction, Target, target_at},
    damage::{Damage, pixel_bounds, union},
    surface::FrameUpdate,
    toolbar::{Toolbar, ToolbarIcons},
    widgets::{LIGHT, fill_rect, outline, rgb},
};
use crate::{
    editor::{Editor, Handle, View},
    fonts::Fonts,
    model::Point,
};
use anyhow::{Context, Result};
use field::Field;
use palette::PaletteLayout;
use std::time::Instant;
use tiny_skia::{Color, IntRect, Pixmap, PixmapMut, Rect};
use winit::dpi::{PhysicalPosition, PhysicalSize};

#[cfg(test)]
mod tests;

impl WindowUi {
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
    notice: String,
    patch: Vec<u8>,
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
        targets.clear();
        targets.extend(layout.targets());
        layout.update_controls(controls, targets, pointer, now, fonts);
        self.icons.update(&layout.toolbar, scale as f32);
        let base = self.background.image(editor);
        let content = Content {
            editor,
            view,
            source: self.background.source(editor),
            icons: &self.icons,
            notice,
        };
        let mut damage = Damage::default();

        if let Some(previous) = &self.layout
            && !matches!(update, BackgroundUpdate::Rebuilt)
            && self.notice == notice
        {
            layout.add_damage(previous, &mut damage);
            if let BackgroundUpdate::Updated(bounds) = update {
                damage.add(pixel_bounds(bounds, window));
            }
            damage.prefer_full(window);
        } else {
            damage.full = true;
        }

        if damage.full {
            canvas.data_mut().copy_from_slice(base.data());
            layout.paint(
                &mut Patch {
                    pixels: canvas.as_mut(),
                    bounds: window,
                },
                fonts,
                &content,
            );
        } else {
            for &bounds in &damage.regions {
                let width_bytes = bounds.width() as usize * 4;
                let stride = size.0 as usize * 4;
                let offset = bounds.top() as usize * stride + bounds.left() as usize * 4;
                let len = width_bytes * bounds.height() as usize;
                if self.patch.len() < len {
                    self.patch.resize(len, 0);
                }
                let bytes = &mut self.patch[..len];
                for (y, row) in bytes.chunks_exact_mut(width_bytes).enumerate() {
                    let start = offset + y * stride;
                    row.copy_from_slice(&base.data()[start..start + width_bytes]);
                }
                let mut patch = Patch {
                    pixels: PixmapMut::from_bytes(bytes, bounds.width(), bounds.height())
                        .context("Invalid repaint bounds")?,
                    bounds,
                };
                layout.paint(&mut patch, fonts, &content);
                for (y, row) in bytes.chunks_exact(width_bytes).enumerate() {
                    let start = offset + y * stride;
                    canvas.data_mut()[start..start + width_bytes].copy_from_slice(row);
                }
            }
        }

        self.layout = Some(layout);
        if self.notice != notice {
            self.notice.clear();
            self.notice.push_str(notice);
        }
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
    #[cfg(any(windows, target_os = "macos"))]
    recording: Option<recording::Controls>,
    draft: Option<(u64, Rect)>,
    text: Option<Field>,
    palette: Option<PaletteLayout>,
    tooltip: Option<Tooltip>,
}

struct Content<'a> {
    editor: &'a Editor,
    view: View,
    source: &'a Pixmap,
    icons: &'a ToolbarIcons,
    notice: &'a str,
}

impl Layout {
    fn new(editor: &Editor, view: View, window: IntRect, scale: f32) -> Self {
        let selection = editor.rect.and_then(|rect| {
            let start = view.screen(Point::new(rect.left() as f32, rect.top() as f32));
            let end = view.screen(Point::new(rect.right() as f32, rect.bottom() as f32));
            Rect::from_ltrb(start.x, start.y, end.x, end.y)
        });
        #[cfg(any(windows, target_os = "macos"))]
        let gif_selection = editor.gif_selection;
        #[cfg(not(any(windows, target_os = "macos")))]
        let gif_selection = false;
        let toolbar = if gif_selection {
            Toolbar::default()
        } else {
            Toolbar::layout(
                editor,
                selection,
                window.width() as f32,
                window.height() as f32,
                scale,
            )
        };
        let handles = Handle::ALL.map(|handle| {
            let at = view.screen(handle.center(editor.rect?));
            let radius = (4. * scale).round().max(2.);
            Rect::from_xywh(at.x - radius, at.y - radius, 2. * radius, 2. * radius)
        });
        let size = selection
            .zip(editor.rect)
            .and_then(|(selection, source)| SizeBadge::new(source, selection, window, scale));
        #[cfg(any(windows, target_os = "macos"))]
        let recording = if gif_selection {
            recording::Controls::new(
                window,
                scale,
                selection.is_some() && editor.selection_confirmed(),
                handles,
                size.as_ref().map(|size| size.bounds),
            )
        } else {
            None
        };
        let text = editor.text_field().and_then(|(point, value, edit, size)| {
            Field::caption(
                window,
                view.screen(point),
                value,
                edit,
                (size * view.scale).max(12. * scale),
            )
        });
        let palette = editor.palette.as_ref().and_then(|palette| {
            let color = toolbar
                .buttons()
                .find(|b| b.target.action == Action::Edit(crate::editor::EditAction::Color))?;
            PaletteLayout::new(palette, editor.color(), color.target.bounds, window, scale)
        });
        Self {
            window,
            scale,
            selection,
            handles,
            size,
            toolbar,
            #[cfg(any(windows, target_os = "macos"))]
            recording,
            draft: if text.is_some() {
                None
            } else {
                editor.draft_bounds(view.transform(), window.to_rect())
            },
            text,
            palette,
            tooltip: None,
        }
    }

    fn targets(&self) -> impl Iterator<Item = Target> + '_ {
        let targets = self
            .text
            .iter()
            .map(|field| Target::pointer(field.bounds, Action::TextField))
            .chain(self.toolbar.targets())
            .chain(self.palette.iter().flat_map(PaletteLayout::hits));
        #[cfg(any(windows, target_os = "macos"))]
        let targets = targets.chain(self.recording.iter().flat_map(recording::Controls::targets));
        targets
    }

    fn update_controls(
        &mut self,
        state: &mut Interaction,
        targets: &[Target],
        pointer: Option<Point>,
        now: Instant,
        fonts: &mut Fonts,
    ) {
        state.reconcile(targets);
        state.sync_hover(pointer.and_then(|point| target_at(targets, point)), now);
        for button in self.toolbar.slots.iter_mut().flatten() {
            button.visual = state.visual(button.target, now);
        }
        #[cfg(any(windows, target_os = "macos"))]
        if let Some(recording) = &mut self.recording {
            recording.update(state, now);
            return;
        }
        self.tooltip = state.tooltip(now).and_then(|action| {
            let target = targets
                .iter()
                .copied()
                .find(|target| target.enabled && target.action == action)?;
            Tooltip::new(target, self.window, self.scale, fonts)
        });
    }

    fn add_damage(&self, previous: &Self, damage: &mut Damage) {
        let clip = |rect: Rect| pixel_bounds(rect, self.window);
        if self.selection != previous.selection {
            let rounded = |rect: Rect| fill_bounds(rect, self.window);
            let pixel_aligned = [previous.selection, self.selection]
                .into_iter()
                .flatten()
                .all(|rect| {
                    [rect.left(), rect.right(), rect.top(), rect.bottom()]
                        .into_iter()
                        .all(|edge| edge.fract() == 0.)
                });
            if pixel_aligned {
                let old = previous.selection.and_then(rounded);
                let new = self.selection.and_then(rounded);
                damage.add_difference(old, new);
                damage.add_difference(new, old);
            } else {
                // At fractional scales the four independently rounded shades can overlap.
                for (old, new) in previous.shades().into_iter().zip(self.shades()) {
                    let old = old.and_then(rounded);
                    let new = new.and_then(rounded);
                    damage.add_difference(old, new);
                    damage.add_difference(new, old);
                }
            }

            for selection in [previous.selection, self.selection].into_iter().flatten() {
                for border in borders(selection, self.scale) {
                    damage.add(border.and_then(rounded));
                }
            }
        }
        if self.handles != previous.handles {
            for handle in self.handles.into_iter().chain(previous.handles).flatten() {
                damage.add(fill_bounds(handle, self.window));
            }
        }
        if self.size != previous.size {
            for size in [&self.size, &previous.size].into_iter().flatten() {
                damage.add(fill_bounds(size.bounds, self.window));
            }
        }
        for (old, new) in previous.toolbar.panels.into_iter().zip(self.toolbar.panels) {
            if old != new || previous.toolbar.radius != self.toolbar.radius {
                damage.add(old.and_then(clip));
                damage.add(new.and_then(clip));
            }
        }
        for (&old, &new) in previous.toolbar.slots.iter().zip(&self.toolbar.slots) {
            if old != new {
                damage.add(old.and_then(|button| clip(button.target.bounds)));
                damage.add(new.and_then(|button| clip(button.target.bounds)));
            }
        }
        #[cfg(any(windows, target_os = "macos"))]
        if self.recording != previous.recording {
            for controls in [&self.recording, &previous.recording].into_iter().flatten() {
                damage.add(clip(controls.bounds));
            }
        }
        if self.tooltip != previous.tooltip {
            for tooltip in [&previous.tooltip, &self.tooltip].into_iter().flatten() {
                damage.add(clip(tooltip.bounds));
            }
        }
        if self.draft != previous.draft {
            let bounds = [previous.draft, self.draft]
                .into_iter()
                .flatten()
                .map(|(_, bounds)| bounds)
                .reduce(union);
            damage.add(bounds.and_then(clip));
        }
        if self.text != previous.text {
            for text in [&self.text, &previous.text].into_iter().flatten() {
                damage.add(clip(text.bounds));
            }
        }
        if self.palette != previous.palette {
            for palette in [&self.palette, &previous.palette].into_iter().flatten() {
                damage.add(clip(palette.bounds));
            }
        }
    }

    fn shades(&self) -> [Option<Rect>; 4] {
        let w = self.window.width() as f32;
        let h = self.window.height() as f32;
        let Some(selection) = self.selection else {
            return [Some(self.window.to_rect()), None, None, None];
        };
        let (left, top, right, bottom) = (
            selection.left(),
            selection.top(),
            selection.right(),
            selection.bottom(),
        );
        [
            (0., 0., w, top),
            (0., bottom, w, h),
            (0., top, left, bottom),
            (right, top, w, bottom),
        ]
        .map(|(x0, y0, x1, y1)| Rect::from_ltrb(x0, y0, x1, y1))
    }

    fn paint(&self, patch: &mut Patch<'_>, fonts: &mut Fonts, content: &Content<'_>) {
        let Content {
            editor,
            source,
            view,
            icons,
            notice,
        } = *content;
        let draft_visible = self
            .draft
            .is_some_and(|(_, bounds)| patch.intersects(bounds));
        if draft_visible {
            editor.draw_draft(
                &mut patch.pixels,
                fonts,
                view.transform(),
                (patch.bounds.left(), patch.bounds.top()),
            );
        }
        let shades = self.shades();
        if editor.has_committed_marks() || draft_visible {
            for rect in shades.into_iter().flatten() {
                patch.restore(rect, source);
            }
        }
        for rect in shades {
            patch.shade(rect);
        }
        if !notice.is_empty() {
            let scale = self.scale;
            let w = self.window.width() as f32;
            let h = self.window.height() as f32;
            patch.fill(
                Rect::from_xywh(0., (h - 50. * scale).max(0.), w, 50. * scale),
                Color::from_rgba8(29, 35, 40, 255),
            );
            patch.label(
                fonts,
                Point::new(10. * scale, (h / scale - 48.).max(0.) * scale),
                notice,
                13. * scale,
            );
        }
        if let Some(selection) = self.selection {
            for (index, border) in borders(selection, self.scale).into_iter().enumerate() {
                if let Some(border) = border {
                    patch.dashes(border, index < 2, (5. * self.scale).round().max(2.) as i32);
                }
            }
        }
        for handle in self.handles.into_iter().flatten() {
            patch.fill(Some(handle), Color::from_rgba8(25, 30, 38, 255));
            patch.fill(handle.inset(1., 1.), Color::WHITE);
        }
        if let Some(size) = &self.size
            && patch.intersects(size.bounds)
        {
            size.paint(patch);
        }
        if let Some(text) = &self.text
            && patch.intersects(text.bounds)
        {
            text.paint(patch, fonts);
        }

        for panel in self.toolbar.panels.into_iter().flatten() {
            patch.rounded_rect(
                panel,
                self.toolbar.radius,
                Color::from_rgba8(32, 38, 48, 255),
            );
        }
        for (&button, icon) in self.toolbar.slots.iter().zip(icons.images()) {
            if let Some(button) = button
                && patch.intersects(button.target.bounds)
            {
                paint_toolbar_button(patch, button, icon, self.scale);
            }
        }
        #[cfg(any(windows, target_os = "macos"))]
        if let Some(recording) = &self.recording
            && patch.intersects(recording.bounds)
        {
            recording.paint(patch, fonts);
        }
        if let Some(palette) = &self.palette
            && patch.intersects(palette.bounds)
        {
            palette.paint(patch, fonts);
        }
        if let Some(tooltip) = &self.tooltip
            && patch.intersects(tooltip.bounds)
        {
            tooltip.paint(patch, fonts, self.scale);
        }
    }
}

fn paint_toolbar_button(
    patch: &mut Patch<'_>,
    button: super::toolbar::Button,
    icon: Option<&Pixmap>,
    scale: f32,
) {
    let bounds = button.target.bounds;
    let scale = scale.min(bounds.width() / 24.).min(bounds.height() / 24.);
    let visual = button.visual;
    let color = match (button.selected, visual.pressed) {
        (true, true) => [44, 99, 164],
        (true, false) => [48, 80, 119],
        (false, true) => [70, 87, 109],
        (false, false) => [32, 38, 48],
    };
    if button.selected || visual.pressed || visual.hover > 0 {
        let color = color.map(|channel| channel + ((u16::from(visual.hover) * 23) / 255) as u8);
        patch.rounded_rect(bounds, 5. * scale, rgb(color));
    }
    if button.selected {
        let marker = Rect::from_xywh(
            bounds.left() + 2. * scale,
            bounds.top() + 9. * scale,
            2. * scale,
            bounds.height() - 18. * scale,
        );
        patch.fill(marker, Color::from_rgba8(124, 191, 255, 255));
    }
    let center = Point::new(
        (bounds.left() + bounds.right()) / 2.,
        (bounds.top() + bounds.bottom()) / 2.,
    );
    if let Some(icon) = icon {
        patch.icon(
            icon,
            (
                (center.x - icon.width() as f32 / 2.).round() as i32,
                (center.y - icon.height() as f32 / 2.).round() as i32,
            ),
        );
    } else {
        match button.target.action {
            #[cfg(any(windows, target_os = "macos"))]
            Action::RecordVideo => {
                if let Some(dot) = Rect::from_xywh(
                    center.x - 7. * scale,
                    center.y - 7. * scale,
                    14. * scale,
                    14. * scale,
                ) {
                    patch.rounded_rect(dot, 7. * scale, rgb([242, 82, 82]));
                }
            }
            Action::Edit(crate::editor::EditAction::Color) => {
                if let Some(sample) = Rect::from_xywh(
                    center.x - 7. * scale,
                    center.y - 7. * scale,
                    14. * scale,
                    14. * scale,
                ) {
                    patch.rounded_rect(sample, 7. * scale, Color::WHITE);
                    if let Some(inner) = sample.inset(scale, scale) {
                        patch.rounded_rect(inner, 6. * scale, rgb(button.swatch));
                    }
                }
            }
            Action::Edit(crate::editor::EditAction::Width) => {
                let thickness = button.width * scale;
                if let Some(sample) = Rect::from_xywh(
                    center.x - 8. * scale,
                    center.y - thickness / 2.,
                    16. * scale,
                    thickness,
                ) {
                    patch.rounded_rect(sample, thickness / 2., Color::WHITE);
                }
            }
            _ => {}
        }
    }
    if visual.focused
        && let Some(r) = bounds.inset(2. * scale, 2. * scale)
    {
        let stroke = 2. * scale;
        let color = Color::from_rgba8(185, 225, 255, 255);
        for edge in outline(r, stroke) {
            patch.fill(edge, color);
        }
    }
}

#[derive(PartialEq)]
struct Tooltip {
    bounds: Rect,
    text: &'static str,
}

impl Tooltip {
    fn new(target: Target, window: IntRect, scale: f32, fonts: &mut Fonts) -> Option<Self> {
        use crate::editor::{EditAction as Edit, Tool};
        let text = match target.action {
            Action::Edit(Edit::Tool(Tool::Arrow)) => "Стрелка",
            Action::Edit(Edit::Tool(Tool::Box)) => "Прямоугольник",
            Action::Edit(Edit::Tool(Tool::Pen)) => "Перо",
            Action::Edit(Edit::Tool(Tool::Text)) => "Текст",
            Action::Edit(Edit::Color) => "Цвет",
            Action::Edit(Edit::Width) => "Толщина",
            Action::Edit(Edit::Undo) if cfg!(target_os = "macos") => "Отменить · ⌘Z",
            Action::Edit(Edit::Undo) => "Отменить · Ctrl+Z",
            #[cfg(windows)]
            Action::Copy => "Копировать",
            #[cfg(any(windows, target_os = "macos"))]
            Action::RecordVideo => "Записать",
            Action::Save if cfg!(target_os = "macos") => "Сохранить · ⌘S",
            Action::Save => "Сохранить · Ctrl+S",
            Action::Close => "Закрыть · Esc",
            _ => return None,
        };
        let w = window.width() as f32;
        let h = window.height() as f32;
        let width = (fonts.width(text, 13. * scale).ceil() + 16. * scale).min(w);
        let height = (25. * scale).min(h);
        let r = target.bounds;
        let gap = 8. * scale;
        let (x, y) = if target.group == Some(Group::Tools) {
            let x = if r.left() - gap >= width {
                r.left() - gap - width
            } else {
                r.right() + gap
            };
            (x, r.top() + (r.height() - height) / 2.)
        } else {
            let y = if r.top() - gap >= height {
                r.top() - gap - height
            } else {
                r.bottom() + gap
            };
            (r.left() + (r.width() - width) / 2., y)
        };
        let bounds = Rect::from_xywh(
            x.clamp(0., w - width).round(),
            y.clamp(0., h - height).round(),
            width.floor(),
            height.floor(),
        )?;
        Some(Self { bounds, text })
    }

    fn paint(&self, patch: &mut Patch<'_>, fonts: &mut Fonts, scale: f32) {
        patch.rounded_rect(self.bounds, 5. * scale, Color::from_rgba8(21, 28, 38, 255));
        if let Some(clip) = patch.local_bounds(Some(self.bounds)) {
            fonts.draw_clipped(
                &mut patch.pixels,
                Point::new(
                    (self.bounds.left() + 8. * scale).round() - patch.bounds.left() as f32,
                    (self.bounds.top() + 4. * scale).round() - patch.bounds.top() as f32,
                ),
                self.text,
                13. * scale,
                LIGHT,
                Some(clip),
            );
        }
    }
}

#[derive(PartialEq)]
struct SizeBadge {
    bounds: Rect,
    text: String,
    pixel: f32,
}

impl SizeBadge {
    fn new(source: IntRect, selection: Rect, window: IntRect, scale: f32) -> Option<Self> {
        let text = format!("{} × {}", source.width(), source.height());
        let pixel = (1.5 * scale).round().max(1.);
        let pad = 3. * pixel;
        let width = (4. * text.chars().count() as f32 - 1.) * pixel + 2. * pad;
        let height = 5. * pixel + 2. * pad;
        let gap = (8. * scale).round();
        let x = selection.left().min(window.width() as f32 - width).max(0.);
        let above = selection.top() - height - gap;
        let y = if above >= 0. {
            above
        } else {
            selection.top() + gap
        };
        let y = y.min(window.height() as f32 - height).max(0.);
        Some(Self {
            bounds: Rect::from_xywh(x.round(), y.round(), width, height)?,
            text,
            pixel,
        })
    }

    fn paint(&self, patch: &mut Patch<'_>) {
        // The size is available during the first drag while system fonts load.
        const DIGITS: [[u8; 5]; 10] = [
            [7, 5, 5, 5, 7],
            [2, 6, 2, 2, 7],
            [7, 1, 7, 4, 7],
            [7, 1, 7, 1, 7],
            [5, 5, 7, 1, 1],
            [7, 4, 7, 1, 7],
            [7, 4, 7, 5, 7],
            [7, 1, 2, 2, 2],
            [7, 5, 7, 5, 7],
            [7, 5, 7, 1, 7],
        ];
        patch.fill(Some(self.bounds), Color::from_rgba8(25, 30, 38, 255));
        let pixel = self.pixel;
        for (index, glyph) in self.text.chars().enumerate() {
            let rows = match glyph {
                '0'..='9' => DIGITS[glyph as usize - '0' as usize],
                '×' => [0, 5, 2, 5, 0],
                _ => continue,
            };
            let x = self.bounds.left() + (3. + 4. * index as f32) * pixel;
            let y = self.bounds.top() + 3. * pixel;
            for (row, bits) in rows.into_iter().enumerate() {
                for col in 0..3 {
                    if bits & (4 >> col) != 0 {
                        patch.fill(
                            Rect::from_xywh(
                                x + col as f32 * pixel,
                                y + row as f32 * pixel,
                                pixel,
                                pixel,
                            ),
                            Color::WHITE,
                        );
                    }
                }
            }
        }
    }
}

fn borders(selection: Rect, scale: f32) -> [Option<Rect>; 4] {
    let (left, top, right, bottom) = (
        selection.left(),
        selection.top(),
        selection.right(),
        selection.bottom(),
    );
    let thickness = scale.round().max(1.);
    let x = thickness.min(right - left);
    let y = thickness.min(bottom - top);
    [
        (left, top, right - left, y),
        (left, bottom - y, right - left, y),
        (left, top, x, bottom - top),
        (right - x, top, x, bottom - top),
    ]
    .map(|(x, y, w, h)| Rect::from_xywh(x, y, w, h))
}

struct Patch<'a> {
    pixels: PixmapMut<'a>,
    bounds: IntRect,
}

fn fill_bounds(rect: Rect, clip: IntRect) -> Option<IntRect> {
    rect.round()?.intersect(&clip)
}

impl Patch<'_> {
    fn icon(&mut self, icon: &Pixmap, at: (i32, i32)) {
        let Some(region) = IntRect::from_xywh(at.0, at.1, icon.width(), icon.height())
            .and_then(|bounds| bounds.intersect(&self.bounds))
        else {
            return;
        };
        let stride = self.pixels.width() as usize;
        for y in region.top()..region.bottom() {
            for x in region.left()..region.right() {
                let source =
                    4 * ((y - at.1) as usize * icon.width() as usize + (x - at.0) as usize);
                let target = 4
                    * ((y - self.bounds.top()) as usize * stride
                        + (x - self.bounds.left()) as usize);
                let source = &icon.data()[source..source + 4];
                let remaining = 255 - u16::from(source[3]);
                for (target, source) in self.pixels.data_mut()[target..target + 4]
                    .iter_mut()
                    .zip(source)
                {
                    *target =
                        (u16::from(*source) + (u16::from(*target) * remaining + 127) / 255) as u8;
                }
            }
        }
    }

    fn intersects(&self, rect: Rect) -> bool {
        rect.intersect(&self.bounds.to_rect()).is_some()
    }

    fn fill(&mut self, rect: Option<Rect>, color: Color) {
        if let Some(local) = self.local_bounds(rect) {
            fill_rect(&mut self.pixels, local.to_rect(), color);
        }
    }

    fn rounded_rect(&mut self, rect: Rect, radius: f32, color: Color) {
        let Some(bounds) = rect.round() else { return };
        let Some(region) = bounds.intersect(&self.bounds) else {
            return;
        };
        let radius = radius.min(bounds.width().min(bounds.height()) as f32 / 2.);
        let stride = self.pixels.width() as usize * 4;
        let pixels = self.pixels.data_mut();
        let [red, green, blue] =
            [color.red(), color.green(), color.blue()].map(|v| (v * 255.).round() as u16);
        let edge = |position: i32, start: i32, end: i32| {
            (radius - (position - start).min(end - 1 - position) as f32 - 0.5).max(0.)
        };
        // Evaluate corner coverage in window coordinates so cropping to a patch
        // does not change subpixel coverage or leave a seam at the crop boundary.
        for y in region.top()..region.bottom() {
            let start = (y - self.bounds.top()) as usize * stride
                + (region.left() - self.bounds.left()) as usize * 4;
            let end = start + region.width() as usize * 4;
            let dy = edge(y, bounds.top(), bounds.bottom());
            for (offset, pixel) in pixels[start..end]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .enumerate()
            {
                let dx = edge(region.left() + offset as i32, bounds.left(), bounds.right());
                let alpha = if dx == 0. || dy == 0. {
                    255
                } else {
                    ((radius + 0.5 - dx.hypot(dy)).clamp(0., 1.) * 255.).round() as u16
                };
                if alpha == 255 {
                    *pixel = [red as u8, green as u8, blue as u8, 255];
                    continue;
                }
                for (value, input) in pixel.iter_mut().zip([red, green, blue, 255]) {
                    *value =
                        ((input * alpha + u16::from(*value) * (255 - alpha) + 127) / 255) as u8;
                }
            }
        }
    }

    fn dashes(&mut self, rect: Rect, horizontal: bool, segment: i32) {
        let Some(border) = rect.round() else { return };
        let Some(region) = border.intersect(&self.bounds) else {
            return;
        };
        let stride = self.pixels.width() as usize * 4;
        let pixels = self.pixels.data_mut();
        for y in region.top()..region.bottom() {
            if !horizontal && (y - border.top()) / segment % 2 != 0 {
                continue;
            }
            let start = (y - self.bounds.top()) as usize * stride
                + (region.left() - self.bounds.left()) as usize * 4;
            let end = start + region.width() as usize * 4;
            for (i, pixel) in pixels[start..end]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .enumerate()
            {
                if !horizontal || (region.left() + i as i32 - border.left()) / segment % 2 == 0 {
                    *pixel = [255; 4];
                }
            }
        }
    }

    fn gradient(&mut self, rect: Rect, color: impl Fn(f32, f32) -> [u8; 3]) {
        let Some(bounds) = rect.round() else { return };
        let Some(region) = bounds.intersect(&self.bounds) else {
            return;
        };
        let stride = self.pixels.width() as usize * 4;
        let pixels = self.pixels.data_mut();
        let width = bounds.width().saturating_sub(1).max(1) as f32;
        let height = bounds.height().saturating_sub(1).max(1) as f32;
        for y in region.top()..region.bottom() {
            let start = (y - self.bounds.top()) as usize * stride
                + (region.left() - self.bounds.left()) as usize * 4;
            let end = start + region.width() as usize * 4;
            let fy = (y - bounds.top()) as f32 / height;
            for (i, pixel) in pixels[start..end]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .enumerate()
            {
                let fx = (region.left() + i as i32 - bounds.left()) as f32 / width;
                let [r, g, b] = color(fx, fy);
                *pixel = [r, g, b, 255];
            }
        }
    }

    fn shade(&mut self, rect: Option<Rect>) {
        let Some(rect) = self.local_bounds(rect) else {
            return;
        };
        let stride = self.pixels.width() as usize * 4;
        let offset = rect.left() as usize * 4;
        let width_bytes = rect.width() as usize * 4;
        let pixels = self.pixels.data_mut();
        for y in rect.top() as usize..rect.bottom() as usize {
            let start = y * stride + offset;
            shade_pixels(&mut pixels[start..start + width_bytes]);
        }
    }

    fn restore(&mut self, rect: Rect, source: &Pixmap) {
        if let Some(region) = rect.round() {
            self.copy_from(region, source, (0, 0));
        }
    }

    fn copy_from(&mut self, region: IntRect, source: &Pixmap, origin: (i32, i32)) {
        let Some(region) = region.intersect(&self.bounds) else {
            return;
        };
        let stride = self.pixels.width() as usize * 4;
        let source_stride = source.width() as usize * 4;
        let width_bytes = region.width() as usize * 4;
        let dst = (region.top() - self.bounds.top()) as usize * stride
            + (region.left() - self.bounds.left()) as usize * 4;
        let src = (region.top() - origin.1) as usize * source_stride
            + (region.left() - origin.0) as usize * 4;
        let target = self.pixels.data_mut();
        let source = source.data();
        for row in 0..region.height() as usize {
            let start = dst + row * stride;
            let origin = src + row * source_stride;
            target[start..start + width_bytes]
                .copy_from_slice(&source[origin..origin + width_bytes]);
        }
    }

    fn local_bounds(&self, rect: Option<Rect>) -> Option<IntRect> {
        // Match the full-size non-antialiased rectangle before clipping to a patch.
        fill_bounds(rect?, self.bounds)?.translate(-self.bounds.left(), -self.bounds.top())
    }

    fn label(&mut self, fonts: &mut Fonts, at: Point, text: &str, size: f32) {
        let local = Point::new(
            at.x.round() - self.bounds.left() as f32,
            at.y.round() - self.bounds.top() as f32,
        );
        fonts.draw(&mut self.pixels, local, text, size, LIGHT);
    }
}

fn shade_pixels(bytes: &mut [u8]) {
    // The selection tint is premultiplied RGBA [6, 8, 11, 128]. Keep the
    // same integer source-over rounding as the tiny-skia solid fill.
    let remaining = |channel: u8| ((u16::from(channel) * 127 + 255) >> 8) as u8;
    for [r, g, b, a] in bytes.as_chunks_mut::<4>().0 {
        *r = 6 + remaining(*r);
        *g = 8 + remaining(*g);
        *b = 11 + remaining(*b);
        *a = 128 + remaining(*a);
    }
}
