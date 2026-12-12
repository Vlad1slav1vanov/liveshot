use tiny_skia::Pixmap;

pub(crate) fn pixel_at(
    pixels: &Pixmap,
    origin: (i32, i32),
    position: (i32, i32),
) -> Option<(u32, u32)> {
    let x = u32::try_from(position.0.checked_sub(origin.0)?).ok()?;
    let y = u32::try_from(position.1.checked_sub(origin.1)?).ok()?;
    (x < pixels.width() && y < pixels.height()).then_some((x, y))
}

pub(crate) fn hex_at(pixels: &Pixmap, (x, y): (u32, u32)) -> Option<String> {
    let color = pixels.pixel(x, y)?;
    Some(crate::model::rgb_hex([
        color.red(),
        color.green(),
        color.blue(),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_distinguishes_adjacent_pixels_and_display_edges() {
        let mut left = Pixmap::new(2, 1).unwrap();
        left.data_mut()
            .copy_from_slice(&[0, 127, 162, 255, 45, 127, 249, 255]);
        let right = Pixmap::new(2, 2).unwrap();
        let origin = (-2, -1);
        for (position, expected) in [((-2, -1), "#007FA2"), ((-1, -1), "#2D7FF9")] {
            let pixel = pixel_at(&left, origin, position).unwrap();
            assert_eq!(hex_at(&left, pixel).as_deref(), Some(expected));
        }
        assert_eq!(pixel_at(&left, origin, (0, -1)), None);
        assert_eq!(pixel_at(&right, (0, -1), (0, -1)), Some((0, 0)));
        assert_eq!(pixel_at(&right, (0, 0), (0, -1)), None);
        assert_eq!(pixel_at(&right, (0, 0), (1, 1)), Some((1, 1)));
        assert_eq!(pixel_at(&right, (0, 0), (2, 1)), None);
    }
}
