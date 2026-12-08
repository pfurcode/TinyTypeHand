use crate::pointer_style::AssetStore;
use crate::preferences::TapSoundChoice;
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};
use std::collections::HashMap;
use std::io::Cursor;
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const AUDIO_QUEUE_CAPACITY: usize = 32;
const AUDIO_IDLE_TIMEOUT: Duration = Duration::from_secs(30);
const AUDIO_DEVICE_RETRY_BACKOFF: Duration = Duration::from_secs(3);

const MIN_PITCH: f32 = 0.5;
const MAX_PITCH: f32 = 2.0;
const MAX_VOLUME: f32 = 1.5;

fn sanitize_pitch(pitch: f32) -> f32 {
    if pitch.is_finite() {
        pitch.clamp(MIN_PITCH, MAX_PITCH)
    } else {
        1.0
    }
}

fn sanitize_volume(volume: f32) -> f32 {
    if volume.is_finite() {
        volume.clamp(0.0, MAX_VOLUME)
    } else {
        0.0
    }
}

enum AudioCmd {
    Play(TapSoundChoice),
    PlayTypewriterKey { pitch: f32, volume: f32 },
    PlayTypewriterBell,
    PlayTypewriterZip,
    Warm,
    Shutdown,
}

pub struct TapSound {
    tx: SyncSender<AudioCmd>,
}

impl Default for TapSound {
    fn default() -> Self {
        Self::new()
    }
}

impl TapSound {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::sync_channel(AUDIO_QUEUE_CAPACITY);
        if let Err(e) = thread::Builder::new()
            .name("tinytypehand-audio".into())
            .spawn(move || audio_worker(rx))
        {
            log::warn!("Failed to spawn audio worker thread: {e}");
        }
        Self { tx }
    }

    fn send_nonblocking(&self, cmd: AudioCmd) {
        if let Err(TrySendError::Full(_)) = self.tx.try_send(cmd) {
            log::debug!("Audio queue full; dropping sound event to avoid blocking UI thread");
        }
    }

    pub fn warm(&self) {
        self.send_nonblocking(AudioCmd::Warm);
    }

    pub fn play(&self, choice: TapSoundChoice) {
        self.send_nonblocking(AudioCmd::Play(choice));
    }

    pub fn play_typewriter_key(&self, pitch: f32, volume: f32) {
        let vol = sanitize_volume(volume);
        if vol <= 0.0 {
            return;
        }
        let pitch = sanitize_pitch(pitch);
        self.send_nonblocking(AudioCmd::PlayTypewriterKey { pitch, volume: vol });
    }

    pub fn play_typewriter_bell(&self) {
        self.send_nonblocking(AudioCmd::PlayTypewriterBell);
    }

    pub fn play_typewriter_zip(&self) {
        self.send_nonblocking(AudioCmd::PlayTypewriterZip);
    }
}

