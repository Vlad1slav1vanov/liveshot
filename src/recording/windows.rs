use super::Session;
use crate::{app::Event, capture::RecordingRegion};
use anyhow::Result;
use std::path::PathBuf;
use winit::event_loop::EventLoopProxy;

impl Session {
    pub fn spawn(
        id: u64,
        region: RecordingRegion,
        show_cursor: bool,
        directory: Option<PathBuf>,
        proxy: EventLoopProxy<Event>,
    ) -> Result<Self> {
        let size = (region.width(), region.height());
        Self::spawn_with_source(id, size, directory, proxy, move || {
            let mut source = region.open(show_cursor)?;
            Ok(move |pixels: &mut Vec<u8>| source.read_frame(pixels).map(|()| true))
        })
    }
}
