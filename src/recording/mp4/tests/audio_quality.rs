use super::*;
use crate::recording::mp4::audio::{Packet, SECOND};
use crate::recording::mp4::audio_probe::{tone_packet, tone_stats};
use anyhow::ensure;
use std::f64::consts::TAU;

#[cfg(windows)]
fn decode(path: &Path) -> Result<Option<Vec<[i16; 2]>>> {
    platform::decoded_audio(path)
}

#[cfg(target_os = "macos")]
fn decode(path: &Path) -> Result<Option<Vec<[i16; 2]>>> {
    let output = path.with_extension("pcm");
    verify_macos("--decode-audio", &[path.to_owned(), output.clone()]);
    let bytes = fs::read(output)?;
    let (frames, remainder) = bytes.as_chunks::<4>();
    ensure!(remainder.is_empty());
    Ok((!frames.is_empty()).then(|| {
        frames
            .iter()
            .map(|&[a, b, c, d]| [i16::from_le_bytes([a, b]), i16::from_le_bytes([c, d])])
            .collect()
    }))
}

fn write_control(
    path: &Path,
    sources: AudioSources,
    mix: AudioMix,
    seconds: i64,
    mut packets: impl FnMut(&mut Mixer, i64),
) -> Result<Option<Vec<[i16; 2]>>> {
    let has_audio = sources.microphone || sources.system;
    let mut writer = platform::Writer::new(path, IntSize::from_wh(128, 96).unwrap(), has_audio)?;
    let mut mixer = Mixer::with_mix(sources, mix);
    for frame in 0..seconds * 30 {
        writer.video(
            &[0; 128 * 96 * 4],
            frame * SECOND / 30,
            (frame + 1) * SECOND / 30 - frame * SECOND / 30,
        )?;
        if has_audio {
            packets(&mut mixer, frame);
            audio_until(&mut writer, &mut mixer, 0, (frame + 1) * SECOND / 30)?;
        }
    }
    writer.finish(seconds * SECOND)?;
    let decoded = decode(path)?;
    ensure!(decoded.is_some() == has_audio);
    Ok(decoded)
}

#[test]
fn continuous_tone_reaches_aac_at_a_constant_level_in_each_source_mode() -> Result<()> {
    #[cfg(windows)]
    let _apartment = platform::Apartment::new()?;
    let dir = tempfile::tempdir()?;
    for (case, (mic, both)) in [(false, false), (true, false), (false, true), (true, true)]
        .into_iter()
        .enumerate()
    {
        let path = dir.path().join(format!("jitter-{case}.mp4"));
        let sources = AudioSources {
            microphone: mic || both,
            system: !mic || both,
        };
        let mut next = 0;
        let pcm = write_control(
            &path,
            sources,
            AudioMix {
                cleanup: false,
                ..Default::default()
            },
            10,
            |mixer, frame| {
                // Deliver packets in uneven batches ahead of the writer.
                while next < (frame + 1) * 100 / 30 + 5 {
                    let mut packet = tone_packet(next, 32);
                    packet.position = Some(next as u64 * 480);
                    mixer.push(mic, packet);
                    if both {
                        let mut silent = tone_packet(next, 0);
                        silent.samples.fill([0.; 2]);
                        mixer.push(!mic, silent);
                    }
                    next += 1;
                }
            },
        )?
        .context("Missing decoded tone")?;
        let tone = pcm.get(4800..475_200).context("Incomplete decoded tone")?;
        for channel in 0..2 {
            let stats = tone_stats(tone.iter().map(|s| f64::from(s[channel])));
            eprintln!(
                "case {case} channel {channel}: {:.2} .. {:.2} dB",
                stats.lowest_db, stats.highest_db
            );
            ensure!(stats.median > 1e6 && stats.dips.is_empty() && stats.highest_db <= 3.);
        }
    }
    Ok(())
}

