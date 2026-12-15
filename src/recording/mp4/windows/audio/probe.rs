use super::*;
use crate::{
    recording::mp4::{
        audio::RATE,
        audio_probe::tone_stats,
        windows::{
            Apartment,
            writer::{Writer, verify::decoded_audio},
        },
    },
    settings::AudioSources,
};
use std::{
    fs,
    process::Command,
    thread,
    time::{Duration, Instant},
};
use tiny_skia::IntSize;
use windows::Win32::System::Com::CoCreateInstance;

fn play_fixture(path: &std::path::Path) -> Result<std::process::Child> {
    let mut wave = Vec::new();
    let bytes = (5 * RATE * 4) as u32;
    wave.extend(b"RIFF");
    wave.extend((36 + bytes).to_le_bytes());
    wave.extend(b"WAVEfmt ");
    wave.extend(16u32.to_le_bytes());
    wave.extend([1, 0, 2, 0]);
    wave.extend((RATE as u32).to_le_bytes());
    wave.extend((RATE as u32 * 4).to_le_bytes());
    wave.extend([4, 0, 16, 0]);
    wave.extend(b"data");
    wave.extend(bytes.to_le_bytes());
    for i in 0..5 * RATE {
        let sample = ((i as f64 * std::f64::consts::TAU / 48.).sin() * 12000.) as i16;
        wave.extend(sample.to_le_bytes());
        wave.extend((-sample).to_le_bytes());
    }
    fs::write(path, wave)?;
    Ok(Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "(New-Object System.Media.SoundPlayer($env:LIVESHOT_PROBE_WAVE)).PlaySync()",
        ])
        .env("LIVESHOT_PROBE_WAVE", path)
        .spawn()?)
}

fn report(stage: &str, samples: &[f64]) -> usize {
    // Remove startup, codec priming, and the natural end of the fixture.
    let first = samples
        .iter()
        .position(|x| x.abs() > 0.01)
        .expect("fixture did not reach capture");
    let start = first + RATE as usize / 5;
    let end = start + RATE as usize * 3;
    let stats = tone_stats(samples[start..end].iter().copied());
    let periodic = stats
        .dips
        .windows(2)
        .filter(|p| p[1].abs_diff(p[0] + 5760) <= 24)
        .count();
    eprintln!(
        "{stage}: rms {:.4}, min {:.2} dB max {:.2} dB, dips {}, at 120 ms intervals {periodic}",
        stats.median.sqrt(),
        stats.lowest_db,
        stats.highest_db,
        stats.dips.len()
    );
    periodic
}

