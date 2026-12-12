use anyhow::{Context, Result, bail};
use std::{io, mem::size_of, ptr, slice};
use tiny_skia::Pixmap;
use windows_sys::Win32::{
    Foundation::{GlobalFree, HGLOBAL, HWND},
    Graphics::Gdi::{BI_RGB, BITMAPINFOHEADER},
    System::{
        DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
        Memory::{GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock},
        Ole::{CF_DIB, CF_UNICODETEXT},
    },
};
use winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

pub(crate) fn copy(window: &Window, image: &Pixmap) -> Result<()> {
    copy_image(owner(window)?, image)
}

pub(crate) fn copy_image(owner: HWND, image: &Pixmap) -> Result<()> {
    publish(owner, CF_DIB, ClipboardMemory::image(image)?)
}

pub(crate) fn copy_text(window: &Window, text: &str) -> Result<()> {
    publish(owner(window)?, CF_UNICODETEXT, ClipboardMemory::text(text)?)
}

fn owner(window: &Window) -> Result<HWND> {
    let RawWindowHandle::Win32(handle) = window.window_handle()?.as_raw() else {
        bail!("Нет дескриптора окна Windows");
    };
    Ok(handle.hwnd.get() as HWND)
}

fn publish(owner: HWND, format: u16, data: ClipboardMemory) -> Result<()> {
    if unsafe { OpenClipboard(owner) } == 0 {
        return Err(io::Error::last_os_error()).context("Не удалось открыть буфер обмена");
    }
    let _clipboard = Open;
    if unsafe { EmptyClipboard() } == 0 {
        return Err(io::Error::last_os_error()).context("Не удалось очистить буфер обмена");
    }
    if unsafe { SetClipboardData(u32::from(format), data.0) }.is_null() {
        return Err(io::Error::last_os_error())
            .context("Не удалось записать данные в буфер обмена");
    }

    // Windows owns the movable block after a successful SetClipboardData.
    std::mem::forget(data);
    Ok(())
}

struct Open;

impl Drop for Open {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
    }
}

struct ClipboardMemory(HGLOBAL);

impl ClipboardMemory {
    fn write(len: usize, write: impl FnOnce(&mut [u8])) -> Result<Self> {
        let block = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, len) };
        if block.is_null() {
            return Err(io::Error::last_os_error())
                .context("Не удалось выделить память для буфера обмена");
        }
        let data = Self(block);
        let pointer = unsafe { GlobalLock(data.0) }.cast::<u8>();
        if pointer.is_null() {
            return Err(io::Error::last_os_error()).context("Не удалось записать данные буфера");
        }
        let bytes = unsafe { slice::from_raw_parts_mut(pointer, len) };
        write(bytes);
        unsafe { GlobalUnlock(data.0) };
        Ok(data)
    }

    fn text(text: &str) -> Result<Self> {
        let utf16: Vec<_> = text.encode_utf16().chain([0]).collect();
        Self::write(std::mem::size_of_val(utf16.as_slice()), |bytes| {
            for (dest, word) in bytes.as_chunks_mut::<2>().0.iter_mut().zip(utf16) {
                *dest = word.to_le_bytes();
            }
        })
    }

    fn image(image: &Pixmap) -> Result<Self> {
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: i32::try_from(image.width())?,
            biHeight: -i32::try_from(image.height())?,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: u32::try_from(image.data().len())?,
            ..Default::default()
        };
        let len = size_of::<BITMAPINFOHEADER>() + image.data().len();
        Self::write(len, |bytes| {
            let (header_bytes, output) = bytes.split_at_mut(size_of::<BITMAPINFOHEADER>());
            unsafe { ptr::write_unaligned(header_bytes.as_mut_ptr().cast(), header) };
            for (out, pixel) in output.as_chunks_mut::<4>().0.iter_mut().zip(image.pixels()) {
                let pixel = pixel.demultiply();
                *out = [pixel.blue(), pixel.green(), pixel.red(), pixel.alpha()];
            }
        })
    }
}

