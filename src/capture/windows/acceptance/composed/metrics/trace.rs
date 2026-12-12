use anyhow::Result;
use serde::Deserialize;
use std::{
    fs::File,
    io::{BufRead, BufReader},
    path::Path,
};
#[derive(Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub(super) enum TraceEvent {
    CaptureRequested {
        ticks: u64,
    },
    Input {
        ticks: u64,
        tag: usize,
        gesture: u32,
        x: f32,
        y: f32,
    },
    RedrawRequested {
        ticks: u64,
    },
    CompositionStarted {
        ticks: u64,
        frame: u32,
        gesture: u32,
        input_ticks: Option<u64>,
        geometry_ticks: Option<u64>,
    },
    BufferAcquired {
        started: u64,
        ticks: u64,
        frame: u32,
    },
    Presented {
        ticks: u64,
        frame: u32,
        reason: String,
        ok: bool,
    },
    #[serde(other)]
    Other,
}

pub(super) fn read_trace(file: &Path) -> Result<Vec<TraceEvent>> {
    BufReader::new(File::open(file)?)
        .lines()
        .map(|line| Ok(serde_json::from_str(&line?)?))
        .collect()
}
