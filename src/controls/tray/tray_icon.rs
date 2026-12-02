use super::{ITEMS, icon_pixels};
use crate::app::Event;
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

    Ok(TrayIconBuilder::new()
        .with_tooltip("Liveshot")
        .with_menu(Box::new(menu))
        .with_icon(Icon::from_rgba(icon_pixels(), 32, 32)?)
        .build()?)
}
