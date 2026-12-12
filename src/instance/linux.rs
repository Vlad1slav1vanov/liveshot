use crate::{app::Event, model::Command};
use anyhow::{Context, Result, bail};
use fs2::FileExt;
use std::{
    fs::{File, OpenOptions},
    io,
    os::unix::{
        fs::{DirBuilderExt, PermissionsExt},
        net::UnixDatagram,
    },
    path::PathBuf,
    time::Duration,
};
use winit::event_loop::EventLoopProxy;

pub struct Instance {
    socket: PathBuf,
    _lock: File,
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.socket);
    }
}

impl Instance {
    pub fn acquire(
        command: Command,
        proxy: EventLoopProxy<Event>,
        _background: bool,
    ) -> Result<Option<Self>> {
        let base = dirs::runtime_dir()
            .or_else(dirs::cache_dir)
            .context("Missing runtime directory")?
            .join("liveshot");

        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&base)?;

        let socket = base.join("commands.sock");
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(base.join("instance.lock"))?;

        match lock.try_lock_exclusive() {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                let socket_client = UnixDatagram::unbound()?;
                let packet = match command {
                    Command::Area => b"area".as_slice(),
                    Command::Full => b"full",
                    _ => b"settings",
                };

                for _ in 0..50 {
                    match socket_client.send_to(packet, &socket) {
                        Ok(_) => return Ok(None),
                        Err(e)
                            if matches!(
                                e.kind(),
                                io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
                            ) =>
                        {
                            std::thread::sleep(Duration::from_millis(10))
                        }
                        Err(e) => return Err(e.into()),
                    }
                }
                bail!("Running Liveshot instance did not respond");
            }
            Err(e) => return Err(e.into()),
        }

        if socket.exists() {
            std::fs::remove_file(&socket)?;
        }
        let server = UnixDatagram::bind(&socket)?;
        std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))?;

        std::thread::spawn(move || {
            let mut buf = [0; 32];
            while let Ok(n) = server.recv(&mut buf) {
                if let Ok(arg) = std::str::from_utf8(&buf[..n])
                    && let Ok(cmd) = Command::parse(arg)
                    && proxy.send_event(Event::Command(cmd)).is_err()
                {
                    break;
                }
            }
        });

        Ok(Some(Self {
            socket,
            _lock: lock,
        }))
    }
}
