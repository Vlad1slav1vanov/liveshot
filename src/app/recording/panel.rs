//! Capture controls use independent, undecorated windows. Only the button
//! accepts pointer events. Native shadows are disabled so every painted pixel
//! belongs to one of the tested physical rectangles.
mod widget;

use crate::{
    fonts::Fonts,
    recording_stage::{Stage, Status},
    settings::Theme,
};
use anyhow::{Context, Result, ensure};
use std::time::{Duration, Instant};
use tiny_skia::{IntRect, IntSize};
use widget::Widget;
use winit::{
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::ActiveEventLoop,
    keyboard::{Key, NamedKey},
    window::WindowId,
};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Display {
    id: usize,
    bounds: IntRect,
    scale: f64,
}

fn displays(el: &ActiveEventLoop) -> impl Iterator<Item = Display> {
    el.available_monitors().filter_map(|monitor| {
        #[cfg(windows)]
        let id = {
            use winit::platform::windows::MonitorHandleExtWindows;
            monitor.hmonitor() as usize
        };
        #[cfg(target_os = "macos")]
        let id = {
            use winit::platform::macos::MonitorHandleExtMacOS;
            monitor.native_id() as usize
        };
        let pos = monitor.position();
        let size = monitor.size();
        Some(Display {
            id,
            bounds: IntRect::from_xywh(pos.x, pos.y, size.width, size.height)?,
            scale: monitor.scale_factor(),
        })
    })
}

pub(super) struct Placement {
    id: usize,
    region: Option<IntRect>,
    original: Option<Display>,
}

impl Placement {
    pub fn new(id: usize, region: Option<IntRect>) -> Self {
        Self {
            id,
            region,
            original: None,
        }
    }

    pub fn verify(&mut self, el: &ActiveEventLoop) -> Result<()> {
        self.check(displays(el).find(|display| display.id == self.id))
    }

    pub fn monitor_id(&self) -> usize {
        self.id
    }

    fn check(&mut self, current: Option<Display>) -> Result<()> {
        let display = current.context("Исходный дисплей записи отключён")?;
        ensure!(
            display.id == self.id && self.original.is_none_or(|old| old == display),
            "Положение или размер исходного дисплея изменились. Выберите область заново."
        );
        self.original = Some(display);
        Ok(())
    }

    pub fn size(&self) -> Result<IntSize> {
        Ok(self
            .original
            .context("Исходный дисплей записи недоступен")?
            .bounds
            .size())
    }