#[test]
fn decoded_source_levels_are_independent() -> Result<()> {
    #[cfg(windows)]
    let _apartment = platform::Apartment::new()?;
    let dir = tempfile::tempdir()?;
    let mut tone_levels = Vec::new();
    for (case, (microphone, system, mic_gain, system_gain)) in [
        (true, true, 100, 100),
        (true, true, 50, 100),
        (true, true, 100, 50),
        (true, false, 100, 100),
        (true, false, 50, 100),
        (false, true, 100, 100),
        (false, true, 100, 50),
        (false, false, 100, 100),
    ]
    .into_iter()
    .enumerate()
    {
        let path = dir.path().join(format!("levels-{case}.mp4"));
        let sources = AudioSources { microphone, system };
        let pcm = write_control(
            &path,
            sources,
            AudioMix {
                cleanup: false,
                microphone: mic_gain,
                system: system_gain,
            },
            1,
            |mixer, frame| {
                let time = frame * SECOND / 30;
                for (mic, freq) in [(true, 500.), (false, 1000.)] {
                    let data = (frame * 1600..(frame + 1) * 1600)
                        .map(|pos| {
                            let value = (pos as f64 * freq * TAU / RATE as f64).sin() as f32 * 0.3;
                            [value, value * 0.5]
                        })
                        .collect();
                    mixer.push(mic, Packet::new(time, RATE as u32, data));
                }
            },
        )?;
        if let Some(pcm) = pcm {
            let steady = pcm.get(4800..43_200).context("Incomplete decoded tones")?;
            tone_levels.push([500., 1000.].map(|freq| {
                [0, 1].map(|channel| {
                    let (x, y) = steady
                        .iter()
                        .enumerate()
                        .fold((0., 0.), |(x, y), (i, frame)| {
                            let (sin, cos) = (TAU * i as f64 * freq / RATE as f64).sin_cos();
                            let sample = f64::from(frame[channel]);
                            (x + sample * sin, y + sample * cos)
                        });
                    20. * x.hypot(y).log10()
                })
            }));
        }
    }
    for (comparison, reference, changed, other_enabled) in [
        (1, 0, 0, true),
        (2, 0, 1, true),
        (4, 3, 0, false),
        (6, 5, 1, false),
    ] {
        let levels = tone_levels[comparison];
        let [left, right] = levels[changed];
        ensure!(
            (left - right - 6.).abs() <= 1.,
            "Case {comparison}: unexpected stereo balance"
        );
        for channel in 0..2 {
            let changes =
                [0, 1].map(|tone| levels[tone][channel] - tone_levels[reference][tone][channel]);
            eprintln!(
                "case {comparison} channel {channel}: mic {:+.2} dB, system {:+.2} dB",
                changes[0], changes[1]
            );
            ensure!((changes[changed] + 6.).abs() <= 1.);
            if other_enabled {
                ensure!(changes[1 - changed].abs() <= 1.);
            }
        }
    }
    Ok(())
}

#[test]
fn final_drain_keeps_pending_audio_before_stop_only() -> Result<()> {
    struct Tail {
        image: Frame,
        origin: i64,
        polls: usize,
    }
    impl Pictures for Tail {
        fn frame(&mut self) -> &mut Frame {
            &mut self.image
        }
        fn poll(&mut self, _: &mut Mixer) -> Result<bool> {
            self.origin = platform::clock();
            Ok(true)
        }
        fn poll_audio(&mut self, mixer: &mut Mixer) -> Result<()> {
            self.polls += 1;
            if self.polls == 2 {
                let samples = (0..RATE)
                    .map(|i| {
                        let value = (TAU * i as f64 / 48.).sin() as f32 * 0.5;
                        if (14_400..19_200).contains(&i) {
                            [value, 0.]
                        } else if (33_600..38_400).contains(&i) {
                            [0., value]
                        } else {
                            [0.; 2]
                        }
                    })
                    .collect();
                mixer.push(false, Packet::new(self.origin, RATE as u32, samples));
            }
            Ok(())
        }
    }
    #[cfg(windows)]
    let _apartment = platform::Apartment::new()?;
    let dir = tempfile::tempdir()?;
    let clip = dir.path().join("tail.mp4");
    let (stop, commands) = mpsc::channel();
    let result = encode(
        Tail {
            image: Frame::new(IntSize::from_wh(128, 96).unwrap(), None)?,
            origin: 0,
            polls: 0,
        },
        Options {
            audio: AudioSources {
                microphone: false,
                system: true,
            },
            audio_mix: AudioMix::default(),
            show_cursor: true,
            effects: Effects::default(),
            preview: false,
        },
        &clip,
        &commands,
        |start| {
            stop.send(start + Duration::from_millis(500)).unwrap();
        },
    )?;
    ensure!(result.duration == Duration::from_millis(500) && result.interrupted.is_none());
    let pcm = decode(&clip)?.context("Missing AAC")?;
    ensure!(pcm.iter().any(|s| s[0].unsigned_abs() > 9000));
    ensure!(pcm.iter().all(|s| s[1].unsigned_abs() < 500));
    Ok(())
}

