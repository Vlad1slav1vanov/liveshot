use crate::model::Command;
use anyhow::{Context, Result};
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut, Shortcut};
use futures_util::StreamExt;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

pub(crate) enum PortalEvent {
    Command(Command),
    Labels([String; 2]),
    Unavailable(String),
    Notice(String),
}

pub const APP_ID: &str = "io.github.Vlad1slav1vanov.Liveshot";

pub async fn register() {
    static REGISTERED: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();
    REGISTERED
        .get_or_init(|| async {
            let id = APP_ID.parse().expect("valid desktop file ID");
            if let Err(error) = ashpd::register_host_app(id).await {
                // Older desktops identify the process without the Registry portal.
                eprintln!("Desktop portal identification: {error}");
            }
        })
        .await;
}

// ashpd shares a D-Bus connection across calls. Its Tokio I/O driver must
// stay alive even when a capture finishes or GlobalShortcuts is unavailable.
pub fn runtime() -> Result<&'static tokio::runtime::Runtime> {
    static PORTALS: std::sync::OnceLock<std::io::Result<tokio::runtime::Runtime>> =
        std::sync::OnceLock::new();
    PORTALS
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
        })
        .as_ref()
        .map_err(|e| anyhow::anyhow!("{e}"))
}

pub fn spawn(notify: impl Fn(PortalEvent) + Send + Sync + 'static) -> UnboundedSender<()> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    match runtime() {
        Ok(rt) => {
            rt.spawn(async move {
                if let Err(e) = listen(&notify, rx).await {
                    notify(PortalEvent::Unavailable(e.to_string()));
                }
            });
        }
        Err(e) => {
            notify(PortalEvent::Unavailable(e.to_string()));
        }
    }
    tx
}

fn labels(items: &[Shortcut]) -> [String; 2] {
    ["area", "full"].map(|id| {
        items
            .iter()
            .find(|i| i.id() == id)
            .map(|i| i.trigger_description().to_string())
            .unwrap_or_else(|| "Не назначено".into())
    })
}

async fn listen(notify: &impl Fn(PortalEvent), mut configure: UnboundedReceiver<()>) -> Result<()> {
    register().await;
    let portal = GlobalShortcuts::new().await?;
    let session = portal.create_session(Default::default()).await?;
    let mut closed = session.receive_closed().await?;
    let mut active = portal.receive_activated().await?;
    let mut changes = portal.receive_shortcuts_changed().await?;

    let actions = [
        NewShortcut::new("area", "Снять область").preferred_trigger("CTRL+ALT+a"),
        NewShortcut::new("full", "Снять весь экран").preferred_trigger("CTRL+ALT+f"),
    ];

    let response = portal
        .list_shortcuts(&session, Default::default())
        .await?
        .response()?;
    let mut bound = !response.shortcuts().is_empty();
    notify(PortalEvent::Labels(labels(response.shortcuts())));

    loop {
        tokio::select! {
            _ = closed.next() => anyhow::bail!("GlobalShortcuts session closed"),
            event = active.next() => {
                let event = event.context("Shortcut portal disconnected")?;
                if let Ok(command) = Command::parse(event.shortcut_id()) {
                    notify(PortalEvent::Command(command));
                }
            }

            event = changes.next() => {
                let event = event.context("Shortcut portal disconnected")?;
                bound = !event.shortcuts().is_empty();
                notify(PortalEvent::Labels(labels(event.shortcuts())));
            }

            action = configure.recv() => {
                if action.is_none() {
                    break;
                }

                if !bound {
                    let result = portal
                        .bind_shortcuts(&session, &actions, None, Default::default())
                        .await
                        .and_then(|response| response.response());

                    match result {
                        Ok(response) => {
                            bound = !response.shortcuts().is_empty();
                            notify(PortalEvent::Labels(labels(response.shortcuts())));
                        }
                        Err(ashpd::Error::Response(ashpd::desktop::ResponseError::Cancelled)) => {}
                        Err(e) => {
                            notify(PortalEvent::Notice(format!("Не удалось назначить сочетания. {e}")));
                        }
                    }
                } else if let Err(e) = portal.configure_shortcuts(&session, None, Default::default()).await {
                    notify(PortalEvent::Notice(format!(
                        "Назначьте сочетания Liveshot в системных настройках клавиатуры. {e}"
                    )));
                }
            }
        }
    }

    session.close().await?;
    Ok(())
}
