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

pub(crate) struct Prepared(ClipboardMemory);

// SAFETY: prepare returns an exclusively owned, unlocked HGLOBAL, with no
// outstanding pointers. Only the receiver can publish it or free it on drop.
unsafe impl Send for Prepared {}

pub(crate) fn prepare(path: &std::path::Path) -> Result<Prepared> {
    let image = Pixmap::load_png(path)?;
    Ok(Prepared(ClipboardMemory::image(&image)?))
}

pub(crate) fn publish_prepared(window: &Window, image: Prepared) -> Result<()> {
    publish(owner(window)?, CF_DIB, image.0)
}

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
    let hwnd = handle.hwnd.get() as HWND;
    if unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindow(hwnd) } == 0 {
        bail!("Окно буфера обмена закрыто");
    }
    Ok(hwnd)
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
mod tests;