#[test]
#[ignore = "plays a control tone and reads the default Windows audio devices"]
fn wasapi_control_tone_stages() -> Result<()> {
    let _apartment = Apartment::new()?;
    let devices: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
    let dir = tempfile::tempdir()?;
    for microphone in [false, true] {
        let mut system = Input::new(&devices, false)?;
        let mut mic = microphone.then(|| Input::new(&devices, true)).transpose()?;
        let mut mixer = Mixer::new(AudioSources {
            system: true,
            microphone,
        });
        let mut playback = play_fixture(&dir.path().join("control.wav"))?;
        let origin = clock();
        let start = Instant::now();
        let mut raw = Vec::new();
        let mut pcm = Vec::new();
        let mut previous = None::<(u64, u64, usize)>;
        let mut irregular = 0;
        let mut repeated = 0;
        while start.elapsed() < Duration::from_secs(8) {
            system.read(|mic, packet, position, time, flags| {
                let count = packet.samples.len();
                if let Some((prev_pos, prev_time, prev_count)) = previous {
                    let delta = time as i64 - prev_time as i64
                        - prev_count as i64 * SECOND / i64::from(packet.rate);
                    if delta.abs() > 2_500 || flags & 5 != 0 || position != prev_pos + prev_count as u64 {
                        irregular += 1;
                        if position == prev_pos + prev_count as u64 && (5_000..9_000).contains(&delta.abs()) {
                            repeated += 1;
                        }
                        if irregular <= 10 {
                            eprintln!("loopback position {position}, count {count}, QPC residual {delta} x 100 ns, flags {flags:#x}");
                        }
                    }
                }
                previous = Some((position, time, count));
                raw.extend(packet.samples.iter().map(|s| f64::from(s[0] - s[1]) * 0.5));
                mixer.push(mic, packet);
            })?;
            if let Some(mic) = &mut mic {
                mic.drain(&mut mixer)?;
            }
            let target = ((clock() - origin - SECOND / 10) * RATE / SECOND).max(0);
            let frames = (target - mixer.written).max(0) as usize;
            let at = pcm.len();
            pcm.resize(at + frames, [0; 2]);
            mixer.render(origin, &mut pcm[at..]);
            thread::sleep(Duration::from_millis(5));
        }
        ensure!(playback.wait()?.success(), "Playback failed");
        eprintln!(
            "microphone={microphone} irregular packets={irregular} contiguous with 0.5–0.9 ms jitter={repeated}"
        );
        report("WASAPI", &raw);
        let side = |s: &[i16; 2]| f64::from(i32::from(s[0]) - i32::from(s[1])) / 65536.;
        report("Mixer", &pcm.iter().map(side).collect::<Vec<_>>());

        let path = dir
            .path()
            .join(if microphone { "both.mp4" } else { "system.mp4" });
        let mut writer = Writer::new(&path, IntSize::from_wh(128, 96).unwrap(), true)?;
        for (frame, audio) in pcm.chunks(1600).enumerate() {
            writer.video(&[0; 128 * 96 * 4], frame as i64 * SECOND / 30, SECOND / 30)?;
            writer.audio(audio, frame as i64 * 1600)?;
        }
        writer.finish(pcm.len() as i64 * SECOND / RATE)?;
        let decoded = decoded_audio(&path)?.context("Missing AAC")?;
        report("AAC", &decoded.iter().map(side).collect::<Vec<_>>());
    }
    Ok(())
}

#[test]
#[ignore = "plays a control tone through the default Windows output and records with both inputs"]
fn wasapi_worker_records_clean_aac_through_the_mp4_loop() -> Result<()> {
    use crate::recording::{
        effects::Effects,
        mp4::{Frame, Options, Pictures, encode},
    };
    use crate::settings::AudioMix;
    use std::sync::mpsc;

    struct TestScreen {
        frame: Frame,
        capture: Capture,
    }
    impl Pictures for TestScreen {
        fn frame(&mut self) -> &mut Frame {
            &mut self.frame
        }
        fn poll(&mut self, mixer: &mut Mixer) -> Result<bool> {
            self.poll_audio(mixer)?;
            Ok(true)
        }
        fn poll_audio(&mut self, mixer: &mut Mixer) -> Result<()> {
            self.capture.poll(mixer)
        }
    }

    let _apartment = Apartment::new()?;
    let dir = tempfile::tempdir()?;
    let fixture = dir.path().join("control.wav");
    let path = dir.path().join("worker.mp4");
    let sources = AudioSources {
        system: true,
        microphone: true,
    };
    let capture = Capture::start(sources)?.context("Missing WASAPI worker")?;
    let mut playback = play_fixture(&fixture)?;
    let (stop, commands) = mpsc::channel();
    let mut timer = None;
    let result = encode(
        TestScreen {
            frame: Frame::new(IntSize::from_wh(128, 96).unwrap(), None)?,
            capture,
        },
        Options {
            audio: sources,
            audio_mix: AudioMix::default(),
            show_cursor: true,
            effects: Effects::default(),
            preview: false,
        },
        &path,
        &commands,
        |start| {
            timer = Some(thread::spawn(move || {
                thread::sleep(Duration::from_secs(7));
                let _ = stop.send(start + Duration::from_secs(7));
            }));
        },
    )?;
    ensure!(timer.is_some_and(|timer| timer.join().is_ok()) && playback.wait()?.success());
    ensure!(
        result.interrupted.is_none(),
        "Interrupted: {:?}",
        result.interrupted
    );
    let pcm = decoded_audio(&path)?.context("Missing AAC")?;
    let signal: Vec<_> = pcm
        .iter()
        .map(|s| f64::from(i32::from(s[0]) - i32::from(s[1])) / 65536.)
        .collect();
    ensure!(report("Native MP4 with both WASAPI clients", &signal) == 0);
    Ok(())
}
