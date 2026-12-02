use super::ITEMS;
use crate::{app::Event, icons::png_rgba};
pub(crate) use ::tray_icon::TrayIcon;
use ::tray_icon::{
    Icon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem},
};
use anyhow::Result;
use winit::event_loop::EventLoopProxy;

pub fn tray(proxy: EventLoopProxy<Event>) -> Result<TrayIcon> {
    let menu = Menu::new();
    for (_, id, label) in ITEMS {
        menu.append(&MenuItem::with_id(id, label, true, None))?;
    }

    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
        if let Some(&(command, _, _)) = ITEMS.iter().find(|(_, id, _)| *id == event.id.as_ref()) {
            let _ = proxy.send_event(Event::Menu(command));
        }
    })));

    #[cfg(target_os = "macos")]
    let image = include_bytes!("../../../assets/icons/tray-light.png");
    #[cfg(target_os = "linux")]
    let image = include_bytes!("../../../assets/icons/tray-dark.png");
    let (rgba, width, height) = png_rgba(image)?;
    let icon = Icon::from_rgba(rgba, width, height)?;
    let tray = TrayIconBuilder::new()
        .with_tooltip("Liveshot")
        .with_menu(Box::new(menu));
    #[cfg(target_os = "macos")]
    let tray = tray.with_icon_templated(icon);
    #[cfg(target_os = "linux")]
    let tray = tray.with_icon(icon);
    Ok(tray.build()?)
}
