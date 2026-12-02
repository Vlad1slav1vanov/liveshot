use anyhow::{Context, Result, bail};
use std::{io, mem::size_of, ptr, slice};
use tiny_skia::Pixmap;
use windows_sys::Win32::{
    Foundation::{GlobalFree, HGLOBAL, HWND},
    Graphics::Gdi::{BI_RGB, BITMAPINFOHEADER},
    System::{
        DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        Ole::CF_DIB,
    },
};
use winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

pub(crate) fn copy(window: &Window, image: &Pixmap) -> Result<()> {
    let RawWindowHandle::Win32(handle) = window.window_handle()?.as_raw() else {
        bail!("Нет дескриптора окна Windows");
    };
    publish(handle.hwnd.get() as HWND, image)
}

fn publish(owner: HWND, image: &Pixmap) -> Result<()> {
    let data = Dib::new(image)?;
    if unsafe { OpenClipboard(owner) } == 0 {
        return Err(io::Error::last_os_error()).context("Не удалось открыть буфер обмена");
    }
    let _clipboard = Open;
    if unsafe { EmptyClipboard() } == 0 {
        return Err(io::Error::last_os_error()).context("Не удалось очистить буфер обмена");
    }
    if unsafe { SetClipboardData(u32::from(CF_DIB), data.0) }.is_null() {
        return Err(io::Error::last_os_error()).context("Не удалось записать изображение в буфер");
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

struct Dib(HGLOBAL);

impl Dib {
    fn new(image: &Pixmap) -> Result<Self> {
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
        let block = unsafe { GlobalAlloc(GMEM_MOVEABLE, len) };
        if block.is_null() {
            return Err(io::Error::last_os_error())
                .context("Не удалось выделить память для снимка");
        }
        let data = Self(block);
        let pointer = unsafe { GlobalLock(data.0) }.cast::<u8>();
        if pointer.is_null() {
            return Err(io::Error::last_os_error()).context("Не удалось записать данные снимка");
        }

        // The freshly allocated block has room for the header and every source pixel.
        unsafe { ptr::write_unaligned(pointer.cast::<BITMAPINFOHEADER>(), header) };
        let output = unsafe {
            slice::from_raw_parts_mut(
                pointer.add(size_of::<BITMAPINFOHEADER>()),
                image.data().len(),
            )
        };
        for (out, pixel) in output.as_chunks_mut::<4>().0.iter_mut().zip(image.pixels()) {
            let pixel = pixel.demultiply();
            *out = [pixel.blue(), pixel.green(), pixel.red(), pixel.alpha()];
        }
        unsafe { GlobalUnlock(data.0) };
        Ok(data)
    }
}

impl Drop for Dib {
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
                round_trip()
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

    fn round_trip() -> Result<()> {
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
            let result = publish(owner, &image);
            DestroyWindow(owner);
            result?;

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
}
