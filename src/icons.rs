// Resource IDs in assets/icons/liveshot.rc. The shell uses the first icon for the EXE.
#[cfg(windows)]
pub(crate) const APP: u16 = 1;
#[cfg(windows)]
pub(crate) const TRAY_LIGHT: u16 = 2;
#[cfg(windows)]
pub(crate) const TRAY_DARK: u16 = 3;
#[cfg(windows)]
pub(crate) const TRAY_RECORDING: u16 = 4;

#[cfg(not(windows))]
pub(crate) fn png_rgba(data: &[u8]) -> anyhow::Result<(Vec<u8>, u32, u32)> {
    let image = tiny_skia::Pixmap::decode_png(data)?;
    let pixels = image
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let color = pixel.demultiply();
            [color.red(), color.green(), color.blue(), color.alpha()]
        })
        .collect();
    Ok((pixels, image.width(), image.height()))
}