impl Drop for ClipboardMemory {
    fn drop(&mut self) {
        unsafe { GlobalFree(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        editor::{EditAction, Editor, Tool},
        fonts::Fonts,
        model::{Capture, Point},
    };
    use anyhow::ensure;
    use windows_sys::{
        Win32::{
            Foundation::GENERIC_ALL,
            System::{
                DataExchange::GetClipboardData,
                StationsAndDesktops::{
                    CloseDesktop, CloseWindowStation, CreateDesktopW, CreateWindowStationW,
                    GetProcessWindowStation, GetThreadDesktop, GetUserObjectInformationW, HWINSTA,
                    SetProcessWindowStation, SetThreadDesktop, UOI_FLAGS, USEROBJECTFLAGS,
                },
                Threading::GetCurrentThreadId,
            },
            UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP, WSF_VISIBLE},
        },
        w,
    };

    #[test]
    #[ignore = "run alone because it temporarily switches this test process to a private window station"]
    fn image_remains_in_the_native_clipboard_after_its_owner_window_closes() -> Result<()> {
        on_private_station(round_trip_image)
    }

    #[test]
    #[ignore = "run alone because it temporarily switches this test process to a private window station"]
    fn picker_hex_remains_in_the_native_clipboard_after_its_owner_window_closes() -> Result<()> {
        on_private_station(round_trip_text)
    }

    fn on_private_station(test: impl FnOnce() -> Result<()>) -> Result<()> {
        let previous = unsafe { GetProcessWindowStation() };
        let previous_desktop = unsafe { GetThreadDesktop(GetCurrentThreadId()) };
        let station = unsafe { CreateWindowStationW(ptr::null(), 0, GENERIC_ALL, ptr::null()) };
        ensure!(
            !station.is_null(),
            "private station: {}",
            io::Error::last_os_error()
        );
        if !is_invisible(station) {
            unsafe { CloseWindowStation(station) };
            bail!("The clipboard test requires a noninteractive window station");
        }
        let selected = unsafe { SetProcessWindowStation(station) };
        let result = if selected == 0 {
            Err(io::Error::last_os_error()).context("activate private station")
        } else {
            let desktop = unsafe {
                CreateDesktopW(
                    w!("LiveshotClipboard"),
                    ptr::null(),
                    ptr::null(),
                    0,
                    GENERIC_ALL,
                    ptr::null(),
                )
            };
            let result = if desktop.is_null() || unsafe { SetThreadDesktop(desktop) } == 0 {
                Err(io::Error::last_os_error()).context("activate private desktop")
            } else {
                test()
            };
            unsafe {
                SetProcessWindowStation(previous);
                SetThreadDesktop(previous_desktop);
                if !desktop.is_null() {
                    CloseDesktop(desktop);
                }
            }
            result
        };
        unsafe { CloseWindowStation(station) };
        result
    }

    fn is_invisible(station: HWINSTA) -> bool {
        let mut flags = USEROBJECTFLAGS::default();
        let read = unsafe {
            GetUserObjectInformationW(
                station,
                UOI_FLAGS,
                ptr::from_mut(&mut flags).cast(),
                size_of::<USEROBJECTFLAGS>() as u32,
                ptr::null_mut(),
            )
        };
        read != 0 && flags.dwFlags & WSF_VISIBLE as u32 == 0
    }

    fn round_trip_image() -> Result<()> {
        let mut pixels = Pixmap::new(700, 400).context("test frame")?;
        pixels.fill(tiny_skia::Color::WHITE);
        let mut editor = Editor::new(Capture {
            pixels,
            display: None,
            selected: false,
        });
        editor.press(Point::new(20., 30.), 6.);
        editor.release(Point::new(520., 230.));
        editor.apply(EditAction::Tool(Tool::Pen));
        editor.press(Point::new(50., 70.), 6.);
        editor.release(Point::new(120., 70.));
        let image = editor.export(&mut Fonts::default()).context("test crop")?;

        publish_from_test_window(CF_DIB, ClipboardMemory::image(&image)?)?;
        unsafe {
            ensure!(
                OpenClipboard(ptr::null_mut()) != 0,
                "read clipboard: {}",
                io::Error::last_os_error()
            );
            let _clipboard = Open;
            let memory = GetClipboardData(u32::from(CF_DIB));
            ensure!(!memory.is_null(), "no clipboard image after owner closed");
            let dib = GlobalLock(memory).cast::<u8>();
            ensure!(!dib.is_null(), "read clipboard DIB");
            let header = ptr::read_unaligned(dib.cast::<BITMAPINFOHEADER>());
            let pixels = dib.add(size_of::<BITMAPINFOHEADER>());
            let sample = ptr::read_unaligned(pixels.add((40 * 500 + 50) * 4).cast::<[u8; 4]>());
            GlobalUnlock(memory);
            assert_eq!((header.biWidth, header.biHeight), (500, -200));
            assert_eq!(sample, [58, 65, 242, 255]);
        }
        Ok(())
    }

    fn round_trip_text() -> Result<()> {
        let text = "#2D7FF9";
        publish_from_test_window(CF_UNICODETEXT, ClipboardMemory::text(text)?)?;
        unsafe {
            ensure!(OpenClipboard(ptr::null_mut()) != 0, "read clipboard");
            let _clipboard = Open;
            let memory = GetClipboardData(u32::from(CF_UNICODETEXT));
            ensure!(!memory.is_null(), "no clipboard text after owner closed");
            let pointer = GlobalLock(memory).cast::<u16>();
            ensure!(!pointer.is_null(), "read clipboard UTF-16");
            let actual = slice::from_raw_parts(pointer, text.len() + 1).to_vec();
            GlobalUnlock(memory);
            assert_eq!(actual, text.encode_utf16().chain([0]).collect::<Vec<_>>());
        }
        Ok(())
    }

    fn publish_from_test_window(format: u16, data: ClipboardMemory) -> Result<()> {
        unsafe {
            let owner = CreateWindowExW(
                0,
                w!("STATIC"),
                w!("Liveshot clipboard test"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            );
            ensure!(
                !owner.is_null(),
                "clipboard owner: {}",
                io::Error::last_os_error()
            );
            let result = publish(owner, format, data);
            DestroyWindow(owner);
            result
        }
    }
}
