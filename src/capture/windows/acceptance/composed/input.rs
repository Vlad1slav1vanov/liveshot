use super::{
    desktop::Mode,
    metrics::{Phase, Sample},
};
use crate::window::interaction_trace::ticks;
use anyhow::{Context, Result, ensure};
use std::{
    mem::size_of,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    UI::{
        Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN,
            MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_VIRTUALDESK, MOUSEINPUT, SendInput,
        },
        WindowsAndMessaging::{
            GetForegroundWindow, GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
            SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
        },
    },
};
const SETTLE: Duration = Duration::from_millis(120);

pub(super) struct Mouse {
    viewport: RECT,
    pub(super) hwnd: HWND,
    tag: usize,
    held: bool,
}

impl Mouse {
    pub(super) fn new() -> Self {
        let (x, y, w, h) = unsafe {
            (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            )
        };
        Self {
            viewport: RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            hwnd: std::ptr::null_mut(),
            tag: 0x4c53_0000,
            held: false,
        }
    }

    fn button(&mut self, phase: Phase) -> Result<Sample> {
        let flags = match phase {
            Phase::Press => MOUSEEVENTF_LEFTDOWN,
            Phase::Release => MOUSEEVENTF_LEFTUP,
            Phase::Move => anyhow::bail!("A move needs coordinates"),
        };
        let sample = self.send(phase, 0, 0, flags, false)?;
        self.held = phase == Phase::Press;
        Ok(sample)
    }

    fn move_to(&mut self, (x, y): (i32, i32), changed: bool) -> Result<Sample> {
        let normalize = |pixel, first, last| {
            ((f64::from(pixel - first) + 0.5) * 65536. / f64::from(last - first)) as i32
        };
        let mut sample = self.send(
            Phase::Move,
            normalize(x, self.viewport.left, self.viewport.right),
            normalize(y, self.viewport.top, self.viewport.bottom),
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
            changed,
        )?;
        sample.point = Some((x, y));
        Ok(sample)
    }

    fn send(
        &mut self,
        phase: Phase,
        x: i32,
        y: i32,
        dw_flags: u32,
        changed: bool,
    ) -> Result<Sample> {
        ensure!(
            unsafe { GetForegroundWindow() } == self.hwnd,
            "Liveshot lost foreground focus"
        );
        self.tag += 1;
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: x,
                    dy: y,
                    dwFlags: dw_flags,
                    dwExtraInfo: self.tag,
                    ..Default::default()
                },
            },
        };
        let sent = ticks();
        ensure!(
            unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) } == 1,
            "SendInput failed"
        );
        Ok(Sample {
            ticks: sent,
            tag: self.tag,
            phase,
            changed,
            point: None,
        })
    }

    fn drag(&mut self, start: (i32, i32), end: (i32, i32)) -> Result<()> {
        self.move_to(start, false)?;
        thread::sleep(SETTLE);
        self.button(Phase::Press)?;
        self.move_to(end, true)?;
        thread::sleep(SETTLE);
        self.button(Phase::Release)?;
        thread::sleep(SETTLE);
        Ok(())
    }

    fn click(&mut self, point: (i32, i32)) -> Result<()> {
        self.move_to(point, false)?;
        thread::sleep(SETTLE);
        self.button(Phase::Press)?;
        self.button(Phase::Release)?;
        thread::sleep(SETTLE);
        Ok(())
    }
}

impl Drop for Mouse {
    fn drop(&mut self) {
        if self.held {
            let input = INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dwFlags: MOUSEEVENTF_LEFTUP,
                        ..Default::default()
                    },
                },
            };
            unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) };
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Scenario {
    Select,
    Resize,
    Arrow,
    Box,
    Pen,
}

impl Scenario {
    fn start(self, mode: Mode) -> (i32, i32) {
        match self {
            Self::Select => self.point(mode, 0.12, 0.17),
            Self::Resize => self.point(mode, 0.77, 0.72),
            Self::Arrow | Self::Box => self.point(mode, 0.24, 0.32),
            Self::Pen => self.point(mode, 0.48, 0.51),
        }
    }

    fn point(self, mode: Mode, x: f64, y: f64) -> (i32, i32) {
        (
            (x * f64::from(mode.width)).round() as i32,
            (y * f64::from(mode.height)).round() as i32,
        )
    }

    fn position(self, mode: Mode, t: f64, fraction: f64) -> (i32, i32) {
        let (x, y) = match self {
            Self::Select => (0.16 + 0.61 * fraction, 0.21 + 0.52 * fraction),
            Self::Resize => (
                0.77 + 0.18 * (fraction * 5.).sin(),
                0.72 + 0.13 * (fraction * 7.).sin(),
            ),
            Self::Arrow | Self::Box => (0.25 + 0.45 * fraction, 0.33 + 0.32 * fraction),
            Self::Pen => (0.48 + 0.25 * (t * 6.).sin(), 0.51 + 0.17 * (t * 9.).sin()),
        };
        self.point(mode, x, y)
    }

    pub(super) fn prepare(self, mouse: &mut Mouse, mode: Mode, scale: f64) -> Result<()> {
        if self == Self::Select {
            return Ok(());
        }
        let anchor = Self::Select.start(mode);
        let corner = Self::Resize.start(mode);
        mouse.drag(anchor, corner)?;
        if self == Self::Resize {
            return Ok(());
        }
        let selection = tiny_skia::Rect::from_ltrb(
            anchor.0 as f32,
            anchor.1 as f32,
            corner.0 as f32,
            corner.1 as f32,
        )
        .context("invalid benchmark selection")?;
        use crate::editor::Tool;
        let tool = |tool| {
            crate::window::tool_center(selection, mode.width, mode.height, scale as f32, tool)
                .context("missing benchmark tool")
        };
        mouse.click(tool(Tool::Arrow)?)?;
        mouse.drag(self.point(mode, 0.23, 0.25), self.point(mode, 0.42, 0.28))?;
        mouse.click(tool(Tool::Box)?)?;
        mouse.drag(self.point(mode, 0.33, 0.52), self.point(mode, 0.46, 0.62))?;
        match self {
            Self::Arrow => mouse.click(tool(Tool::Arrow)?),
            Self::Pen => mouse.click(tool(Tool::Pen)?),
            _ => Ok(()),
        }
    }

    pub(super) fn record(
        self,
        mouse: &mut Mouse,
        mode: Mode,
        hz: u32,
        duration: Duration,
    ) -> Result<Vec<Sample>> {
        let mut previous = self.start(mode);
        mouse.move_to(previous, false)?;
        thread::sleep(SETTLE);
        let count = (duration.as_secs_f64() * f64::from(hz)).round() as u32;
        let mut samples = Vec::with_capacity(count as usize + 2);
        samples.push(mouse.button(Phase::Press)?);
        let start = Instant::now();
        for index in 1..=count {
            let seconds = f64::from(index) / f64::from(hz);
            let target = start + Duration::from_secs_f64(seconds);
            let margin = Duration::from_micros(450);
            if let Some(wait) = target.checked_duration_since(Instant::now()) {
                thread::sleep(wait.saturating_sub(margin));
            }
            while Instant::now() < target {
                std::hint::spin_loop();
            }
            let point = self.position(mode, seconds, f64::from(index) / f64::from(count));
            samples.push(mouse.move_to(point, point != previous)?);
            previous = point;
        }
        samples.push(mouse.button(Phase::Release)?);
        thread::sleep(SETTLE);
        Ok(samples)
    }
}
