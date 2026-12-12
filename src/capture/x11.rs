use crate::capture::Capture;
use anyhow::{Context, Result, ensure};
use tiny_skia::Pixmap;
use x11rb::{
    connection::Connection,
    image::{BitsPerPixel, Image, ImageOrder},
    protocol::{
        randr::ConnectionExt as _,
        xproto::{ConnectionExt as _, QueryPointerReply, Screen},
    },
};

fn screen_at_pointer(
    conn: &impl Connection,
    screen_index: usize,
) -> Result<(&Screen, QueryPointerReply)> {
    let screens = &conn.setup().roots;
    for screen in screens[screen_index..]
        .iter()
        .chain(&screens[..screen_index])
    {
        let pointer = conn.query_pointer(screen.root)?.reply()?;
        if pointer.same_screen {
            return Ok((screen, pointer));
        }
    }
    anyhow::bail!("Pointer display is unavailable")
}

pub(crate) fn physical_cursor() -> Result<(i32, i32)> {
    let (conn, screen_index) = x11rb::connect(None)?;
    let (_, pointer) = screen_at_pointer(&conn, screen_index)?;
    Ok((i32::from(pointer.root_x), i32::from(pointer.root_y)))
}

pub fn capture() -> Result<Capture> {
    let (conn, screen_index) = x11rb::connect(None)?;
    let (screen, pointer) = screen_at_pointer(&conn, screen_index)?;
    let outputs = conn.randr_get_monitors(screen.root, true)?.reply()?;

    let contains = |x: i16, y: i16, w: u16, h: u16| {
        let dx = i32::from(pointer.root_x) - i32::from(x);
        let dy = i32::from(pointer.root_y) - i32::from(y);
        (0..i32::from(w)).contains(&dx) && (0..i32::from(h)).contains(&dy)
    };
    let m = outputs
        .monitors
        .iter()
        .find(|m| contains(m.x, m.y, m.width, m.height))
        .context("No RandR monitor at pointer position")?;

    let (image, visual_id) = Image::get(&conn, screen.root, m.x, m.y, m.width, m.height)?;
    let visual = screen
        .allowed_depths
        .iter()
        .flat_map(|d| &d.visuals)
        .find(|v| v.visual_id == visual_id)
        .context("Unknown X11 visual")?;

    let masks = [visual.red_mask, visual.green_mask, visual.blue_mask];
    ensure!(
        masks.iter().all(|&m| m != 0),
        "Unsupported indexed X11 display"
    );

    let mut pixels = Pixmap::new(m.width.into(), m.height.into()).context("Empty X11 monitor")?;
    if image.bits_per_pixel() == BitsPerPixel::B32
        && image.byte_order() == ImageOrder::LsbFirst
        && masks == [0xff0000, 0xff00, 0xff]
    {
        for (src, dst) in image
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .zip(pixels.data_mut().as_chunks_mut::<4>().0.iter_mut())
        {
            dst.copy_from_slice(&[src[2], src[1], src[0], 255]);
        }
    } else {
        let channels =
            masks.map(|mask| (mask, mask.trailing_zeros(), mask >> mask.trailing_zeros()));
        for (n, rgba) in pixels
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .enumerate()
        {
            let p = image.get_pixel((n % m.width as usize) as u16, (n / m.width as usize) as u16);
            for (c, (mask, shift, max)) in rgba.iter_mut().zip(channels) {
                *c = ((((p & mask) >> shift) * 255 + max / 2) / max) as u8;
            }
            rgba[3] = 255;
        }
    }

    Ok(Capture {
        pixels,
        display: Some(crate::capture::Display::Origin(m.x.into(), m.y.into())),
        selected: false,
    })
}
