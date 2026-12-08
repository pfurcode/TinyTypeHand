use crate::pointer_style::AssetStore;
use crate::preferences::TapSoundChoice;
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};
use std::collections::HashMap;
use std::io::Cursor;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

enum AudioCmd {
    Play(TapSoundChoice),
    PlayTypewriterKey { pitch: f32, volume: f32 },
    PlayTypewriterBell,
    PlayTypewriterZip,
    Warm,
    Shutdown,
}

pub struct TapSound {
    tx: Sender<AudioCmd>,
}

impl TapSound {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("tinytypehand-audio".into())
            .spawn(move || audio_worker(rx))
            .expect("spawn audio worker");
        Self { tx }
    }

    pub fn warm(&self) {
        let _ = self.tx.send(AudioCmd::Warm);
    }

    pub fn play(&self, choice: TapSoundChoice) {
        let _ = self.tx.send(AudioCmd::Play(choice));
    }

    pub fn play_typewriter_key(&self, pitch: f32, volume: f32) {
        let _ = self
            .tx
            .send(AudioCmd::PlayTypewriterKey { pitch, volume });
    }

    pub fn play_typewriter_bell(&self) {
        let _ = self.tx.send(AudioCmd::PlayTypewriterBell);
    }

    pub fn play_typewriter_zip(&self) {
        let _ = self.tx.send(AudioCmd::PlayTypewriterZip);
    }
}

impl Drop for TapSound {
    fn drop(&mut self) {
        let _ = self.tx.send(AudioCmd::Shutdown);
    }
}

fn load_all_wavs() -> HashMap<TapSoundChoice, Arc<[u8]>> {
    let mut map = HashMap::new();
    for &choice in TapSoundChoice::ALL {
        let rel = format!("sounds/tap_{}.wav", choice.id());
        if let Some(path) = AssetStore::find_asset_path(&rel) {
            if let Ok(bytes) = std::fs::read(&path) {
                map.insert(choice, Arc::from(bytes));
            }
        }
    }
    map
}

