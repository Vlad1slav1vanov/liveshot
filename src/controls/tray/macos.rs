use super::{Request, TrayEvent, View};
use crate::{graphics::icons, model::Command};
use anyhow::{Context, Result};
use std::{
    cell::{Cell, RefCell},
    sync::{Arc, Mutex},
};
use tray_icon::{
    Icon, TrayIconBuilder,
    menu::{CheckMenuItem, ContextMenu, Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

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

pub fn tray(emit: impl Fn(TrayEvent) + Send + Sync + 'static) -> Result<TrayIcon> {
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
            emit(TrayEvent::Action(Request {
                command,
                revision,
                display,
            }));
        }
    })));
    let load_icon = |png| -> Result<Icon> {
        let (rgba, width, height) = icons::png_rgba(png)?;
        Ok(Icon::from_rgba_with_scale(rgba, width, height, 2.)?)
    };
    let idle_icon = load_icon(icons::TRAY)?;
    let recording_icon = load_icon(icons::TRAY_RECORDING)?;
    let icon = TrayIconBuilder::new()
        .with_tooltip("Liveshot")
        .with_icon(idle_icon.clone())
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
    fn replace_menu(&self, state: &View) -> Result<()> {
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

    pub fn update(&self, state: &View) -> Result<()> {
        if self.revision.get() != state.revision {
            self.replace_menu(state)?;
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
        self.icon.set_tooltip(Some(if state.active {
            state.title.as_str()
        } else {
            "Liveshot"
        }))?;
        if self.recording.get() != state.recording {
            let icon = if state.recording {
                &self.recording_icon
            } else {
                &self.idle_icon
            };
            self.icon.set_icon(Some(icon.clone()))?;
            self.recording.set(state.recording);
        }
        Ok(())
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
