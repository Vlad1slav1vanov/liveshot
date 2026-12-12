use super::{
    Cancelled,
    audio::{Mixer, RATE, SECOND},
    platform,
};
use anyhow::{Result, ensure};
use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

pub(super) fn audio_until(
    writer: &mut platform::Writer,
    mixer: &mut Mixer,
    origin: i64,
    end: i64,
) -> Result<()> {
    let count = end * RATE / SECOND;
    let mut buffer = [[0i16; 2]; 1024];
    while mixer.written < count {
        let start = mixer.written;
        let size = (count - start).min(buffer.len() as i64) as usize;
        mixer.render(origin, &mut buffer[..size]);
        writer.audio(&buffer[..size], start)?;
    }
    Ok(())
}

pub(super) fn check_cancelled(stop: &Receiver<Instant>) -> Result<()> {
    if matches!(stop.try_recv(), Err(mpsc::TryRecvError::Empty)) {
        Ok(())
    } else {
        Err(Cancelled.into())
    }
}

pub(super) fn wait_for_picture(
    stop: &Receiver<Instant>,
    deadline: Instant,
    mut poll: impl FnMut() -> Result<bool>,
) -> Result<Instant> {
    loop {
        check_cancelled(stop)?;
        let frame = poll();
        let now = Instant::now();
        check_cancelled(stop)?;
        if frame? {
            return Ok(now);
        }
        ensure!(now < deadline, "Не получен первый кадр монитора");
        let interval = (deadline - now).min(Duration::from_millis(5));
        if !matches!(stop.recv_timeout(interval), Err(RecvTimeoutError::Timeout)) {
            return Err(Cancelled.into());
        }
    }
}

pub(super) fn next_frame_index(previous: i64, elapsed: i64) -> i64 {
    (previous + 1).max(elapsed * 30 / SECOND)
}