fn audio_worker(rx: Receiver<AudioCmd>) {
    let buffers = load_all_wavs();
    let mut output: Option<(OutputStream, OutputStreamHandle)> = None;
    let mut last_used = Instant::now();
    let idle_timeout = Duration::from_secs(30);

    loop {
        let cmd = if output.is_some() {
            match rx.recv_timeout(Duration::from_secs(2)) {
                Ok(c) => Some(c),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if last_used.elapsed() >= idle_timeout {
                        output = None;
                    }
                    None
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match rx.recv() {
                Ok(c) => Some(c),
                Err(_) => break,
            }
        };

        let Some(cmd) = cmd else { continue };
        match cmd {
            AudioCmd::Shutdown => break,
            AudioCmd::Warm => {
                if output.is_none() {
                    output = OutputStream::try_default().ok();
                }
                last_used = Instant::now();
            }
            AudioCmd::Play(choice) => {
                last_used = Instant::now();
                let Some(bytes) = buffers.get(&choice) else { continue };
                if output.is_none() {
                    output = OutputStream::try_default().ok();
                }
                let played = if let Some((_, ref handle)) = output {
                    play_on_handle(handle, bytes.clone(), 1.0, 1.0)
                } else {
                    false
                };
                if !played {
                    // Rebuild output stream once if the audio device changed.
                    output = OutputStream::try_default().ok();
                    if let Some((_, ref handle)) = output {
                        let _ = play_on_handle(handle, bytes.clone(), 1.0, 1.0);
                    }
                }
            }
            AudioCmd::PlayTypewriterKey { pitch, volume } => {
                last_used = Instant::now();
                let Some(bytes) = buffers.get(&TapSoundChoice::Typewriter) else {
                    continue;
                };
                if output.is_none() {
                    output = OutputStream::try_default().ok();
                }
                let played = if let Some((_, ref handle)) = output {
                    play_on_handle(handle, bytes.clone(), pitch, volume)
                } else {
                    false
                };
                if !played {
                    output = OutputStream::try_default().ok();
                    if let Some((_, ref handle)) = output {
                        let _ = play_on_handle(handle, bytes.clone(), pitch, volume);
                    }
                }
            }
            AudioCmd::PlayTypewriterBell => {
                last_used = Instant::now();
                if output.is_none() {
                    output = OutputStream::try_default().ok();
                }
                let played = if let Some((_, ref handle)) = output {
                    play_source(handle, TypewriterBell::new())
                } else {
                    false
                };
                if !played {
                    output = OutputStream::try_default().ok();
                    if let Some((_, ref handle)) = output {
                        let _ = play_source(handle, TypewriterBell::new());
                    }
                }
            }
            AudioCmd::PlayTypewriterZip => {
                last_used = Instant::now();
                if output.is_none() {
                    output = OutputStream::try_default().ok();
                }
                let played = if let Some((_, ref handle)) = output {
                    play_source(handle, PaperZip::new())
                } else {
                    false
                };
                if !played {
                    output = OutputStream::try_default().ok();
                    if let Some((_, ref handle)) = output {
                        let _ = play_source(handle, PaperZip::new());
                    }
                }
            }
        }
    }
}

fn play_on_handle(
    handle: &OutputStreamHandle,
    bytes: Arc<[u8]>,
    speed: f32,
    volume: f32,
) -> bool {
    let cursor = Cursor::new(bytes);
    let Ok(source) = Decoder::new_wav(cursor) else {
        return false;
    };
    let Ok(sink) = Sink::try_new(handle) else {
        return false;
    };
    sink.append(source.speed(speed).amplify(volume));
    sink.detach();
    true
}

fn play_source<S>(handle: &OutputStreamHandle, source: S) -> bool
where
    S: Source<Item = f32> + Send + 'static,
{
    let Ok(sink) = Sink::try_new(handle) else {
        return false;
    };
    sink.append(source);
    sink.detach();
    true
}

/// Synthesizes a crisp mechanical typewriter carriage-return bell *ding!*.
struct TypewriterBell {
    sample_idx: u32,
    total_samples: u32,
    sample_rate: u32,
}

impl TypewriterBell {
    fn new() -> Self {
        let sample_rate = 44_100;
        Self {
            sample_idx: 0,
            total_samples: (sample_rate as f32 * 0.48) as u32,
            sample_rate,
        }
    }
}

impl Iterator for TypewriterBell {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.sample_idx >= self.total_samples {
            return None;
        }
        let t = self.sample_idx as f32 / self.sample_rate as f32;
        self.sample_idx += 1;

        let attack = (t / 0.002).min(1.0);
        let env1 = (-t * 7.5).exp();
        let env2 = (-t * 14.0).exp();
        let env3 = (-t * 24.0).exp();

        let tau = std::f32::consts::TAU;
        // Classic bright brass typewriter bell harmonics.
        let s = (tau * 2460.0 * t).sin() * 0.55 * env1
            + (tau * 4935.0 * t).sin() * 0.28 * env2
            + (tau * 7480.0 * t).sin() * 0.14 * env3
            + (tau * 3710.0 * t).sin() * 0.08 * env2;

        Some(s * attack * 0.24)
    }
}

impl Source for TypewriterBell {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        1
    }
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    fn total_duration(&self) -> Option<Duration> {
        Some(Duration::from_millis(480))
    }
}

/// Subtle, crisp paper-slide / carriage-zip sound when a typed strip exits.
struct PaperZip {
    sample_idx: u32,
    total_samples: u32,
    sample_rate: u32,
    rng: u32,
    prev: f32,
    prev2: f32,
}

impl PaperZip {
    fn new() -> Self {
        let sample_rate = 44_100;
        Self {
            sample_idx: 0,
            total_samples: (sample_rate as f32 * 0.14) as u32,
            sample_rate,
            rng: 0x1234_5678,
            prev: 0.0,
            prev2: 0.0,
        }
    }
}

impl Iterator for PaperZip {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.sample_idx >= self.total_samples {
            return None;
        }
        let u = self.sample_idx as f32 / self.total_samples as f32;
        self.sample_idx += 1;

        // Xorshift32 white noise -> gentle rising high-pass whoosh.
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        let noise = ((self.rng as i32) as f32) / (i32::MAX as f32);

        let alpha = 0.22 + 0.45 * u;
        let lp = self.prev + alpha * (noise - self.prev);
        let hp = lp - self.prev2 * 0.78;
        self.prev2 = lp;
        self.prev = lp;

        let env = (u * std::f32::consts::PI).sin().powf(0.8);
        Some(hp * env * 0.14)
    }
}

impl Source for PaperZip {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        1
    }
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    fn total_duration(&self) -> Option<Duration> {
        Some(Duration::from_millis(140))
    }
}
