use crate::{app::Event, model::Command};
use anyhow::{Context, Result, bail};
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null,
    sync::Arc,
    thread::{self, JoinHandle},
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, GetLastError, HANDLE, WAIT_OBJECT_0},
    System::StationsAndDesktops::{
        GetProcessWindowStation, GetThreadDesktop, GetUserObjectInformationW, UOI_NAME,
    },
    System::Threading::{
        CreateEventW, EVENT_MODIFY_STATE, GetCurrentThreadId, INFINITE, OpenEventW, SetEvent,
        WaitForMultipleObjects,
    },
};
use winit::event_loop::EventLoopProxy;

const ACTIONS: [Command; 3] = [Command::Settings, Command::Area, Command::Full];

// A window station and desktop have their own UI and input queue.
fn user_object_name(handle: HANDLE) -> io::Result<Vec<u16>> {
    let mut bytes = 0;
    unsafe { GetUserObjectInformationW(handle, UOI_NAME, std::ptr::null_mut(), 0, &mut bytes) };
    if bytes == 0 {
        return Err(io::Error::last_os_error());
    }

    let mut name = vec![0; bytes as usize / 2];
    if unsafe {
        GetUserObjectInformationW(
            handle,
            UOI_NAME,
            name.as_mut_ptr().cast(),
            bytes,
            &mut bytes,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }

    name.truncate(name.iter().position(|&c| c == 0).unwrap_or(name.len()));
    Ok(name)
}

fn event_names() -> io::Result<[Vec<u16>; 3]> {
    let station = user_object_name(unsafe { GetProcessWindowStation() })?;
    let desktop = user_object_name(unsafe { GetThreadDesktop(GetCurrentThreadId()) })?;
    Ok(ACTIONS.map(|command| {
        // Prefix the station length to keep names such as A.B/C and A/B.C distinct.
        format!("Local\\Liveshot.51c536df.{}.", station.len())
            .encode_utf16()
            .chain(station.iter().copied())
            .chain(desktop.iter().copied())
            .chain(format!(".{command:?}").encode_utf16())
            .chain([0])
            .collect()
    }))
}

fn owned(handle: HANDLE) -> io::Result<OwnedHandle> {
    if handle.is_null() {
        Err(io::Error::last_os_error())
    } else {
        // The caller has just acquired a new kernel handle.
        Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
    }
}

fn event(name: Option<&[u16]>) -> io::Result<(OwnedHandle, bool)> {
    unsafe {
        let handle = CreateEventW(null(), 0, 0, name.map_or(null(), |n| n.as_ptr()));
        let existed = GetLastError() == ERROR_ALREADY_EXISTS;
        Ok((owned(handle)?, existed))
    }
}

fn forward(name: &[u16]) -> Result<()> {
    for _ in 0..100 {
        match owned(unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr()) }) {
            Ok(handle) => {
                if unsafe { SetEvent(handle.as_raw_handle()) } == 0 {
                    return Err(io::Error::last_os_error().into());
                }
                return Ok(());
            }
            Err(e) if e.raw_os_error() == Some(ERROR_FILE_NOT_FOUND as i32) => {
                thread::sleep(Duration::from_millis(10))
            }
            Err(e) => return Err(e.into()),
        }
    }
    bail!("Запущенный экземпляр Liveshot не готов принять команду")
}

pub struct Instance {
    stop: Arc<OwnedHandle>,
    listener: Option<JoinHandle<()>>,
}

impl Instance {
    pub fn acquire(
        command: Command,
        proxy: EventLoopProxy<Event>,
        background: bool,
    ) -> Result<Option<Self>> {
        // Creating the first named event elects one owner atomically within the logon session.
        let names = event_names()?;
        let (settings, existed) = event(Some(&names[0]))?;
        if existed {
            if background {
                return Ok(None);
            }
            let index = ACTIONS
                .iter()
                .position(|&action| action == command)
                .context("Неизвестная команда")?;
            forward(&names[index])?;
            return Ok(None);
        }

        let (area, _) = event(Some(&names[1]))?;
        let (full, _) = event(Some(&names[2]))?;
        let stop = Arc::new(event(None)?.0);
        let shutdown = Arc::clone(&stop);

        let listener = thread::Builder::new()
            .name("liveshot-commands".into())
            .spawn(move || {
                let handles = [
                    shutdown.as_raw_handle(),
                    settings.as_raw_handle(),
                    area.as_raw_handle(),
                    full.as_raw_handle(),
                ];

                loop {
                    let result = unsafe {
                        WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, INFINITE)
                    };
                    let Some(&action) = result
                        .checked_sub(WAIT_OBJECT_0 + 1)
                        .and_then(|i| ACTIONS.get(i as usize))
                    else {
                        break;
                    };
                    if proxy.send_event(Event::Command(action)).is_err() {
                        break;
                    }
                }
            })?;

        Ok(Some(Self {
            stop,
            listener: Some(listener),
        }))
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            SetEvent(self.stop.as_raw_handle());
        }
        if let Some(listener) = self.listener.take() {
            let _ = listener.join();
        }
    }
}