#[test]
fn desktop_read_stall_does_not_render_audio_ahead_of_capture() -> Result<()> {
    struct Stalling {
        image: Frame,
        origin: Option<i64>,
        next: i64,
        polls: u32,
    }
    impl Pictures for Stalling {
        fn frame(&mut self) -> &mut Frame {
            &mut self.image
        }
        fn poll(&mut self, mixer: &mut Mixer) -> Result<bool> {
            self.origin.get_or_insert_with(platform::clock);
            self.poll_audio(mixer)?;
            self.polls += 1;
            if self.polls == 6 {
                thread::sleep(Duration::from_millis(250));
            }
            Ok(self.polls == 1)
        }
        fn poll_audio(&mut self, mixer: &mut Mixer) -> Result<()> {
            let origin = self.origin.context("Missing audio clock")?;
            let ready = (platform::clock() - origin) / (SECOND / 100);
            while self.next < ready {
                let mut packet = tone_packet(self.next, 32);
                packet.position = Some(self.next as u64 * 480);
                packet.time += origin;
                mixer.push(false, packet);
                self.next += 1;
            }
            Ok(())
        }
    }

    #[cfg(windows)]
    let _apartment = platform::Apartment::new()?;
    let dir = tempfile::tempdir()?;
    let clip = dir.path().join("stall.mp4");
    let (stop, commands) = mpsc::channel();
    let mut timer = None;
    encode(
        Stalling {
            image: Frame::new(IntSize::from_wh(128, 96).unwrap(), None)?,
            origin: None,
            next: 0,
            polls: 0,
        },
        Options {
            audio: AudioSources {
                microphone: false,
                system: true,
            },
            audio_mix: AudioMix::default(),
            show_cursor: true,
            effects: Effects::default(),
            preview: false,
        },
        &clip,
        &commands,
        |start| {
            timer = Some(thread::spawn(move || {
                thread::sleep(Duration::from_millis(900));
                stop.send(start + Duration::from_millis(900)).unwrap();
            }));
        },
    )?;
    timer.unwrap().join().unwrap();
    let pcm = decode(&clip)?.context("Missing AAC")?;
    let stats = tone_stats(pcm[4800..38_400].iter().map(|s| f64::from(s[0])));
    ensure!(
        stats.median > 1e6 && stats.dips.is_empty() && stats.highest_db <= 3.,
        "Decoded level varied from {:.2} to {:.2} dB",
        stats.lowest_db,
        stats.highest_db
    );
    Ok(())
}

