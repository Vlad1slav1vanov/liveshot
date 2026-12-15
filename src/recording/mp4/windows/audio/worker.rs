use super::super::Apartment;
use super::{Input, Mixer, Packet, SECOND};
use crate::settings::AudioSources;
use anyhow::{Context, Result, anyhow};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        mpsc::{self, RecvTimeoutError},
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use windows::Win32::{
    Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator},
    System::Com::{CLSCTX_ALL, CoCreateInstance},
};

#[derive(Default)]
struct Queue {
    packets: VecDeque<Packet>,
    ticks: i64,
}

fn duration(packet: &Packet) -> i64 {
    packet.samples.len() as i64 * SECOND / i64::from(packet.rate)
}

impl Queue {
    fn push(&mut self, packet: Packet) {
        self.ticks += duration(&packet);
        self.packets.push_back(packet);
        let mut dropped = false;
        while self.ticks > 2 * SECOND || self.packets.len() > 512 {
            if let Some(packet) = self.packets.pop_front() {
                self.ticks -= duration(&packet);
                dropped = true;
            }
        }
        if dropped && let Some(packet) = self.packets.front_mut() {
            packet.discontinuity = true;
        }
    }
}

fn open_selected<T>(
    sources: AudioSources,
    mut open: impl FnMut(bool) -> Result<T>,
) -> Result<Vec<(bool, T)>> {
    [(false, sources.system), (true, sources.microphone)]
        .into_iter()
        .filter(|&(_, enabled)| enabled)
        .map(|(mic, _)| {
            let name = if mic {
                "Микрофон"
            } else {
                "Системный звук"
            };
            Ok((mic, open(mic).context(name)?))
        })
        .collect()
}

pub(in crate::recording::mp4::windows) struct Capture {
    queues: Arc<Mutex<[Queue; 2]>>,
    stop: mpsc::Sender<()>,
    error: mpsc::Receiver<anyhow::Error>,
    thread: Option<JoinHandle<()>>,
}

impl Capture {
    pub fn start(sources: AudioSources) -> Result<Option<Self>> {
        if !sources.system && !sources.microphone {
            return Ok(None);
        }
        let queues = Arc::<Mutex<[Queue; 2]>>::default();
        let write = Arc::clone(&queues);
        let (stop, commands) = mpsc::channel();
        let (ready, startup) = mpsc::channel();
        let (report, error) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("liveshot-audio".into())
            .spawn(move || {
                let result = (|| -> Result<()> {
                    let _apartment = Apartment::new()?;
                    let devices: IMMDeviceEnumerator =
                        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
                    let mut inputs = open_selected(sources, |mic| Input::new(&devices, mic))?;
                    if ready.send(()).is_err() {
                        return Ok(());
                    }
                    loop {
                        for (mic, input) in &mut inputs {
                            input
                                .read(|_, packet, _, _, _| {
                                    // The consumer holds this lock only to exchange the queues.
                                    write.lock().unwrap_or_else(|e| e.into_inner())
                                        [usize::from(*mic)]
                                    .push(packet);
                                })
                                .context(if *mic {
                                    "Микрофон"
                                } else {
                                    "Системный звук"
                                })?;
                        }
                        match commands.recv_timeout(Duration::from_millis(4)) {
                            Err(RecvTimeoutError::Timeout) => {}
                            _ => return Ok(()),
                        }
                    }
                })();
                if let Err(failure) = result {
                    let _ = report.send(failure);
                }
            })?;
        let capture = Self {
            queues,
            stop,
            error,
            thread: Some(thread),
        };
        if startup.recv().is_err() {
            return Err(capture
                .error
                .try_recv()
                .unwrap_or_else(|_| anyhow!("Не удалось запустить захват звука")));
        }
        Ok(Some(capture))
    }

    pub fn poll(&mut self, mixer: &mut Mixer) -> Result<()> {
        let queues = std::mem::take(&mut *self.queues.lock().unwrap_or_else(|e| e.into_inner()));
        for (i, queue) in queues.into_iter().enumerate() {
            for packet in queue.packets {
                mixer.push(i == 1, packet);
            }
        }
        self.error.try_recv().map_or(Ok(()), Err)
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::mp4::audio_probe::{tone_packet, tone_stats};
    use std::cell::Cell;

    #[test]
    fn disabled_inputs_are_skipped_and_first_client_is_dropped_on_second_failure() {
        for system in [false, true] {
            for microphone in [false, true] {
                let sources = AudioSources { system, microphone };
                let inputs = open_selected(sources, Ok).unwrap();
                assert_eq!(inputs.len(), usize::from(system) + usize::from(microphone));
                assert!(inputs.iter().all(|&(mic, same)| mic == same));
            }
        }
        struct Client<'a>(&'a Cell<bool>);
        impl Drop for Client<'_> {
            fn drop(&mut self) {
                self.0.set(true);
            }
        }
        let dropped = Cell::new(false);
        let result = open_selected(
            AudioSources {
                system: true,
                microphone: true,
            },
            |mic| {
                if mic {
                    Err(anyhow!("Test failure"))
                } else {
                    Ok(Client(&dropped))
                }
            },
        );
        assert!(result.is_err() && dropped.get());
        assert!(
            Capture::start(AudioSources {
                system: false,
                microphone: false
            })
            .unwrap()
            .is_none()
        );
    }

    #[test]
    fn a_quarter_second_encoder_stall_preserves_audio() {
        let mut queue = Queue::default();
        for index in 0..25 {
            queue.push(tone_packet(index, 32));
        }
        let mut mixer = Mixer::new(AudioSources {
            system: true,
            microphone: false,
        });
        for packet in queue.packets {
            mixer.push(false, packet);
        }
        let mut output = vec![[0; 2]; 12_000];
        mixer.render(0, &mut output);
        let stats = tone_stats(output.iter().map(|s| f64::from(s[0])));
        assert!(stats.dips.is_empty());
    }

    #[test]
    fn overflowing_one_input_retains_the_other_and_marks_one_gap() {
        let mut queues = [Queue::default(), Queue::default()];
        for index in 0..220 {
            queues[0].push(tone_packet(index, 0));
        }
        queues[1].push(tone_packet(0, 0));
        assert_eq!(queues[0].packets.len(), 200);
        assert_eq!(
            queues[0].packets.iter().filter(|p| p.discontinuity).count(),
            1
        );
        assert_eq!(queues[1].packets.len(), 1);
        assert!(!queues[1].packets[0].discontinuity);
        let mut mixer = Mixer::new(AudioSources {
            system: true,
            microphone: true,
        });
        for packet in queues[0].packets.drain(..) {
            mixer.push(false, packet);
        }
        for packet in queues[1].packets.drain(..) {
            mixer.push(true, packet);
        }
        let mut output = vec![[0; 2]; 11_000];
        mixer.render(0, &mut output);
        assert!(output[..480].iter().any(|&s| s != [0; 2]));
        assert!(output[480..9600].iter().all(|&s| s == [0; 2]));
        assert!(output[9600..].iter().any(|&s| s != [0; 2]));
    }
}