    fn area(&self) -> Option<IntRect> {
        let display = self.original?.bounds;
        let Some(rect) = self.region else {
            return Some(display);
        };
        let pixels = IntRect::from_xywh(
            display.x().checked_add(rect.x())?,
            display.y().checked_add(rect.y())?,
            rect.width(),
            rect.height(),
        )?;
        display.contains(&pixels).then_some(pixels)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Label,
    Button,
    Border,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Zone {
    display: Display,
    rect: IntRect,
    part: Part,
}

impl Display {
    fn px(self, logical: f64) -> i32 {
        (logical * self.scale).ceil() as i32
    }

    // A native NSWindow frame snaps to whole AppKit points. Snap the
    // exclusion rectangle outwards before positioning either the controls
    // or the four border windows. Never round the requested output pixels.
    fn aligned_area(self, rect: IntRect) -> IntRect {
        #[cfg(target_os = "macos")]
        {
            let unit = self.scale.round().max(1.) as i32;
            let down = |n: i32| n.div_euclid(unit) * unit;
            let up = |n: i32| down(n + unit - 1);
            IntRect::from_ltrb(
                down(rect.left()),
                down(rect.top()),
                up(rect.right()),
                up(rect.bottom()),
            )
            .unwrap_or(rect)
        }
        #[cfg(windows)]
        {
            rect
        }
    }

    fn controls(self, region: Option<IntRect>, video: bool, countdown: bool) -> Option<[Zone; 2]> {
        let s = self.bounds;
        let margin = self.px(12.);
        let width = self.px(if countdown {
            284.
        } else if video {
            328.
        } else {
            258.
        });
        let height = self.px(if video && !countdown { 56. } else { 48. });
        let action = self.px(if countdown { 94. } else { 86. });
        let min_x = s.left() + margin;
        // Leave the menu bar and the taskbar usable.
        let min_y = s.top() + self.px(36.);
        let max_x = s.right() - width - margin;
        let max_y = s.bottom() - height - self.px(56.);
        if max_x < min_x || max_y < min_y {
            return None;
        }
        let (x, y) = if let Some(area) = region {
            let x = (area.right() - width).clamp(min_x, max_x);
            let y = (area.bottom() - height).clamp(min_y, max_y);
            [
                (x, area.bottom() + margin),
                (x, area.top() - height - margin),
                (area.right() + margin, y),
                (area.left() - width - margin, y),
            ]
            .into_iter()
            .find(|&(x, y)| (min_x..=max_x).contains(&x) && (min_y..=max_y).contains(&y))?
        } else if countdown {
            ((min_x + max_x) / 2, (min_y + max_y) / 2)
        } else {
            ((min_x + max_x) / 2, max_y)
        };
        #[cfg(target_os = "macos")]
        let (x, y) = {
            let unit = self.scale.round().max(1.) as i32;
            (x.div_euclid(unit) * unit, y.div_euclid(unit) * unit)
        };
        let left = IntRect::from_xywh(x, y, (width - action) as u32, height as u32)?;
        let right = IntRect::from_xywh(left.right(), y, action as u32, height as u32)?;
        Some([
            Zone {
                display: self,
                rect: left,
                part: Part::Label,
            },
            Zone {
                display: self,
                rect: right,
                part: Part::Button,
            },
        ])
    }

    fn border(self, r: IntRect) -> impl Iterator<Item = Zone> {
        let n = self.px(2.);
        let (x, y, w, h) = (r.left(), r.top(), r.width(), r.height());
        [
            IntRect::from_xywh(x, y - n, w, n as u32),
            IntRect::from_xywh(x, r.bottom(), w, n as u32),
            IntRect::from_xywh(x - n, y, n as u32, h),
            IntRect::from_xywh(r.right(), y, n as u32, h),
        ]
        .into_iter()
        .flatten()
        .filter(move |rect| self.bounds.contains(rect))
        .map(move |rect| Zone {
            display: self,
            rect,
            part: Part::Border,
        })
    }
}

fn layout(placement: &Placement, all: &[Display], status: &Status, border: bool) -> Vec<Zone> {
    let Some(target) = placement.original.filter(|s| all.contains(s)) else {
        return vec![];
    };
    let Some(area) = placement.area() else {
        return vec![];
    };
    let area = target.aligned_area(area);
    let countdown = matches!(status.stage, Stage::Countdown(_));
    let panels = if countdown {
        target.controls(None, false, true)
    } else {
        target
            .controls(Some(area), !status.is_gif, false)
            .or_else(|| {
                all.iter()
                    .filter(|s| s.id != target.id)
                    .find_map(|s| s.controls(None, !status.is_gif, false))
            })
    };
    let mut zones: Vec<_> = panels.into_iter().flatten().collect();
    if matches!(status.stage, Stage::Finishing { .. })
        && let [label, button] = zones.as_mut_slice()
    {
        label.rect = IntRect::from_ltrb(
            label.rect.left(),
            label.rect.top(),
            button.rect.right(),
            label.rect.bottom(),
        )
        .unwrap_or(label.rect);
        zones.truncate(1);
    }
    if border && status.stage == Stage::Capturing && placement.region.is_some() {
        zones.extend(target.border(area));
    }
    zones
}

pub(super) struct Hud {
    widgets: Vec<Widget>,
    zones: Vec<Zone>,
    fonts: Fonts,
    shortcut: Option<String>,
    theme: Theme,
    border: bool,
    status: Option<Status>,
    hover: Option<Instant>,
    pressed: bool,
    tip: bool,
    dirty: bool,
    moved: bool,
}

impl Hud {
    pub fn new(border: bool) -> Self {
        Self {
            widgets: vec![],
            zones: vec![],
            fonts: Fonts::default(),
            shortcut: None,
            theme: Theme::System,
            border,
            status: None,
            hover: None,
            pressed: false,
            tip: false,
            dirty: false,
            moved: true,
        }
    }

    pub fn hide(&mut self) {
        self.widgets.clear();
        self.zones.clear();
        self.hover = None;
        self.pressed = false;
        self.tip = false;
    }

    pub fn can_stop(&self) -> bool {
        self.widgets.iter().any(|w| w.zone.part == Part::Button)
    }

    pub fn set_preferences(&mut self, shortcut: Option<String>, theme: Theme) {
        if self.shortcut != shortcut || self.theme != theme {
            self.shortcut = shortcut;
            self.theme = theme;
            self.dirty = true;
        }
    }

    #[cfg(windows)]
    pub fn invalidate_placement(&mut self) {
        self.hide();
        self.moved = true;
    }

    pub fn update(
        &mut self,
        el: &ActiveEventLoop,
        placement: &Placement,
        status: Status,
        now: Instant,
    ) -> Option<Instant> {
        let expired = self.hover.map(|at| at + Duration::from_millis(500));
        let tip = expired.is_some_and(|at| now >= at);
        let next = expired.filter(|at| *at > now);
        let changed = self.status.as_ref() != Some(&status);
        if self.moved || changed {
            self.moved = false;
            let all: Vec<_> = displays(el).collect();
            let zones = layout(placement, &all, &status, self.border);
            let expired_countdown = self
                .status
                .as_ref()
                .is_some_and(|previous| matches!(previous.stage, Stage::Countdown(_)))
                && !matches!(status.stage, Stage::Countdown(_));
            if expired_countdown
                || zones != self.zones
                || self.widgets.iter().any(|w| !w.correct_position())
            {
                // In particular drop the centered countdown before the worker
                // can sample the first frame, even when panel creation fails.
                if expired_countdown || self.zones.get(..2) != zones.get(..2) {
                    self.hide();
                } else {
                    // A first frame adds borders. Keep an already pressed
                    // stop button alive until its corresponding mouse-up.
                    self.widgets
                        .retain(|w| w.zone.part != Part::Border && w.correct_position());
                    if self.widgets.len() != 2 {
                        self.hide();
                    }
                }
                self.zones = zones;
                let countdown = matches!(status.stage, Stage::Countdown(_));
                for zone in &self.zones[self.widgets.len()..] {
                    match Widget::new(el, *zone, countdown) {
                        Ok(w) => self.widgets.push(w),
                        Err(error) => {
                            eprintln!("Не удалось показать панель записи. {error:#}");
                            if zone.part != Part::Border {
                                self.widgets.clear();
                                break;
                            }
                        }
                    }
                }
                self.dirty = true;
            }
        }
        if changed || self.dirty || self.tip != tip {
            self.dirty = false;
            self.tip = tip && self.hover.is_some();
            let hint = self.tip.then_some(self.shortcut.as_deref()).flatten();
            let result = self.widgets.iter_mut().try_for_each(|w| {
                w.paint(
                    &mut self.fonts,
                    &status,
                    self.hover.is_some(),
                    self.pressed,
                    hint,
                    self.theme,
                )
            });
            if let Err(error) = result {
                eprintln!("Не удалось показать панель записи. {error:#}");
                self.widgets.clear();
            }
            self.status = Some(status);
        }
        next
    }

    pub fn event(&mut self, id: WindowId, event: &WindowEvent) -> Option<bool> {
        let w = self.widgets.iter().find(|w| w.window.id() == id)?;
        let clickable = w.zone.part == Part::Button
            && self
                .status
                .as_ref()
                .is_some_and(|s| !matches!(s.stage, Stage::Finishing { .. }));
        let countdown = self
            .status
            .as_ref()
            .is_some_and(|s| matches!(s.stage, Stage::Countdown(_)));
        let mut stop = false;
        match event {
            WindowEvent::Moved(_)
            | WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. } => self.moved = true,
            WindowEvent::RedrawRequested
            | WindowEvent::ThemeChanged(_)
            | WindowEvent::Focused(true) => self.dirty = true,
            WindowEvent::CursorEntered { .. } if clickable => self.pointer(true),
            WindowEvent::CursorMoved { position, .. } if clickable => {
                // Pointer capture can keep delivering events to this window
                // after a press has left it. A drag out cancels the gesture.
                let area = w.zone.rect;
                let inside = (0.0..f64::from(area.width())).contains(&position.x)
                    && (0.0..f64::from(area.height())).contains(&position.y);
                self.pointer(inside);
            }
            WindowEvent::CursorLeft { .. } | WindowEvent::Focused(false) if clickable => {
                self.pointer(false);
                self.dirty = true;
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } if clickable => {
                stop = self.button(*state);
            }
            WindowEvent::KeyboardInput { event: key, .. }
                if clickable && key.state == ElementState::Pressed =>
            {
                stop = button_key(&key.logical_key, key.repeat, countdown);
            }
            WindowEvent::CloseRequested if clickable => stop = true,
            _ => {}
        }
        Some(stop)
    }

    fn pointer(&mut self, inside: bool) {
        self.dirty |= self.hover.is_some() != inside;
        if inside {
            self.hover.get_or_insert_with(Instant::now);
        } else {
            self.hover = None;
            self.pressed = false;
        }
    }

    fn button(&mut self, state: ElementState) -> bool {
        self.dirty = true;
        match state {
            ElementState::Pressed => {
                self.pointer(true);
                self.pressed = true;
                false
            }
            ElementState::Released => std::mem::take(&mut self.pressed) && self.hover.is_some(),
        }
    }
}

fn button_key(key: &Key, repeat: bool, countdown: bool) -> bool {
    !repeat
        && (matches!(key, Key::Named(NamedKey::Enter | NamedKey::Space))
            || (countdown && *key == Key::Named(NamedKey::Escape)))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen(id: usize, x: i32, w: u32, h: u32, scale: f64) -> Display {
        Display {
            id,
            bounds: IntRect::from_xywh(x, -128, w, h).unwrap(),
            scale,
        }
    }
    fn status(stage: Stage) -> Status {
        Status {
            id: 1,
            is_gif: false,
            audio: Some(Default::default()),
            timer: None,
            stage,
        }
    }

    #[test]
    fn escape_cancels_only_the_countdown_and_repeated_keys_are_ignored() {
        for key in [NamedKey::Enter, NamedKey::Space, NamedKey::Escape] {
            assert!(button_key(&Key::Named(key), false, true));
            assert!(!button_key(&Key::Named(key), true, true));
            assert!(!button_key(&Key::Named(key), true, false));
            assert_eq!(
                button_key(&Key::Named(key), false, false),
                key != NamedKey::Escape
            );
        }
    }

    #[test]
    fn drag_out_or_focus_loss_cancels_a_press_and_a_click_stops_once() {
        use ElementState::{Pressed, Released};
        let mut hud = Hud::new(false);
        hud.pointer(true);
        assert!(!hud.button(Released));
        assert!(!hud.button(Pressed));
        hud.pointer(false);
        hud.pointer(true);
        assert!(!hud.button(Released));
        assert!(!hud.button(Pressed));
        assert!(hud.button(Released));
        assert!(!hud.button(Released));
        assert!(!hud.button(Pressed));
        hud.hide();
        assert!(!hud.button(Released));
    }

    #[test]
    fn all_visible_pixels_stay_outside_odd_negative_origin_region() {
        for scale in [1., 1.25, 1.5, 2.] {
            let screen = screen(1, -1920, 1920, 1080, scale);
            for (x, y) in [(0, 0), (1319, 679), (0, 679), (1319, 0), (643, 311)] {
                let mut p = Placement::new(1, IntRect::from_xywh(x, y, 601, 401));
                p.check(Some(screen)).unwrap();
                let zones = layout(&p, &[screen], &status(Stage::Capturing), true);
                assert!(zones.iter().any(|z| z.part == Part::Button));
                for z in zones {
                    assert!(screen.bounds.contains(&z.rect));
                    assert!(z.rect.intersect(&p.area().unwrap()).is_none());
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn retina_snaps_native_windows_outward_but_keeps_the_odd_source_rectangle() {
        let display = screen(2, -2880, 2880, 1800, 2.);
        let region = IntRect::from_xywh(101, 121, 601, 401).unwrap();
        let mut placement = Placement::new(2, Some(region));
        placement.check(Some(display)).unwrap();
        let zones = layout(&placement, &[display], &status(Stage::Capturing), true);
        assert_eq!(zones.len(), 6);
        for z in zones {
            let rect = z.rect;
            assert_eq!(rect.x() % 2, 0);
            assert_eq!(rect.y() % 2, 0);
            assert_eq!(rect.width() % 2, 0);
            assert_eq!(rect.height() % 2, 0);
            assert!(rect.intersect(&placement.area().unwrap()).is_none());
        }
        assert_eq!(placement.region, Some(region));
    }

    #[test]
    fn large_areas_use_another_monitor_or_menu_only() {
        let a = screen(1, -1920, 1920, 1080, 1.5);
        let b = screen(2, 0, 1440, 900, 1.);
        for region in [None, IntRect::from_xywh(1, 1, 1918, 1078)] {
            let mut p = Placement::new(1, region);
            p.check(Some(a)).unwrap();
            let status = status(Stage::Capturing);
            let zones = layout(&p, &[a, b], &status, true);
            assert_eq!(zones.len(), 2);
            assert!(zones.iter().all(|z| z.display == b));
            assert!(layout(&p, &[a], &status, true).is_empty());
            assert!(p.check(None).is_err());
            assert!(p.check(Some(b)).is_err());
            assert!(p.check(Some(screen(1, -1910, 1920, 1080, 1.5))).is_err());
        }
    }

    #[test]
    fn only_countdown_can_cover_target_and_border_is_independent() {
        let mut p = Placement::new(1, IntRect::from_xywh(100, 100, 900, 600));
        let a = screen(1, 0, 1440, 900, 1.);
        p.check(Some(a)).unwrap();
        let zones = layout(&p, &[a], &status(Stage::Countdown(3)), true);
        assert!(
            zones
                .iter()
                .any(|z| z.rect.intersect(&p.area().unwrap()).is_some())
        );
        assert_eq!(layout(&p, &[a], &status(Stage::Capturing), false).len(), 2);
        assert_eq!(layout(&p, &[a], &status(Stage::Capturing), true).len(), 6);
    }
}
