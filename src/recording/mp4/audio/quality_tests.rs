use super::*;
use std::f64::consts::TAU;

fn input_tone(frame: usize, frequency: f64, amplitude: f32) -> f32 {
    (TAU * frame as f64 * frequency / RATE as f64).sin() as f32 * amplitude
}

#[test]
fn each_gain_changes_only_its_source_and_mix_has_headroom() {
    for sources in [
        AudioSources {
            microphone: false,
            system: true,
        },
        AudioSources {
            microphone: true,
            system: false,
        },
        AudioSources {
            microphone: true,
            system: true,
        },
    ] {
        for (mic, system) in [(100, 100), (50, 100), (100, 50)] {
            let mut mixer = Mixer::with_mix(
                sources,
                AudioMix {
                    cleanup: false,
                    microphone: mic,
                    system,
                },
            );
            mixer.push(true, Packet::new(0, RATE as u32, vec![[1., 0.]; 480]));
            mixer.push(false, Packet::new(0, RATE as u32, vec![[0., 1.]; 480]));
            let mut output = [[0; 2]; 960];
            mixer.render(0, &mut output);
            let scale = if sources.microphone && sources.system {
                0.5
            } else {
                1.
            };
            let expected = |level, enabled| {
                if enabled {
                    (f32::from(level) / 100. * scale * 32767.).round() as i16
                } else {
                    0
                }
            };
            assert_eq!(
                output[0],
                [
                    expected(mic, sources.microphone),
                    expected(system, sources.system)
                ]
            );
            assert_eq!(output[600], [0; 2]);
        }
    }

    let mut mixer = Mixer::new(AudioSources {
        microphone: true,
        system: true,
    });
    for mic in [false, true] {
        mixer.push(mic, Packet::new(0, RATE as u32, vec![[2., -2.]; 2]));
    }
    let mut clipped = [[0; 2]];
    mixer.render(0, &mut clipped);
    assert_eq!(clipped[0], [32767, -32767]);
}

pub(in crate::recording::mp4) fn cleanup_clip(
    samples: &[f32],
    cleanup: bool,
    block: usize,
) -> Vec<[i16; 2]> {
    let mut mixer = Mixer::with_mix(
        AudioSources {
            microphone: true,
            system: true,
        },
        AudioMix {
            cleanup,
            ..Default::default()
        },
    );
    let mut output = Vec::new();
    for (i, batch) in samples.chunks(480).enumerate() {
        let start = i * 480;
        let time = start as i64 * SECOND / RATE;
        mixer.push(
            true,
            Packet::new(time, RATE as u32, batch.iter().map(|&s| [s, s]).collect()),
        );
        mixer.push(
            false,
            Packet::new(time, RATE as u32, vec![[0.12, -0.12]; batch.len()]),
        );
        let end = (start + batch.len()).saturating_sub(480);
        let previous = output.len();
        output.resize(end, [0; 2]);
        for chunk in output[previous..].chunks_mut(block) {
            mixer.render(0, chunk);
        }
    }
    let previous = output.len();
    output.resize(samples.len(), [0; 2]);
    for chunk in output[previous..].chunks_mut(block) {
        mixer.render(0, chunk);
    }
    output
}

#[test]
fn cleanup_is_continuous_across_batches_and_leaves_music_unfiltered() {
    let input: Vec<_> = (0..RATE as usize * 4 + 17)
        .map(|i| {
            let phase = i / RATE as usize;
            let noise = input_tone(i, 380., 0.0015);
            noise
                + match phase {
                    0 => input_tone(i, 49., 0.08),
                    1 | 3 => input_tone(i, 700., 0.06) + input_tone(i, 1800., 0.02),
                    _ => 0.,
                }
        })
        .collect();
    let raw = cleanup_clip(&input, false, 480);
    let cleaned = cleanup_clip(&input, true, 480);
    assert_eq!(cleaned, cleanup_clip(&input, true, 71));
    assert_ne!(cleaned.last(), Some(&[0; 2]));
    let gain_db = |from: usize, to: usize| {
        let power = |clip: &[[i16; 2]]| {
            clip[from..to]
                .iter()
                .map(|s| f64::from(i32::from(s[0]) + i32::from(s[1])).powi(2))
                .sum::<f64>()
        };
        10. * (power(&cleaned) / power(&raw)).log10()
    };
    let breath = gain_db(9600, 40_000);
    let voice = gain_db(57_600, 88_000);
    let pause = gain_db(110_400, 129_600);
    eprintln!("breath {breath:.2} dB, voice {voice:.2} dB, pause {pause:.2} dB");
    assert!(breath <= -6. && voice.abs() <= 3. && pause <= -6.);
    assert!(raw.iter().zip(cleaned).all(|(a, b)| {
        (i32::from(a[0]) - i32::from(a[1])).abs_diff(i32::from(b[0]) - i32::from(b[1])) <= 2
    }));
}

