use super::{ActiveEventLoop, Stage, Status};
use anyhow::{Context, Result, ensure};
use tiny_skia::{IntRect, IntSize};
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Display {
    pub(super) id: usize,
    pub(super) bounds: IntRect,
    pub(super) scale: f64,
}

pub(super) fn displays(el: &ActiveEventLoop) -> impl Iterator<Item = Display> {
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

pub(crate) struct Placement {
    pub(super) id: usize,
    pub(super) region: Option<IntRect>,
    pub(super) original: Option<Display>,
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

    pub fn has_region(&self) -> bool {
        self.region.is_some()
    }

    pub(super) fn check(&mut self, current: Option<Display>) -> Result<()> {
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

    pub(crate) fn effect_area(&self) -> Result<crate::recording::effects::Area> {
        let display = self
            .original
            .context("Исходный дисплей записи недоступен")?;
        Ok(crate::recording::effects::Area::new(
            display.id,
            display.bounds,
            self.region
                .unwrap_or_else(|| display.bounds.size().to_int_rect(0, 0)),
            display.scale as f32,
        ))
    }

    pub(super) fn area(&self) -> Option<IntRect> {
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
pub(super) enum Part {
    Label,
    Button,
    Highlight,
    Border,
}

impl Part {
    pub(super) fn interactive(self) -> bool {
        matches!(self, Self::Button | Self::Highlight)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Zone {
    pub(super) display: Display,
    pub(super) rect: IntRect,
    pub(super) part: Part,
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
            220.
        });
        let height = self.px(if video && !countdown { 56. } else { 48. });
        let action = if countdown {
            self.px(94.)
        } else if video {
            self.px(86.)
        } else {
            height
        };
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
        } else if !video {
            (max_x, max_y)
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

    fn border(self, r: IntRect, gif: bool) -> impl Iterator<Item = Zone> {
        let n = self.px(2.);
        let (x, y, w, h) = (r.left(), r.top(), r.width(), r.height());
        // GIF excludes our windows from capture, so an edge that would fall
        // off-screen can sit on the display boundary without cropping pixels.
        let edge = |pos: i32, min: i32, max: i32| {
            if gif && max - min >= n {
                pos.clamp(min, max - n)
            } else {
                pos
            }
        };
        let top = |y| edge(y, self.bounds.top(), self.bounds.bottom());
        let left = |x| edge(x, self.bounds.left(), self.bounds.right());
        [
            IntRect::from_xywh(x, top(y - n), w, n as u32),
            IntRect::from_xywh(x, top(r.bottom()), w, n as u32),
            IntRect::from_xywh(left(x - n), y, n as u32, h),
            IntRect::from_xywh(left(r.right()), y, n as u32, h),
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

pub(super) fn layout(
    placement: &Placement,
    all: &[Display],
    status: &Status,
    border: bool,
) -> Vec<Zone> {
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
            .or_else(|| {
                if status.is_gif {
                    target.controls(None, false, false)
                } else {
                    None
                }
            })
    };
    let mut zones: Vec<_> = panels.into_iter().flatten().collect();
    if let [label, button] = zones.as_mut_slice() {
        if matches!(status.stage, Stage::Finishing { .. }) {
            label.rect = IntRect::from_ltrb(
                label.rect.left(),
                label.rect.top(),
                button.rect.right(),
                label.rect.bottom(),
            )
            .unwrap_or(label.rect);
            zones.truncate(1);
        } else if status.stage == Stage::Capturing && !status.is_gif && placement.has_region() {
            let rect = label.rect;
            let split = rect.right() - label.display.px(42.);
            if let (Some(status_rect), Some(highlight_rect)) = (
                IntRect::from_ltrb(rect.left(), rect.top(), split, rect.bottom()),
                IntRect::from_ltrb(split, rect.top(), rect.right(), rect.bottom()),
            ) {
                label.rect = status_rect;
                let highlight = Zone {
                    display: label.display,
                    rect: highlight_rect,
                    part: Part::Highlight,
                };
                zones.insert(1, highlight);
            }
        }
    }
    if border && status.stage == Stage::Capturing && placement.region.is_some() {
        zones.extend(target.border(area, status.is_gif));
    }
    zones
}
