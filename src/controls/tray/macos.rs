use crate::{
    app::{
        Event,
        menu::{Request, State},
    },
    icons::png_rgba,
    model::Command,
};
use anyhow::{Context, Result};
use std::{
    cell::{Cell, RefCell},
    sync::{Arc, Mutex},
};
use tray_icon::{
    Icon, TrayIconBuilder,
    menu::{CheckMenuItem, ContextMenu, Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};
use winit::event_loop::EventLoopProxy;

unsafe extern "C" {
    fn ls_watch_record_menu(menu: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    fn ls_unwatch_record_menu(observer: *mut std::ffi::c_void);
    fn ls_record_menu_display() -> u32;
}

enum NativeRow {
    Text(MenuItem),
    Check(CheckMenuItem),
    Separator,
}

type Actions = Arc<Mutex<Vec<(String, Command, u64)>>>;

pub struct TrayIcon {
    icon: tray_icon::TrayIcon,
    actions: Actions,
    rows: RefCell<Vec<NativeRow>>,
    revision: Cell<u64>,
    menu_observer: Cell<*mut std::ffi::c_void>,
    idle_icon: Icon,
    recording_icon: Icon,
    recording: Cell<bool>,
}

pub fn tray(proxy: EventLoopProxy<Event>) -> Result<TrayIcon> {
    let actions: Actions = Default::default();
    let mapping = actions.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let action = mapping.lock().ok().and_then(|list| {
            list.iter()
                .find(|(id, _, _)| id == event.id.as_ref())
                .cloned()
        });
        if let Some((_, command, revision)) = action {
            let display = Ok(unsafe { ls_record_menu_display() });
            let _ = proxy.send_event(Event::MenuAction(Request {
                command,
                revision,
                display,
            }));
        }
    })));
    let (rgba, w, h) = png_rgba(include_bytes!("../../../assets/icons/tray-light.png"))?;
    let idle_icon = Icon::from_rgba(rgba, w, h)?;
    let recording_icon = {
        let mut rgba = vec![0; (w * h * 4) as usize];
        let r = w.min(h) as f32 * 0.34;
        for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = (i as u32 % w) as f32 + 0.5 - w as f32 / 2.;
            let y = (i as u32 / w) as f32 + 0.5 - h as f32 / 2.;
            pixel.copy_from_slice(&[
                232,
                55,
                61,
                ((r + 0.5 - x.hypot(y)).clamp(0., 1.) * 255.) as u8,
            ]);
        }
        Icon::from_rgba(rgba, w, h)?
    };
    let icon = TrayIconBuilder::new()
        .with_tooltip("Liveshot")
        .with_icon_templated(idle_icon.clone())
        .build()
        .context("Не удалось создать меню Liveshot")?;
    Ok(TrayIcon {
        icon,
        actions,
        rows: Default::default(),
        revision: Cell::default(),
        menu_observer: Cell::new(std::ptr::null_mut()),
        idle_icon,
        recording_icon,
        recording: Cell::default(),
    })
}

impl TrayIcon {
    fn replace_menu(&self, state: &State) -> Result<()> {
        let menu = Menu::new();
        let mut actions = vec![];
        let mut rows = vec![];
        for (index, row) in state.rows.iter().enumerate() {
            let id = format!("liveshot-{}-{index}", state.revision);
            if row.enabled
                && let Some(cmd) = row.action
            {
                actions.push((id.clone(), cmd, state.revision));
            }
            rows.push(if row.label.is_empty() {
                menu.append(&PredefinedMenuItem::separator())?;
                NativeRow::Separator
            } else if let Some(checked) = row.checked {
                let item = CheckMenuItem::with_id(id, &row.label, row.enabled, checked, None);
                menu.append(&item)?;
                NativeRow::Check(item)
            } else {
                let item = MenuItem::with_id(id, &row.label, row.enabled, None);
                menu.append(&item)?;
                NativeRow::Text(item)
            });
        }
        let observer = unsafe { ls_watch_record_menu(menu.ns_menu()) };
        let previous = self.menu_observer.replace(observer);
        if !previous.is_null() {
            unsafe { ls_unwatch_record_menu(previous) }
        }
        self.icon.set_menu(Some(Box::new(menu)));
        self.rows.replace(rows);
        self.revision.set(state.revision);
        if let Ok(mut map) = self.actions.lock() {
            *map = actions;
        }
        Ok(())
    }

    pub fn update(&self, state: &State) {
        if self.revision.get() != state.revision {
            if let Err(e) = self.replace_menu(state) {
                eprintln!("Не удалось обновить меню. {e:#}");
            }
        } else {
            for (native, row) in self.rows.borrow().iter().zip(&state.rows) {
                match native {
                    NativeRow::Text(item) => item.set_text(&row.label),
                    NativeRow::Check(item) => item.set_checked(row.checked.unwrap_or_default()),
                    NativeRow::Separator => {}
                }
            }
        }
        self.icon
            .set_title(state.active.then_some(state.title.as_str()));
        let _ = self.icon.set_tooltip(Some(if state.active {
            state.title.as_str()
        } else {
            "Liveshot"
        }));
        if self.recording.replace(state.recording) != state.recording {
            if state.recording {
                let _ = self.icon.set_icon(Some(self.recording_icon.clone()));
            } else {
                let _ = self.icon.set_icon_templated(Some(self.idle_icon.clone()));
            }
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        let observer = self.menu_observer.get();
        if !observer.is_null() {
            unsafe { ls_unwatch_record_menu(observer) }
        }
    }
}
