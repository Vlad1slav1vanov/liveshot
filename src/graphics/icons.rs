// Resource IDs in assets/icons/liveshot.rc. The shell uses the first icon for the EXE.
#[cfg(windows)]
pub(crate) const APP: u16 = 1;
#[cfg(windows)]
pub(crate) const TRAY_RECORDING: u16 = 4;

#[cfg(not(windows))]
pub(crate) const TRAY: &[u8] = include_bytes!("../../assets/icons/tray.png");
#[cfg(target_os = "macos")]
pub(crate) const TRAY_RECORDING: &[u8] = include_bytes!("../../assets/icons/tray-recording.png");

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

#[cfg(test)]
mod tests {
    use tiny_skia::Pixmap;

    fn icon_png(ico: &[u8], side: u8) -> &[u8] {
        let count = u16::from_le_bytes(ico[4..6].try_into().unwrap()) as usize;
        let entry = ico[6..6 + 16 * count]
            .as_chunks::<16>()
            .0
            .iter()
            .find(|e| e[0] == side && e[1] == side)
            .expect("missing icon size");
        let len = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
        &ico[offset..offset + len]
    }

    fn check_badge(side: u32, idle: &[u8], recording: &[u8]) {
        let idle = Pixmap::decode_png(idle).unwrap();
        let recording = Pixmap::decode_png(recording).unwrap();
        for icon in [&idle, &recording] {
            assert_eq!((icon.width(), icon.height()), (side, side));
            assert_eq!(icon.pixel(0, 0).unwrap().alpha(), 0);
        }
        let mut red = false;
        let mut rim = false;
        for y in 0..side {
            for x in 0..side {
                let before = idle.pixel(x, y).unwrap();
                let after = recording.pixel(x, y).unwrap();
                if before != after {
                    assert!(x >= side * 7 / 10 && y < side.div_ceil(3));
                    red |= after.red() > 200 && after.green() < 80;
                    rim |= after.red() > 190 && after.green() > 170 && after.blue() > 170;
                }
            }
        }
        assert!(red && rim, "missing dot or outline at {side}px");
    }

    #[test]
    fn tray_badge_preserves_logo_at_all_recording_sizes() {
        let app = include_bytes!("../../assets/icons/liveshot.ico");
        let active = include_bytes!("../../assets/icons/tray-recording.ico");
        // The ICO directory encodes 256 as zero.
        assert_eq!(
            icon_png(app, 0),
            include_bytes!("../../assets/icons/liveshot.png")
        );
        for side in [16, 20, 24, 32, 40, 48, 64] {
            check_badge(side.into(), icon_png(app, side), icon_png(active, side));
        }
        check_badge(
            36,
            include_bytes!("../../assets/icons/tray.png"),
            include_bytes!("../../assets/icons/tray-recording.png"),
        );
    }
}