#[test]
#[ignore = "encodes and decodes a ten-minute control MP4"]
fn ten_minute_control_mp4_with_audio_clock_drift() -> Result<()> {
    #[cfg(windows)]
    let _apartment = platform::Apartment::new()?;
    const SECONDS: i64 = 600;
    let flashes = [2, 598];
    let dir = tempfile::tempdir()?;
    let clip = dir.path().join("ten-minute.mp4");
    let mut writer = platform::Writer::new(&clip, IntSize::from_wh(128, 96).unwrap(), true)?;
    let mut mixer = Mixer::with_mix(
        AudioSources {
            microphone: true,
            system: true,
        },
        AudioMix::default(),
    );
    let mut counts = [0i64; 2];
    let mut frame = 0;
    let mut stalls = Vec::new();
    while frame < SECONDS * 30 {
        let start = frame * SECOND / 30;
        let step = if frame % 900 == 120 {
            stalls.push(frame);
            8
        } else {
            1
        };
        let end = (frame + step) * SECOND / 30;
        let bright = flashes.iter().any(|&s| frame == s * 30);
        writer.video(
            &[if bright { 255 } else { 0 }; 128 * 96 * 4],
            start,
            end - start,
        )?;
        for (i, (rate, drift, delay)) in [(44_100, 1.0002, 0.02), (48_000, 0.9998, 0.06)]
            .into_iter()
            .enumerate()
        {
            let count = rate / 100;
            let tick = f64::from(SECOND as i32) * drift / f64::from(rate);
            let delay = delay * SECOND as f64;
            while delay + counts[i] as f64 * tick < (end + SECOND / 10) as f64 {
                let position = counts[i];
                let time = delay + position as f64 * tick;
                let data = (position..position + i64::from(count))
                    .map(|pos| {
                        let t = (delay + pos as f64 * tick) / SECOND as f64;
                        let mark = flashes
                            .iter()
                            .any(|&flash| (flash as f64..flash as f64 + 0.06).contains(&t));
                        let value = (TAU * 1000. * t).sin() as f32 * if mark { 0.60 } else { 0.04 };
                        if i == 0 { [value, 0.] } else { [0., value] }
                    })
                    .collect();
                let mut packet = Packet::new(time as i64, rate as u32, data);
                packet.position = Some(position as u64);
                mixer.push(i == 0, packet);
                counts[i] += i64::from(count);
            }
        }
        audio_until(&mut writer, &mut mixer, 0, end)?;
        frame += step;
    }
    writer.finish(SECONDS * SECOND)?;
    let pcm = decode(&clip)?.context("Missing AAC")?;
    ensure!(pcm.len().abs_diff((SECONDS * RATE) as usize) <= 2048);
    #[cfg(windows)]
    let timestamps = platform::video_flashes(&clip)?;
    #[cfg(target_os = "macos")]
    let timestamps: Vec<i64> = {
        let output = dir.path().join("flashes.txt");
        verify_macos("--decode-flashes", &[clip, output.clone()]);
        fs::read_to_string(output)?
            .lines()
            .map(str::parse)
            .collect::<std::result::Result<_, _>>()?
    };
    ensure!(timestamps.len() == 2, "Unexpected number of flashes");
    for pts in timestamps {
        let expected = pts * RATE / SECOND;
        let from = (expected - RATE / 5) as usize;
        let until = (expected + RATE / 5) as usize;
        for channel in 0..2 {
            let impulse = pcm[from..until]
                .iter()
                .position(|sample| sample[channel].unsigned_abs() > 6000)
                .context("Missing audio marker")?
                + from;
            let offset = impulse as i64 - expected;
            eprintln!(
                "Flash at {:.3} s, source {channel}, offset {:.2} ms",
                pts as f64 / SECOND as f64,
                offset as f64 * 1000. / RATE as f64
            );
            ensure!(offset.abs() <= RATE / 10);
        }
    }
    for at in stalls {
        let from = (at * RATE / 30 - 4800) as usize;
        let until = (at * RATE / 30 + 18_000) as usize;
        for channel in 0..2 {
            let stats = tone_stats(pcm[from..until].iter().map(|s| f64::from(s[channel])));
            ensure!(
                stats.median > 10_000. && stats.dips.is_empty() && stats.highest_db <= 3.,
                "Audio interruption near video stall at frame {at}, source {channel}, {:.2} to {:.2} dB",
                stats.lowest_db,
                stats.highest_db
            );
        }
    }
    Ok(())
}