#[test]
#[ignore = "uses the locally installed speech synthesizer"]
fn cleanup_on_control_speech_with_breath_and_background() -> anyhow::Result<()> {
    use anyhow::ensure;
    use std::{fs, process::Command};

    let dir = tempfile::tempdir()?;
    let speech = dir.path().join("speech.wav");
    #[cfg(windows)]
    let status = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech
$synth = [System.Speech.Synthesis.SpeechSynthesizer]::new()
$format = [System.Speech.AudioFormat.SpeechAudioFormatInfo]::new(48000, 'Sixteen', 'Mono')
$synth.SetOutputToWaveFile($env:LIVESHOT_SPEECH_FIXTURE, $format)
$synth.Speak('Fifty soft voices spoke. Please keep the last consonant.')
$synth.Dispose()
"#,
        ])
        .env("LIVESHOT_SPEECH_FIXTURE", &speech)
        .status()?;
    #[cfg(target_os = "macos")]
    let status = Command::new("/usr/bin/say")
        .args(["--data-format=LEI16@48000", "-o"])
        .arg(&speech)
        .arg("Fifty soft voices spoke. Please keep the last consonant.")
        .status()?;
    ensure!(status.success(), "Speech synthesis failed");
    let bytes = fs::read(speech)?;
    let mut position = 12;
    let data = loop {
        let header = bytes
            .get(position..position + 8)
            .ok_or_else(|| anyhow::anyhow!("Missing WAV data"))?;
        let size = u32::from_le_bytes(header[4..8].try_into()?) as usize;
        if &header[..4] == b"data" {
            break bytes
                .get(position + 8..position + 8 + size)
                .ok_or_else(|| anyhow::anyhow!("Truncated WAV data"))?;
        }
        position += 8 + size + size % 2;
    };
    let (speech_samples, remainder) = data.as_chunks::<2>();
    ensure!(
        !speech_samples.is_empty() && remainder.is_empty(),
        "Invalid speech PCM"
    );

    let rate = RATE as usize;
    let mut input: Vec<_> = (0..rate * 2)
        .map(|i| {
            input_tone(i, 460., 0.0015)
                + if i < rate {
                    input_tone(i, 48., 0.045) + input_tone(i, 57., 0.025)
                } else {
                    0.
                }
        })
        .collect();
    input.extend(speech_samples.iter().enumerate().map(|(i, &s)| {
        f32::from(i16::from_le_bytes(s)) / 32768. * 0.4 + input_tone(i, 460., 0.0015)
    }));
    let clean = cleanup_clip(&input, true, 480);
    let raw = cleanup_clip(&input, false, 480);
    let db = |start: usize, end: usize, band: bool| {
        let power = |clip: &[[i16; 2]]| {
            let (mut low, mut high) = (0., 0.);
            clip[start..end]
                .iter()
                .map(|frame| {
                    let x = f64::from(i32::from(frame[0]) + i32::from(frame[1]));
                    low += 0.0385 * (x - low);
                    high += 0.3592 * (x - low - high);
                    if band { high * high } else { x * x }
                })
                .sum::<f64>()
        };
        10. * (power(&clean) / power(&raw)).log10()
    };
    let breath_power = |clip: &[[i16; 2]]| {
        [48., 57.]
            .into_iter()
            .map(|freq| {
                let (x, y) =
                    clip[4800..43_200]
                        .iter()
                        .enumerate()
                        .fold((0., 0.), |(x, y), (i, frame)| {
                            let (sin, cos) = (TAU * i as f64 * freq / RATE as f64).sin_cos();
                            let sample = f64::from(i32::from(frame[0]) + i32::from(frame[1]));
                            (x + sample * sin, y + sample * cos)
                        });
                x * x + y * y
            })
            .sum::<f64>()
    };
    let breath = 10. * (breath_power(&clean) / breath_power(&raw)).log10();
    let pause = db(62_400, 81_600, false);
    let speech = db(2 * rate, input.len(), true);
    eprintln!("Speech fixture: breath {breath:.2} dB, pause {pause:.2} dB, speech {speech:.2} dB");
    ensure!(breath <= -6. && pause <= -6. && speech.abs() <= 3.);

    if let Some(dir) = std::env::var_os("LIVESHOT_AUDIO_AUDITION") {
        // Write just the synthetic mic signal, without the test music channel.
        let mut wav = Vec::new();
        let byte_count = (input.len() * 2) as u32;
        wav.extend(b"RIFF");
        wav.extend((36 + byte_count).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend([1, 0, 1, 0]);
        wav.extend((RATE as u32).to_le_bytes());
        wav.extend((RATE as u32 * 2).to_le_bytes());
        wav.extend([2, 0, 16, 0]);
        wav.extend(b"data");
        wav.extend(byte_count.to_le_bytes());
        for (name, pcm) in [("raw.wav", raw), ("clean.wav", clean)] {
            let mut file = wav.clone();
            for frame in pcm {
                let microphone =
                    (i32::from(frame[0]) + i32::from(frame[1])).clamp(-32767, 32767) as i16;
                file.extend(microphone.to_le_bytes());
            }
            fs::write(std::path::Path::new(&dir).join(name), file)?;
        }
    }
    Ok(())
}
