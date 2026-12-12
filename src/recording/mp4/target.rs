use crate::capture::{Capture, Display};
use anyhow::{Result, ensure};
use tiny_skia::{IntRect, IntSize};

#[cfg(windows)]
type DisplayId = crate::capture::RecordingDisplay;
#[cfg(target_os = "macos")]
type DisplayId = u32;

pub(crate) struct Target {
    pub(super) display: DisplayId,
    pub(super) expected_size: Option<IntSize>,
    pub(super) selection: Option<IntRect>,
}

impl Target {
    #[cfg(windows)]
    pub fn menu_display(display: crate::capture::RecordingDisplay) -> Result<Self> {
        Ok(Self {
            display,
            expected_size: None,
            selection: None,
        })
    }

    pub(crate) fn monitor_id(&self) -> usize {
        #[cfg(target_os = "macos")]
        {
            self.display as usize
        }
        #[cfg(windows)]
        {
            self.display.identity().0
        }
    }

    pub(crate) fn selection(&self) -> Option<IntRect> {
        self.selection
    }

    pub(crate) fn fix_display_size(&mut self, size: IntSize) -> Result<()> {
        ensure!(
            self.expected_size.is_none_or(|old| old == size),
            "Изменился размер дисплея"
        );
        self.expected_size = Some(size);
        Ok(())
    }

    #[cfg(target_os = "macos")]
    pub fn menu_display(display: u32) -> Result<Self> {
        ensure!(display != 0, "Не удалось определить монитор меню");
        Ok(Self {
            display,
            expected_size: None,
            selection: None,
        })
    }

    pub fn at_cursor() -> Result<Self> {
        #[cfg(target_os = "macos")]
        let display = crate::capture::mac_display_at_cursor()?;
        #[cfg(windows)]
        let display = DisplayId::at_cursor()?;
        Ok(Self {
            display,
            expected_size: None,
            selection: None,
        })
    }

    pub fn region(frame: &Capture, rect: IntRect) -> Result<Self> {
        let display = match frame.display.as_ref() {
            #[cfg(target_os = "macos")]
            Some(Display::Mac(id)) => *id,
            #[cfg(windows)]
            Some(Display::Windows(display)) => display.clone(),
            _ => anyhow::bail!("Исходный монитор записи недоступен"),
        };
        Ok(Self {
            display,
            expected_size: IntSize::from_wh(frame.pixels.width(), frame.pixels.height()),
            selection: Some(rect),
        })
    }
}
