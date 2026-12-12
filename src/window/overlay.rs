mod buttons;
mod field;
mod palette;
use buttons::{ink, paint_panel, paint_toolbar_button, panel_bounds};

use super::{
    Action, WindowUi,
    background::{Background, BackgroundUpdate},
    controls::{Group, Interaction, Target, target_at},
    damage::{Damage, pixel_bounds, union},
    surface::FrameUpdate,
    toolbar::{Toolbar, ToolbarIcons, place},
    widgets::{LIGHT, fill_rect, outline, rgb},
};
use crate::{
    editor::{CaptureMode, Editor, Handle, View},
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

impl Layout {
    fn new(editor: &Editor, view: View, window: IntRect, scale: f32) -> Self {
        let to_screen = |rect: IntRect| {
            let start = view.screen(Point::new(rect.left() as f32, rect.top() as f32));
            let end = view.screen(Point::new(rect.right() as f32, rect.bottom() as f32));
            Rect::from_ltrb(start.x, start.y, end.x, end.y)
        };
        let selection = editor.rect.and_then(to_screen);
        let handles = Handle::ALL.map(|handle| {
            let at = view.screen(handle.center(editor.rect?));
            let radius = (4. * scale).round().max(2.);
            Rect::from_xywh(at.x - radius, at.y - radius, 2. * radius, 2. * radius)
        });
        let text = editor.text_field().and_then(|(point, value, edit, size)| {
            Field::caption(
                window,
                view.screen(point),
                value,
                edit,
                (size * view.scale).max(12. * scale),
            )
        });
        let mut occupied: Vec<_> = handles
            .into_iter()
            .flatten()
            .chain(text.as_ref().map(|field| field.bounds))
            .collect();
        let size = selection.zip(editor.rect).and_then(|(selection, source)| {
            let mut size = SizeBadge::new(source, selection, window, scale)?;
            let r = size.bounds;
            size.bounds = place(
                window.to_rect(),
                (r.width(), r.height()),
                &[
                    (r.x(), r.y()),
                    (r.x(), selection.bottom() + 8. * scale),
                    (selection.right() + 8. * scale, r.y()),
                ],
                &occupied,
                3. * scale,
            )
            .unwrap_or(r);
            Some(size)
        });
        occupied.extend(size.as_ref().map(|size| size.bounds));
        let toolbar = Toolbar::layout(
            editor,
            selection,
            editor.selection_before_drag().and_then(to_screen),
            window.to_rect(),
            scale,
            &occupied,
        );
        occupied.extend(toolbar.panels.into_iter().flatten());
        let palette = editor.palette.as_ref().and_then(|palette| {
            let color = toolbar
                .buttons()
                .find(|b| b.target.action == Action::Edit(crate::editor::EditAction::Color))?;
            PaletteLayout::new(
                palette,
                editor.color(),
                color.target.bounds,
                window,
                scale,
                &occupied,
            )
        });
        Self {
            window,
            scale,
            selection,
            handles,
            size,
            toolbar,
            dark: true,
            mode: editor.mode,
            draft: if text.is_some() {
                None
            } else {
                editor.draft_bounds(view.transform(), window.to_rect())
            },
            text,
            palette,
            notice: None,
            tooltip: None,
        }
    }

    fn targets(&self) -> impl Iterator<Item = Target> + '_ {
        self.text
            .iter()
            .map(|field| Target::pointer(field.bounds, Action::TextField))
            .chain(self.toolbar.targets())
            .chain(self.palette.iter().flat_map(PaletteLayout::hits))
            .chain(
                self.notice
                    .iter()
                    .map(|n| Target::pointer(n.bounds, Action::PanelBackground)),
            )
    }

    fn occupied(&self) -> Vec<Rect> {
        self.handles
            .into_iter()
            .chain(self.toolbar.panels)
            .chain([
                self.toolbar.popup,
                self.palette.as_ref().map(|p| p.bounds),
                self.size.as_ref().map(|s| s.bounds),
                self.text.as_ref().map(|f| f.bounds),
                self.notice.as_ref().map(|n| n.bounds),
            ])
            .flatten()
            .collect()
    }

    fn update_controls(
        &mut self,
        state: &mut Interaction,
        targets: &[Target],
        pointer: Option<Point>,
        now: Instant,
        fonts: &mut Fonts,
        stop_keys: &[Option<String>; 2],
    ) {
        state.reconcile(targets);
        state.sync_hover(pointer.and_then(|point| target_at(targets, point)), now);
        let popup = targets
            .iter()
            .filter(|target| target.group == Some(Group::Popup));
        if let Some(first) = popup.clone().next()
            && !popup
                .clone()
                .any(|target| Some(target.action) == state.focus)
        {
            state.focus = Some(first.action);
        }
        if let Some(palette) = &mut self.palette {
            palette.focus_target = state.focus;
        }
        for button in self.toolbar.slots.iter_mut().flatten() {
            button.visual = state.visual(button.target, now);
        }
        self.tooltip = state.tooltip(now).and_then(|action| {
            let target = targets
                .iter()
                .copied()
                .find(|target| target.enabled && target.action == action)?;
            Tooltip::new(
                target,
                self.window,
                self.scale,
                fonts,
                &self.occupied(),
                stop_keys,
            )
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
        if self.mode != previous.mode {
            damage.add(self.selection.and_then(clip));
            damage.add(previous.selection.and_then(clip));
        }
        for (old, new) in previous
            .toolbar
            .panels
            .into_iter()
            .chain([previous.toolbar.popup])
            .zip(self.toolbar.panels.into_iter().chain([self.toolbar.popup]))
        {
            if old != new || previous.toolbar.hint != self.toolbar.hint {
                damage.add(old.and_then(|r| clip(panel_bounds(r, self.scale))));
                damage.add(new.and_then(|r| clip(panel_bounds(r, self.scale))));
            }
        }
        for (&old, &new) in previous.toolbar.slots.iter().zip(&self.toolbar.slots) {
            if old != new {
                damage.add(old.and_then(|button| clip(button.target.bounds)));
                damage.add(new.and_then(|button| clip(button.target.bounds)));
            }
        }
        if self.notice != previous.notice {
            for notice in [&previous.notice, &self.notice].into_iter().flatten() {
                damage.add(clip(panel_bounds(notice.bounds, self.scale)));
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
                damage.add(clip(panel_bounds(palette.bounds, self.scale)));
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
            digits,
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
            size.paint(patch, digits);
        }
        if let Some(text) = &self.text
            && patch.intersects(text.bounds)
        {
            text.paint(patch, fonts);
        }

        for panel in self
            .toolbar
            .panels
            .into_iter()
            .chain([self.toolbar.popup])
            .flatten()
        {
            paint_panel(patch, panel, self.toolbar.scale, self.dark);
        }
        if let (Some(hint), Some(panel)) = (self.toolbar.hint, self.toolbar.panels[1])
            && let Some(bounds) = Rect::from_xywh(
                panel.left(),
                panel.top() + 3. * self.toolbar.scale,
                panel.width(),
                26. * self.toolbar.scale,
            )
        {
            buttons::center_text(
                patch,
                fonts,
                bounds,
                hint,
                13. * self.toolbar.scale,
                ink(self.dark),
            );
        }
        for (&button, icon) in self.toolbar.slots.iter().zip(icons.images()) {
            if let Some(button) = button
                && patch.intersects(button.target.bounds)
            {
                paint_toolbar_button(patch, fonts, button, icon, self.toolbar.scale, self.dark);
            }
        }
        if let Some(palette) = &self.palette
            && patch.intersects(panel_bounds(palette.bounds, self.scale))
        {
            palette.paint(patch, fonts, self.scale, self.dark);
        }
        if let Some(notice) = &self.notice
            && patch.intersects(panel_bounds(notice.bounds, self.scale))
        {
            notice.paint(patch, fonts, self.scale, self.dark);
        }
        if let Some(tooltip) = &self.tooltip
            && patch.intersects(tooltip.bounds)
        {
            tooltip.paint(patch, fonts, self.scale);
        }
    }
}

#[derive(PartialEq)]
struct Notice {
    bounds: Rect,
    text: String,
}

impl Notice {
    fn new(layout: &Layout, message: &str, fonts: &mut Fonts) -> Option<Self> {
        let window = layout.window.to_rect();
        let scale = layout.scale;
        let gap = 12. * scale;
        let size = 13. * scale;
        let avoid = layout.occupied();
        let measured = fonts.width(message, size).ceil();
        // Prefer a single line near the bottom, then try the opposite edge.
        // Narrower columns also fit beside a palette on a short display.
        for limit in [740., 460., 280.] {
            let column = (window.width() - 4. * gap).min(limit * scale).max(1.);
            let width = measured.min(column) + 2. * gap;
            let lines = fonts.wrap(message, column, size);
            let height = 16. * scale + (1.25 * size * lines.len() as f32).ceil();
            let x = (window.width() - width) / 2.;
            let y = window.height() - height - gap;
            if let Some(bounds) = place(
                window,
                (width, height),
                &[(x, y), (x, gap), (gap, gap), (gap, y)],
                &avoid,
                6. * scale,
            ) {
                return Some(Self {
                    bounds,
                    text: lines.join("\n"),
                });
            }
        }
        // Keep the action and final cause visible even for very long file paths.
        [330., 230., 165.].into_iter().find_map(|limit| {
            let width = (window.width() - 2. * gap).min(limit * scale);
            let bounds = place(window, (width, 66. * scale), &[(gap, gap)], &avoid, scale)?;
            let lines = fonts.wrap(message, width - 2. * gap, size);
            let text = if lines.len() > 3 {
                format!("{}\n…\n{}", lines.first()?, lines.last()?)
            } else {
                lines.join("\n")
            };
            Some(Self { bounds, text })
        })
    }

    fn paint(&self, patch: &mut Patch<'_>, fonts: &mut Fonts, scale: f32, dark: bool) {
        paint_panel(patch, self.bounds, scale, dark);
        if let Some(clip) = patch.local_bounds(Some(self.bounds)) {
            let position = Point::new(
                (self.bounds.left() + 12. * scale).round() - patch.bounds.left() as f32,
                (self.bounds.top() + 8. * scale).round() - patch.bounds.top() as f32,
            );
            let color = if dark { [255, 193, 169] } else { [147, 48, 20] };
            fonts.draw_clipped(
                &mut patch.pixels,
                position,
                &self.text,
                13. * scale,
                color,
                Some(clip),
            );
        }
    }
}

#[derive(PartialEq)]
struct Tooltip {
    bounds: Rect,
    text: String,
}

impl Tooltip {
    fn new(
        target: Target,
        window: IntRect,
        scale: f32,
        fonts: &mut Fonts,
        avoid: &[Rect],
        _stop_keys: &[Option<String>; 2],
    ) -> Option<Self> {
        use crate::editor::{EditAction as Edit, Tool};
        let text = match target.action {
            Action::Edit(Edit::Tool(Tool::Select)) => "Переместить область",
            Action::Edit(Edit::Tool(Tool::Arrow)) => "Стрелка",
            Action::Edit(Edit::Tool(Tool::Box)) => "Прямоугольник",
            Action::Edit(Edit::Tool(Tool::Pen)) => "Перо",
            Action::Edit(Edit::Tool(Tool::Text)) => "Текст",
            Action::Edit(Edit::Color) => "Цвет",
            Action::Edit(Edit::Width) => "Толщина",
            Action::Edit(Edit::Undo) if cfg!(target_os = "macos") => "Отменить · ⌘Z",
            Action::Edit(Edit::Undo) => "Отменить · Ctrl+Z",
            #[cfg(target_os = "macos")]
            Action::Copy => "Копировать · ⌘C",
            #[cfg(windows)]
            Action::Copy => "Копировать · Ctrl+C",
            #[cfg(any(windows, target_os = "macos"))]
            Action::RecordVideo => "Начать запись видео",
            #[cfg(any(windows, target_os = "macos"))]
            Action::StartRecording => "Начать запись GIF",
            #[cfg(any(windows, target_os = "macos"))]
            Action::Command(crate::model::Command::ToggleAudio(
                crate::settings::AudioInput::Microphone,
            )) => "Микрофон",
            #[cfg(any(windows, target_os = "macos"))]
            Action::Command(crate::model::Command::ToggleAudio(
                crate::settings::AudioInput::System,
            )) => "Системный звук",
            #[cfg(any(windows, target_os = "macos"))]
            Action::Edit(Edit::Mode(CaptureMode::Snapshot)) => "Снимок области",
            #[cfg(any(windows, target_os = "macos"))]
            Action::Edit(Edit::Mode(CaptureMode::Video)) => "Видео области",
            #[cfg(any(windows, target_os = "macos"))]
            Action::Edit(Edit::Mode(CaptureMode::Gif)) => "GIF без звука",
            Action::Palette(crate::window::PaletteAction::Hex) => "Цвет в формате HEX",
            Action::Palette(crate::window::PaletteAction::Hue) => "Оттенок · стрелки",
            Action::Palette(crate::window::PaletteAction::Shade) => {
                "Насыщенность и яркость · стрелки"
            }
            Action::Save if cfg!(target_os = "macos") => "Сохранить · ⌘S",
            Action::Save => "Сохранить · Ctrl+S",
            Action::Close => "Закрыть · Esc",
            _ => return None,
        };
        let w = window.width() as f32;
        let h = window.height() as f32;
        let text = text.to_owned();
        #[cfg(any(windows, target_os = "macos"))]
        let text = if let Some(key) = match target.action {
            Action::StartRecording => _stop_keys[0].as_deref(),
            Action::RecordVideo => _stop_keys[1].as_deref(),
            _ => None,
        } {
            format!("{text} · Стоп {key}")
        } else {
            text
        };
        let width = (fonts.width(&text, 13. * scale).ceil() + 16. * scale).min(w);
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
        let bounds = place(
            window.to_rect(),
            (width, height),
            &[(x, y), (r.right() + gap, y), (x, r.bottom() + gap)],
            avoid,
            3. * scale,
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
                &self.text,
                13. * scale,
                LIGHT,
                Some(clip),
            );
        }
    }
}

// Glyphs are immutable at a given DPI. Reusing these small tiles keeps the
// shaping engine off the pointer-move path as the width and height change.
struct SizeDigits {
    scale: f32,
    tiles: Vec<Pixmap>,
}

impl SizeDigits {
    const BACKGROUND: [u8; 3] = [27, 35, 48];

    fn new(fonts: &mut Fonts, scale: f32) -> Option<Self> {
        let w = (9. * scale).round() as u32;
        let h = (19. * scale).round() as u32;
        let bounds = IntRect::from_xywh(0, 0, w, h)?;
        let mut tiles = Vec::with_capacity(11);
        for ch in ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "×"] {
            let mut tile = Pixmap::new(w, h)?;
            tile.fill(rgb(Self::BACKGROUND));
            buttons::center_text(
                &mut Patch {
                    pixels: tile.as_mut(),
                    bounds,
                },
                fonts,
                bounds.to_rect(),
                ch,
                13. * scale,
                LIGHT,
            );
            tiles.push(tile);
        }
        Some(Self { scale, tiles })
    }

    fn paint(&self, patch: &mut Patch<'_>, r: Rect, label: &str) {
        let cell = self.tiles[0].width() as i32;
        let gap = cell / 2;
        let width = (label.chars().count() as i32 - 2) * cell + 2 * gap;
        let mut left = (r.x() + (r.width() - width as f32) / 2.).round() as i32;
        let top = (r.y() + (r.height() - self.tiles[0].height() as f32) / 2.).round() as i32;
        for ch in label.chars() {
            let index = match ch {
                '0'..='9' => ch as usize - '0' as usize,
                '×' => 10,
                _ => {
                    left += gap;
                    continue;
                }
            };
            patch.icon(&self.tiles[index], (left, top));
            left += cell;
        }
    }
}

#[derive(PartialEq)]
struct SizeBadge {
    bounds: Rect,
    text: String,
    pixel: f32,
    system_font: bool,
}

impl SizeBadge {
    fn new(source: IntRect, selection: Rect, window: IntRect, scale: f32) -> Option<Self> {
        let text = format!("{} × {}", source.width(), source.height());
        let pixel = (1.5 * scale).round().max(1.);
        let pad = 3. * pixel;
        let chars = text.chars().count() as f32;
        let width = ((4. * chars - 1.) * pixel + 2. * pad)
            .max((9. * scale).round() * (chars - 1.) + (16. * scale).round());
        let height = (5. * pixel + 2. * pad).max((26. * scale).round());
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
            system_font: false,
        })
    }

    fn paint(&self, patch: &mut Patch<'_>, digits: Option<&SizeDigits>) {
        if self.system_font
            && let Some(digits) = digits
        {
            patch.rounded_rect(self.bounds, 6. * digits.scale, rgb(SizeDigits::BACKGROUND));
            digits.paint(patch, self.bounds, &self.text);
            return;
        }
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
                let coverage = if dx == 0. || dy == 0. {
                    255
                } else {
                    ((radius + 0.5 - dx.hypot(dy)).clamp(0., 1.) * 255.).round() as u16
                };
                let alpha = ((color.alpha() * 255.).round() as u16 * coverage + 127) / 255;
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