impl Drop for TapSound {
    fn drop(&mut self) {
        let _ = self.tx.try_send(AudioCmd::Shutdown);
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

struct AudioOutputManager {
    output: Option<(OutputStream, OutputStreamHandle)>,
    last_used: Instant,
    next_retry_at: Option<Instant>,
    device_unavailable_logged: bool,
}

impl AudioOutputManager {
    fn new() -> Self {
        Self {
            output: None,
            last_used: Instant::now(),
            next_retry_at: None,
            device_unavailable_logged: false,
        }
    }

    fn is_open(&self) -> bool {
        self.output.is_some()
    }

    fn release_if_idle(&mut self) {
        if self.output.is_some() && self.last_used.elapsed() >= AUDIO_IDLE_TIMEOUT {
            self.output = None;
        }
    }

    fn try_open(&mut self) -> bool {
        let now = Instant::now();
        if let Some(retry_at) = self.next_retry_at {
            if now < retry_at {
                return false;
            }
        }
        match OutputStream::try_default() {
            Ok(pair) => {
                self.output = Some(pair);
                self.next_retry_at = None;
                self.device_unavailable_logged = false;
                true
            }
            Err(e) => {
                self.output = None;
                self.next_retry_at = Some(now + AUDIO_DEVICE_RETRY_BACKOFF);
                if !self.device_unavailable_logged {
                    log::info!("Audio output unavailable ({e}); continuing silently");
                    self.device_unavailable_logged = true;
                }
                false
            }
        }
    }

    fn warm(&mut self) {
        self.last_used = Instant::now();
        if self.output.is_none() {
            let _ = self.try_open();
        }
    }

    fn play_with<F>(&mut self, mut try_play: F)
    where
        F: FnMut(&OutputStreamHandle) -> bool,
    {
        self.last_used = Instant::now();
        if self.output.is_none() && !self.try_open() {
            return;
        }
        let played = self
            .output
            .as_ref()
            .is_some_and(|(_, handle)| try_play(handle));
        if !played {
            // Rebuild output stream once if the active audio device changed or disconnected.
            self.output = None;
            self.next_retry_at = None;
            if self.try_open() {
                if let Some((_, ref handle)) = self.output {
                    let _ = try_play(handle);
                }
            }
        }
    }
}

fn audio_worker(rx: Receiver<AudioCmd>) {
    let buffers = load_all_wavs();
    let mut manager = AudioOutputManager::new();

    loop {
        let cmd = if manager.is_open() {
            match rx.recv_timeout(Duration::from_secs(2)) {
                Ok(c) => Some(c),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    manager.release_if_idle();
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
            AudioCmd::Warm => manager.warm(),
            AudioCmd::Play(choice) => {
                let Some(bytes) = buffers.get(&choice).cloned() else {
                    continue;
                };
                manager.play_with(|handle| play_on_handle(handle, bytes.clone(), 1.0, 1.0));
            }
            AudioCmd::PlayTypewriterKey { pitch, volume } => {
                let pitch = sanitize_pitch(pitch);
                let volume = sanitize_volume(volume);
                if volume <= 0.0 {
                    continue;
                }
                if let Some(bytes) = buffers.get(&TapSoundChoice::Typewriter).cloned() {
                    manager.play_with(|handle| {
                        play_on_handle(handle, bytes.clone(), pitch, volume)
                    });
                } else {
                    manager.play_with(|handle| {
                        play_source(handle, TypewriterKeyClick::new(pitch, volume))
                    });
                }
            }
            AudioCmd::PlayTypewriterBell => {
                manager.play_with(|handle| play_source(handle, TypewriterBell::new()));
            }
            AudioCmd::PlayTypewriterZip => {
                manager.play_with(|handle| play_source(handle, PaperZip::new()));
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
    let speed = sanitize_pitch(speed);
    let volume = sanitize_volume(volume);
    if volume <= 0.0 {
        return true;
    }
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

/// Synthesizes a crisp mechanical typewriter key strike fallback when WAV assets aren't present.
struct TypewriterKeyClick {
    sample_idx: u32,
    total_samples: u32,
    sample_rate: u32,
    pitch: f32,
    volume: f32,
    rng: u32,
    prev_lp: f32,
}

impl TypewriterKeyClick {
    fn new(pitch: f32, volume: f32) -> Self {
        let sample_rate = 44_100;
        Self {
            sample_idx: 0,
            total_samples: (sample_rate as f32 * 0.045) as u32,
            sample_rate,
            pitch: sanitize_pitch(pitch),
            volume: sanitize_volume(volume),
            rng: 0x9E37_79B9,
            prev_lp: 0.0,
        }
    }
}

impl Iterator for TypewriterKeyClick {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.sample_idx >= self.total_samples {
            return None;
        }
        let idx = self.sample_idx;
        let t = idx as f32 / self.sample_rate as f32;
        self.sample_idx += 1;

        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        let noise = (self.rng as i32 as f32) / (i32::MAX as f32);
        let lp = self.prev_lp + 0.45 * (noise - self.prev_lp);
        let hp = lp - self.prev_lp * 0.82;
        self.prev_lp = lp;

        let attack = (t / 0.0008).min(1.0);
        let transient = (-t * 140.0).exp() * hp * 0.75;
        let body = (-t * 75.0).exp()
            * (std::f32::consts::TAU * 620.0 * self.pitch * t).sin()
            * 0.35;
        let tail_samples = 160u32;
        let remaining = self.total_samples - idx;
        let release = if remaining < tail_samples {
            remaining as f32 / tail_samples as f32
        } else {
            1.0
        };
        let raw = (transient + body) * attack * release * 0.42 * self.volume;
        Some(raw.clamp(-0.95, 0.95))
    }
}

impl Source for TypewriterKeyClick {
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
        Some(Duration::from_millis(45))
    }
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
        let idx = self.sample_idx;
        let t = idx as f32 / self.sample_rate as f32;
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

        // Smooth 15ms tail fade-out so the waveform reaches exact zero with no end-click.
        let tail_samples = (self.sample_rate as f32 * 0.015) as u32;
        let remaining = self.total_samples - idx;
        let release = if remaining < tail_samples {
            remaining as f32 / tail_samples as f32
        } else {
            1.0
        };

        Some((s * attack * release * 0.24).clamp(-0.95, 0.95))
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
    prev_lp: f32,
}

impl PaperZip {
    fn new() -> Self {
        let sample_rate = 44_100;
        Self {
            sample_idx: 0,
            total_samples: (sample_rate as f32 * 0.14) as u32,
            sample_rate,
            rng: 0x1234_5678,
            prev_lp: 0.0,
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
        let lp = self.prev_lp + alpha * (noise - self.prev_lp);
        let hp = lp - self.prev_lp * 0.78;
        self.prev_lp = lp;

        let env = (u * std::f32::consts::PI).sin().powf(0.8);
        Some((hp * env * 0.14).clamp(-0.95, 0.95))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_pitch_and_volume_bounds() {
        assert!((sanitize_pitch(1.0) - 1.0).abs() < 1e-6);
        assert!((sanitize_pitch(0.0) - MIN_PITCH).abs() < 1e-6);
        assert!((sanitize_pitch(-5.0) - MIN_PITCH).abs() < 1e-6);
        assert!((sanitize_pitch(99.0) - MAX_PITCH).abs() < 1e-6);
        assert!((sanitize_pitch(f32::NAN) - 1.0).abs() < 1e-6);
        assert!((sanitize_pitch(f32::INFINITY) - 1.0).abs() < 1e-6);

        assert!((sanitize_volume(0.75) - 0.75).abs() < 1e-6);
        assert_eq!(sanitize_volume(-1.0), 0.0);
        assert_eq!(sanitize_volume(f32::NAN), 0.0);
        assert_eq!(sanitize_volume(f32::INFINITY), 0.0);
        assert!((sanitize_volume(5.0) - MAX_VOLUME).abs() < 1e-6);
    }

    #[test]
    fn typewriter_bell_is_bounded_non_silent_and_click_free() {
        let samples: Vec<f32> = TypewriterBell::new().collect();
        assert_eq!(samples.len(), (44_100.0 * 0.48) as usize);
        assert!(samples.iter().all(|s| s.is_finite()));

        let peak = samples.iter().map(|s| s.abs()).fold(0.0_f32, f32::max);
        assert!(peak > 0.05, "bell should be audible, peak={peak}");
        assert!(peak < 0.96, "bell should never clip, peak={peak}");

        // First and last samples should be near zero to avoid speaker pops/clicks.
        assert!(samples[0].abs() < 1e-4);
        assert!(samples.last().unwrap().abs() < 1e-3);
    }

    #[test]
    fn paper_zip_is_bounded_non_silent_and_smooth() {
        let samples: Vec<f32> = PaperZip::new().collect();
        assert_eq!(samples.len(), (44_100.0 * 0.14) as usize);
        assert!(samples.iter().all(|s| s.is_finite()));

        let peak = samples.iter().map(|s| s.abs()).fold(0.0_f32, f32::max);
        assert!(peak > 0.01, "paper zip should be audible, peak={peak}");
        assert!(peak < 0.96, "paper zip should never clip, peak={peak}");
        assert!(samples[0].abs() < 1e-4);
        assert!(samples.last().unwrap().abs() < 1e-2);
    }

    #[test]
    fn typewriter_key_click_fallback_respects_bounds_and_never_clips() {
        let samples: Vec<f32> = TypewriterKeyClick::new(f32::NAN, 99.0).collect();
        assert_eq!(samples.len(), (44_100.0 * 0.045) as usize);
        assert!(samples.iter().all(|s| s.is_finite()));
        let peak = samples.iter().map(|s| s.abs()).fold(0.0_f32, f32::max);
        assert!(peak > 0.02);
        assert!(peak <= 0.95);
        assert!(samples[0].abs() < 1e-4);
        assert!(samples.last().unwrap().abs() < 5e-3);
    }

    #[test]
    fn bounded_channel_never_blocks_when_worker_stalls() {
        let (tx, _rx) = mpsc::sync_channel::<AudioCmd>(AUDIO_QUEUE_CAPACITY);
        let sound = TapSound { tx };
        // Flood far beyond capacity; must return immediately without blocking or panicking.
        for i in 0..(AUDIO_QUEUE_CAPACITY * 4) {
            sound.play(TapSoundChoice::Thock);
            sound.play_typewriter_key(1.0 + (i as f32) * 0.01, 0.8);
        }
        sound.play_typewriter_bell();
        sound.play_typewriter_zip();
        // Zero/NaN volume should be ignored early.
        sound.play_typewriter_key(1.0, 0.0);
        sound.play_typewriter_key(1.0, f32::NAN);
    }
}
