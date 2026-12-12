use super::{ITEMS, TrayEvent};
use crate::graphics::icons;
pub(crate) use ::tray_icon::TrayIcon;
use ::tray_icon::{
    Icon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem},
};
use anyhow::Result;

pub fn tray(emit: impl Fn(TrayEvent) + Send + Sync + 'static) -> Result<TrayIcon> {
    let menu = Menu::new();
    for (_, id, label) in ITEMS {
        menu.append(&MenuItem::with_id(id, label, true, None))?;
    }

    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
        if let Some(&(command, _, _)) = ITEMS.iter().find(|(_, id, _)| *id == event.id.as_ref()) {
            emit(TrayEvent::Menu(command));
        }
    })));

    let (rgba, width, height) = icons::png_rgba(icons::TRAY)?;
    let icon = Icon::from_rgba(rgba, width, height)?;
    let tray = TrayIconBuilder::new()
        .with_tooltip("Liveshot")
        .with_menu(Box::new(menu));
    let tray = tray.with_icon(icon);
    Ok(tray.build()?)
}
