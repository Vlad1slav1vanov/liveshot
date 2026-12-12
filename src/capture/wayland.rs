use super::{Capture, Command};
use anyhow::{Context, Result, ensure};
use ashpd::desktop::{
    ResponseError,
    screencast::{Screencast, SelectSourcesOptions, SourceType},
    screenshot::{AvailableTargets, Screenshot, ScreenshotOptions, ScreenshotProxy},
};
use std::{process::Stdio, time::Duration};
use tiny_skia::Pixmap;

#[derive(Debug)]
pub struct AccessRequired;

impl std::fmt::Display for AccessRequired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Для запроса доступа нажмите кнопку захвата в окне настроек.")
    }
}

impl std::error::Error for AccessRequired {}

pub fn request_access() -> Result<()> {
    crate::platform::linux::portals::runtime()?.block_on(async {
        let portal = ScreenshotProxy::new().await?;
        let response = portal
            .screenshot(None, ScreenshotOptions::default().set_interactive(false))
            .await?
            .response()?;
        drop(portal_file(&response)?);
        Ok(())
    })
}

pub fn capture(command: Command, single_monitor: Option<(u32, u32)>) -> Result<Option<Capture>> {
    let rt = crate::platform::linux::portals::runtime()?;
    let result = rt.block_on(async {
        crate::platform::linux::portals::register().await;

        if command == Command::Area {
            screenshot(&ScreenshotProxy::new().await?, true).await
        } else {
            if let Some(size) = single_monitor
                && let Ok(portal) = ScreenshotProxy::new().await
            {
                let frame = screenshot(&portal, false).await?;
                if (frame.pixels.width(), frame.pixels.height()) == size {
                    return Ok(frame);
                }
            }
            monitor().await
        }
    });
    match result {
        Err(err)
            if matches!(
                err.downcast_ref::<ashpd::Error>(),
                Some(ashpd::Error::Response(ResponseError::Cancelled))
            ) =>
        {
            Ok(None)
        }
        result => result.map(Some).context("Wayland screen capture"),
    }
}

async fn screenshot(portal: &ScreenshotProxy, area: bool) -> Result<Capture> {
    let selected = area
        && portal.version() >= 3
        && portal
            .available_targets()
            .await?
            .contains(AvailableTargets::AREA);

    let options = ScreenshotOptions::default()
        .set_interactive(selected)
        .set_target(selected.then_some(AvailableTargets::AREA));
    let response = match portal.screenshot(None, options).await?.response() {
        Err(e @ ashpd::Error::Response(ResponseError::Other)) if !selected => {
            return Err(anyhow::Error::new(e).context(AccessRequired));
        }
        response => response?,
    };

    Ok(Capture {
        pixels: Pixmap::load_png(portal_file(&response)?)?,
        display: None,
        selected,
    })
}

fn portal_file(response: &Screenshot) -> Result<tempfile::TempPath> {
    // GNOME places the result of this request in Pictures, even for an area
    // the user later cancels. Release that intermediate file after reading it.
    let path = url::Url::parse(response.uri().as_str())?
        .to_file_path()
        .map_err(|_| anyhow::anyhow!("The portal returned a non-local screenshot"))?;
    Ok(tempfile::TempPath::try_from_path(path)?)
}

async fn monitor() -> Result<Capture> {
    let portal = Screencast::new().await?;
    let session = portal.create_session(Default::default()).await?;
    let frame = monitor_frame(&portal, &session).await;
    let closed = session.close().await;

    let frame = frame?;
    closed?;
    Ok(frame)
}

async fn monitor_frame(
    portal: &Screencast,
    session: &ashpd::desktop::Session<Screencast>,
) -> Result<Capture> {
    let source = SelectSourcesOptions::default()
        .set_sources(SourceType::MONITOR)
        .set_multiple(false);
    portal.select_sources(session, source).await?.response()?;
    let response = portal
        .start(session, None, Default::default())
        .await?
        .response()?;
    let [stream] = response.streams() else {
        anyhow::bail!("Expected one monitor from the desktop portal");
    };

    let fd = portal
        .open_pipe_wire_remote(session, Default::default())
        .await?;
    let target = match stream.pipewire_serial() {
        Some(serial) => format!("target-object={serial}"),
        None => format!("path={}", stream.pipe_wire_node_id()),
    };

    // Only the child opens GStreamer. Its stdin is the portal-granted PipeWire socket.
    let mut reader = tokio::process::Command::new("gst-launch-1.0");
    reader
        .args([
            "-q",
            "pipewiresrc",
            "fd=0",
            &target,
            "num-buffers=1",
            "!",
            "videoconvert",
            "!",
            "pngenc",
            "!",
            "fdsink",
            "fd=1",
        ])
        .stdin(Stdio::from(fd))
        .kill_on_drop(true);

    let output = tokio::time::timeout(Duration::from_secs(12), reader.output()).await
        .context("No frame arrived from the selected monitor")?
        .context("Install GStreamer tools, pipewiresrc, videoconvert and pngenc for Wayland monitor capture")?;
    ensure!(
        output.status.success(),
        "PipeWire capture failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    Ok(Capture {
        pixels: Pixmap::decode_png(&output.stdout)?,
        display: None,
        selected: false,
    })
}
