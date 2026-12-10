use crate::pointer_style::AssetStore;
use crate::preferences::TapSoundChoice;
use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};
use std::collections::{HashMap, VecDeque};
use std::io::Cursor;
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const AUDIO_QUEUE_CAPACITY: usize = 32;
const AUDIO_IDLE_TIMEOUT: Duration = Duration::from_secs(30);
const AUDIO_INACTIVE_IDLE_TIMEOUT: Duration = Duration::from_secs(3);
const AUDIO_DEVICE_RETRY_BASE_BACKOFF: Duration = Duration::from_secs(2);
const AUDIO_DEVICE_RETRY_MAX_BACKOFF: Duration = Duration::from_secs(15);
const AUDIO_DEVICE_CHECK_INTERVAL: Duration = Duration::from_secs(2);
const STALE_SINK_TIMEOUT: Duration = Duration::from_millis(1800);
const MAX_CONCURRENT_SINKS: usize = 12;
const MIN_TAP_RETRIGGER_GAP: Duration = Duration::from_millis(25);
const MIN_TYPEWRITER_KEY_RETRIGGER_GAP: Duration = Duration::from_millis(12);
const MIN_EFFECT_RETRIGGER_GAP: Duration = Duration::from_millis(40);

const MIN_PITCH: f32 = 0.5;
const MAX_PITCH: f32 = 2.0;
const MAX_VOLUME: f32 = 1.5;

#[derive(Default)]
struct RetriggerLimiter {
    last_tap: Option<Instant>,
    last_key: Option<Instant>,
    last_bell: Option<Instant>,
    last_zip: Option<Instant>,
}

impl RetriggerLimiter {
    fn check_and_stamp(slot: &mut Option<Instant>, now: Instant, min_gap: Duration) -> bool {
        if let Some(prev) = *slot {
            if now.saturating_duration_since(prev) < min_gap {
                return false;
            }
        }
        *slot = Some(now);
        true
    }

    fn allow_tap(&mut self, now: Instant) -> bool {
        Self::check_and_stamp(&mut self.last_tap, now, MIN_TAP_RETRIGGER_GAP)
    }

    fn allow_key(&mut self, now: Instant) -> bool {
        Self::check_and_stamp(&mut self.last_key, now, MIN_TYPEWRITER_KEY_RETRIGGER_GAP)
    }

    fn allow_bell(&mut self, now: Instant) -> bool {
        Self::check_and_stamp(&mut self.last_bell, now, MIN_EFFECT_RETRIGGER_GAP)
    }

    fn allow_zip(&mut self, now: Instant) -> bool {
        Self::check_and_stamp(&mut self.last_zip, now, MIN_EFFECT_RETRIGGER_GAP)
    }
}

/// Prunes finished voices and evicts the oldest active voice(s) so at most `max_voices - 1`
/// voices remain before pushing a new voice (keeping total concurrent voices `<= max_voices`).
fn enforce_polyphony_cap<T>(
    slots: &mut VecDeque<T>,
    max_voices: usize,
    mut is_finished: impl FnMut(&T) -> bool,
    mut on_evict: impl FnMut(T),
) {
    slots.retain(|slot| !is_finished(slot));
    let target = max_voices.saturating_sub(1);
    while slots.len() > target {
        if let Some(oldest) = slots.pop_front() {
            on_evict(oldest);
        }
    }
}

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
    PlayPitched {
        choice: TapSoundChoice,
        pitch: f32,
        volume: f32,
    },
    PlayTuneNote {
        freq_hz: f32,
        duration_secs: f32,
        volume: f32,
    },
    PlayTypewriterKey { pitch: f32, volume: f32 },
    PlayTypewriterBell,
    PlayTypewriterZip,
    Warm,
    IdleHint,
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
            .name("tappy-audio".into())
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

    pub fn hint_idle(&self) {
        self.send_nonblocking(AudioCmd::IdleHint);
    }

    pub fn play(&self, choice: TapSoundChoice) {
        self.send_nonblocking(AudioCmd::Play(choice));
    }

    pub fn play_pitched(&self, choice: TapSoundChoice, pitch: f32, volume: f32) {
        let vol = sanitize_volume(volume);
        if vol <= 0.0 {
            return;
        }
        let pitch = sanitize_pitch(pitch);
        self.send_nonblocking(AudioCmd::PlayPitched {
            choice,
            pitch,
            volume: vol,
        });
    }

    pub fn play_tune_note(&self, freq_hz: f32, duration_secs: f32, volume: f32) {
        let vol = sanitize_volume(volume);
        if vol <= 0.0 || !freq_hz.is_finite() || freq_hz < 80.0 {
            return;
        }
        let freq_hz = freq_hz.clamp(80.0, 4200.0);
        let duration_secs = if duration_secs.is_finite() {
            duration_secs.clamp(0.05, 1.2)
        } else {
            0.22
        };
        self.send_nonblocking(AudioCmd::PlayTuneNote {
            freq_hz,
            duration_secs,
            volume: vol,
        });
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

#[derive(Clone)]
struct DecodedWav {
    samples: Arc<[f32]>,
    channels: u16,
    sample_rate: u32,
}

struct ArcSamplesSource {
    samples: Arc<[f32]>,
    idx: usize,
    channels: u16,
    sample_rate: u32,
}

impl Iterator for ArcSamplesSource {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        let s = *self.samples.get(self.idx)?;
        self.idx += 1;
        Some(s)
    }
}

impl Source for ArcSamplesSource {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        self.channels
    }
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    fn total_duration(&self) -> Option<Duration> {
        let frames = self.samples.len() / (self.channels.max(1) as usize);
        Some(Duration::from_secs_f64(
            frames as f64 / self.sample_rate.max(1) as f64,
        ))
    }
}

const MAX_WAV_FILE_BYTES: u64 = 4 * 1024 * 1024;

fn load_all_wavs() -> HashMap<TapSoundChoice, DecodedWav> {
    let mut map = HashMap::new();
    for &choice in TapSoundChoice::ALL {
        let rel = format!("sounds/tap_{}.wav", choice.id());
        if let Some(path) = AssetStore::find_asset_path(&rel) {
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            if !meta.is_file() || meta.len() > MAX_WAV_FILE_BYTES {
                log::warn!("Skipping WAV asset '{}' (not a file or exceeds 4 MiB)", rel);
                continue;
            }
            if let Ok(bytes) = std::fs::read(&path) {
                if let Ok(dec) = Decoder::new_wav(Cursor::new(bytes)) {
                    let channels = dec.channels().max(1);
                    let sample_rate = dec.sample_rate().max(8000);
                    let samples: Vec<f32> = dec
                        .convert_samples::<f32>()
                        .map(|s| if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 })
                        .collect();
                    if !samples.is_empty() {
                        map.insert(
                            choice,
                            DecodedWav {
                                samples: Arc::from(samples),
                                channels,
                                sample_rate,
                            },
                        );
                    }
                }
            }
        }
    }
    map
}

fn should_reopen_audio_device(opened: Option<&str>, current: Option<&str>) -> bool {
    match (opened, current) {
        (Some(a), Some(b)) => a != b,
        // Device unplugged (opened had a name, now no default device exists) or newly appeared.
        (Some(_), None) | (None, Some(_)) => true,
        (None, None) => false,
    }
}

fn retry_backoff_for_failures(consecutive_failures: u32) -> Duration {
    let shift = consecutive_failures.saturating_sub(1).min(4);
    let secs = AUDIO_DEVICE_RETRY_BASE_BACKOFF
        .as_secs()
        .saturating_mul(1u64 << shift)
        .min(AUDIO_DEVICE_RETRY_MAX_BACKOFF.as_secs());
    Duration::from_secs(secs)
}

fn current_default_output_device_name() -> Option<String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        rodio::cpal::default_host()
            .default_output_device()
            .and_then(|d| d.name().ok())
    }))
    .unwrap_or(None)
}

struct TrackedSink {
    sink: Sink,
    started_at: Instant,
}

struct AudioOutputManager {
    // Declare `active_sinks` before `output` so sinks are always dropped before the `OutputStream`.
    active_sinks: VecDeque<TrackedSink>,
    output: Option<(OutputStream, OutputStreamHandle)>,
    opened_device_name: Option<String>,
    last_device_check: Instant,
    last_used: Instant,
    idle_timeout: Duration,
    next_retry_at: Option<Instant>,
    consecutive_open_failures: u32,
    device_unavailable_logged: bool,
}

impl Drop for AudioOutputManager {
    fn drop(&mut self) {
        self.close_output();
    }
}

impl AudioOutputManager {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            active_sinks: VecDeque::with_capacity(MAX_CONCURRENT_SINKS),
            output: None,
            opened_device_name: None,
            last_device_check: now,
            last_used: now,
            idle_timeout: AUDIO_IDLE_TIMEOUT,
            next_retry_at: None,
            consecutive_open_failures: 0,
            device_unavailable_logged: false,
        }
    }

    fn is_open(&self) -> bool {
        self.output.is_some()
    }

    fn close_output(&mut self) {
        for entry in self.active_sinks.drain(..) {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                entry.sink.stop();
            }));
        }
        if let Some(pair) = self.output.take() {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                drop(pair);
            }));
        }
        self.opened_device_name = None;
    }

    fn record_open_failure(&mut self, now: Instant, reason: &str) {
        self.close_output();
        self.consecutive_open_failures = self.consecutive_open_failures.saturating_add(1);
        let backoff = retry_backoff_for_failures(self.consecutive_open_failures);
        self.next_retry_at = Some(now + backoff);
        if !self.device_unavailable_logged {
            log::info!("Audio output unavailable ({reason}); continuing silently");
            self.device_unavailable_logged = true;
        }
    }

    /// Prunes finished sinks and detects a stalled WASAPI / PipeWire / ALSA stream (where a
    /// `<0.5s` SFX sink stays non-empty past `STALE_SINK_TIMEOUT` because the OS audio endpoint
    /// was invalidated, suspended, or restarted).
    fn prune_finished_sinks(&mut self) -> bool {
        let now = Instant::now();
        let mut stalled = false;
        self.active_sinks.retain(|entry| {
            let empty = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                entry.sink.empty()
            }))
            .unwrap_or(true);
            if empty {
                return false;
            }
            if now.saturating_duration_since(entry.started_at) >= STALE_SINK_TIMEOUT {
                stalled = true;
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    entry.sink.stop();
                }));
                return false;
            }
            true
        });
        stalled
    }

    fn release_if_idle(&mut self) {
        let stalled = self.prune_finished_sinks();
        if stalled {
            self.close_output();
            return;
        }
        if self.output.is_some()
            && self.active_sinks.is_empty()
            && self.last_used.elapsed() >= self.idle_timeout
        {
            self.close_output();
        }
    }

    fn hint_idle(&mut self) {
        self.idle_timeout = AUDIO_INACTIVE_IDLE_TIMEOUT;
        self.release_if_idle();
    }

    fn try_open(&mut self) -> bool {
        let now = Instant::now();
        if let Some(retry_at) = self.next_retry_at {
            if now < retry_at {
                return false;
            }
        }
        let dev_name = current_default_output_device_name();
        let open_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            OutputStream::try_default,
        ));
        match open_res {
            Ok(Ok(pair)) => {
                self.output = Some(pair);
                self.opened_device_name = dev_name;
                self.last_device_check = now;
                self.next_retry_at = None;
                self.consecutive_open_failures = 0;
                self.device_unavailable_logged = false;
                true
            }
            Ok(Err(e)) => {
                self.record_open_failure(now, &e.to_string());
                false
            }
            Err(_) => {
                self.record_open_failure(now, "audio backend panicked while opening default device");
                false
            }
        }
    }

    fn check_device_health(&mut self) {
        let stalled = self.prune_finished_sinks();
        if stalled {
            log::info!(
                "Audio output stream stalled (device invalidated or PipeWire restarted); reopening default device"
            );
            self.close_output();
            self.next_retry_at = None;
            return;
        }
        if self.output.is_some()
            && self.last_device_check.elapsed() >= AUDIO_DEVICE_CHECK_INTERVAL
        {
            self.last_device_check = Instant::now();
            let current = current_default_output_device_name();
            if should_reopen_audio_device(self.opened_device_name.as_deref(), current.as_deref()) {
                log::info!("Default audio output device changed or disconnected; resetting stream");
                self.close_output();
                self.next_retry_at = None;
            }
        }
    }

    fn warm(&mut self) {
        self.last_used = Instant::now();
        self.idle_timeout = AUDIO_IDLE_TIMEOUT;
        self.check_device_health();
        if self.output.is_none() {
            let _ = self.try_open();
        }
    }

    fn track_sink(&mut self, sink: Sink) {
        let now = Instant::now();
        enforce_polyphony_cap(
            &mut self.active_sinks,
            MAX_CONCURRENT_SINKS,
            |s| {
                let empty = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    s.sink.empty()
                }))
                .unwrap_or(true);
                empty || now.saturating_duration_since(s.started_at) >= STALE_SINK_TIMEOUT
            },
            |oldest| {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    oldest.sink.stop();
                }));
            },
        );
        self.active_sinks.push_back(TrackedSink {
            sink,
            started_at: now,
        });
    }

    fn play_with<F>(&mut self, mut try_play: F)
    where
        F: FnMut(&OutputStreamHandle) -> Option<Sink>,
    {
        self.last_used = Instant::now();
        self.idle_timeout = AUDIO_IDLE_TIMEOUT;
        self.check_device_health();
        if self.output.is_none() && !self.try_open() {
            return;
        }
        let sink = self.output.as_ref().and_then(|(_, handle)| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| try_play(handle)))
                .unwrap_or(None)
        });
        if let Some(sink) = sink {
            self.consecutive_open_failures = 0;
            self.track_sink(sink);
            return;
        }
        // Rebuild output stream once if the active audio device changed or PipeWire restarted.
        self.close_output();
        self.next_retry_at = None;
        if self.try_open() {
            let retry_sink = self.output.as_ref().and_then(|(_, handle)| {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| try_play(handle)))
                    .unwrap_or(None)
            });
            if let Some(sink) = retry_sink {
                self.consecutive_open_failures = 0;
                self.track_sink(sink);
            } else {
                // Prevent per-keystroke reopen thrashing if PipeWire/ALSA accepts open but
                // rejects sink creation (e.g. suspended or mid-restart daemon).
                self.record_open_failure(Instant::now(), "failed to create sink after stream reopen");
            }
        }
    }
}

fn audio_worker(rx: Receiver<AudioCmd>) {
    let buffers = load_all_wavs();
    let mut manager = AudioOutputManager::new();
    let mut limiter = RetriggerLimiter::default();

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
        let now = Instant::now();
        match cmd {
            AudioCmd::Shutdown => break,
            AudioCmd::Warm => manager.warm(),
            AudioCmd::IdleHint => manager.hint_idle(),
            AudioCmd::Play(choice) => {
                if !limiter.allow_tap(now) {
                    continue;
                }
                let Some(wav) = buffers.get(&choice).cloned() else {
                    continue;
                };
                manager.play_with(|handle| build_wav_sink(handle, &wav, 1.0, 1.0));
            }
            AudioCmd::PlayPitched {
                choice,
                pitch,
                volume,
            } => {
                let pitch = sanitize_pitch(pitch);
                let volume = sanitize_volume(volume);
                if volume <= 0.0 {
                    continue;
                }
                let Some(wav) = buffers.get(&choice).cloned() else {
                    continue;
                };
                manager.play_with(|handle| build_wav_sink(handle, &wav, pitch, volume));
            }
            AudioCmd::PlayTuneNote {
                freq_hz,
                duration_secs,
                volume,
            } => {
                let volume = sanitize_volume(volume);
                if volume <= 0.0 || !freq_hz.is_finite() {
                    continue;
                }
                manager.play_with(|handle| {
                    build_source_sink(handle, TuneNote::new(freq_hz, duration_secs, volume))
                });
            }
            AudioCmd::PlayTypewriterKey { pitch, volume } => {
                let pitch = sanitize_pitch(pitch);
                let volume = sanitize_volume(volume);
                if volume <= 0.0 || !limiter.allow_key(now) {
                    continue;
                }
                if let Some(wav) = buffers.get(&TapSoundChoice::Typewriter).cloned() {
                    manager.play_with(|handle| build_wav_sink(handle, &wav, pitch, volume));
                } else {
                    manager.play_with(|handle| {
                        build_source_sink(handle, TypewriterKeyClick::new(pitch, volume))
                    });
                }
            }
            AudioCmd::PlayTypewriterBell => {
                if !limiter.allow_bell(now) {
                    continue;
                }
                manager.play_with(|handle| build_source_sink(handle, TypewriterBell::new()));
            }
            AudioCmd::PlayTypewriterZip => {
                if !limiter.allow_zip(now) {
                    continue;
                }
                manager.play_with(|handle| build_source_sink(handle, PaperZip::new()));
            }
        }
    }
}

fn build_wav_sink(
    handle: &OutputStreamHandle,
    wav: &DecodedWav,
    speed: f32,
    volume: f32,
) -> Option<Sink> {
    let speed = sanitize_pitch(speed);
    let volume = sanitize_volume(volume);
    if volume <= 0.0 {
        return None;
    }
    let source = ArcSamplesSource {
        samples: wav.samples.clone(),
        idx: 0,
        channels: wav.channels,
        sample_rate: wav.sample_rate,
    };
    let sink = Sink::try_new(handle).ok()?;
    sink.append(source.speed(speed).amplify(volume));
    Some(sink)
}

fn build_source_sink<S>(handle: &OutputStreamHandle, source: S) -> Option<Sink>
where
    S: Source<Item = f32> + Send + 'static,
{
    let sink = Sink::try_new(handle).ok()?;
    sink.append(source);
    Some(sink)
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

/// Synthesizes a bright, joyful marimba/kalimba pluck note for catchy intro melodies.
struct TuneNote {
    sample_idx: u32,
    total_samples: u32,
    sample_rate: u32,
    freq_hz: f32,
    volume: f32,
}

impl TuneNote {
    fn new(freq_hz: f32, duration_secs: f32, volume: f32) -> Self {
        let sample_rate = 44_100;
        let dur = if duration_secs.is_finite() {
            duration_secs.clamp(0.05, 1.2)
        } else {
            0.22
        };
        let freq = if freq_hz.is_finite() {
            freq_hz.clamp(80.0, 4200.0)
        } else {
            523.25
        };
        Self {
            sample_idx: 0,
            total_samples: (sample_rate as f32 * dur) as u32,
            sample_rate,
            freq_hz: freq,
            volume: sanitize_volume(volume),
        }
    }
}

impl Iterator for TuneNote {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.sample_idx >= self.total_samples {
            return None;
        }
        let idx = self.sample_idx;
        let t = idx as f32 / self.sample_rate as f32;
        self.sample_idx += 1;

        let tau = std::f32::consts::TAU;
        let attack = (t / 0.004).min(1.0);
        // Warm fundamental + crisp 2nd/3rd/4th marimba overtones that bloom and decay playfully.
        let env_fund = (-t * 7.8).exp();
        let env_h2 = (-t * 16.0).exp();
        let env_h3 = (-t * 28.0).exp();
        let mallet = (-t * 95.0).exp() * (tau * self.freq_hz * 4.0 * t).sin() * 0.16;

        let wave = (tau * self.freq_hz * t).sin() * 0.66 * env_fund
            + (tau * self.freq_hz * 2.0 * t).sin() * 0.24 * env_h2
            + (tau * self.freq_hz * 3.0 * t).sin() * 0.10 * env_h3
            + mallet;

        let tail_samples = (self.sample_rate as f32 * 0.015) as u32;
        let remaining = self.total_samples - idx;
        let release = if remaining < tail_samples {
            remaining as f32 / tail_samples as f32
        } else {
            1.0
        };

        Some((wave * attack * release * 0.30 * self.volume).clamp(-0.95, 0.95))
    }
}

impl Source for TuneNote {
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
        Some(Duration::from_secs_f64(
            self.total_samples as f64 / self.sample_rate as f64,
        ))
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

    #[test]
    fn retrigger_limiter_enforces_per_channel_minimum_gaps() {
        let mut limiter = RetriggerLimiter::default();
        let t0 = Instant::now();

        // First trigger on each channel is allowed.
        assert!(limiter.allow_tap(t0));
        assert!(limiter.allow_key(t0));
        assert!(limiter.allow_bell(t0));
        assert!(limiter.allow_zip(t0));

        // Immediate retriggers are suppressed independently per channel.
        assert!(!limiter.allow_tap(t0 + Duration::from_millis(10)));
        assert!(!limiter.allow_key(t0 + Duration::from_millis(5)));
        assert!(!limiter.allow_bell(t0 + Duration::from_millis(20)));
        assert!(!limiter.allow_zip(t0 + Duration::from_millis(20)));

        // Key becomes eligible at 12ms while tap is still gated until 25ms.
        assert!(limiter.allow_key(t0 + MIN_TYPEWRITER_KEY_RETRIGGER_GAP));
        assert!(!limiter.allow_tap(t0 + MIN_TYPEWRITER_KEY_RETRIGGER_GAP));

        // Tap becomes eligible at 25ms; bell/zip at 40ms.
        assert!(limiter.allow_tap(t0 + MIN_TAP_RETRIGGER_GAP));
        assert!(!limiter.allow_bell(t0 + MIN_TAP_RETRIGGER_GAP));
        assert!(limiter.allow_bell(t0 + MIN_EFFECT_RETRIGGER_GAP));
        assert!(limiter.allow_zip(t0 + MIN_EFFECT_RETRIGGER_GAP));
    }

    #[test]
    fn polyphony_cap_prunes_finished_and_steals_oldest_active_voice() {
        #[derive(Debug, PartialEq)]
        struct Voice {
            id: usize,
            done: bool,
        }

        let mut slots = VecDeque::from([
            Voice { id: 1, done: true },
            Voice { id: 2, done: false },
            Voice { id: 3, done: false },
            Voice { id: 4, done: false },
        ]);
        let mut evicted = Vec::new();
        // Cap = 3 -> after pruning finished id=1, 3 active voices remain (2,3,4).
        // To make room for a new voice, oldest active (2) must be evicted -> leaving [3, 4].
        enforce_polyphony_cap(
            &mut slots,
            3,
            |v| v.done,
            |v| evicted.push(v.id),
        );
        assert_eq!(evicted, vec![2]);
        assert_eq!(
            slots.iter().map(|v| v.id).collect::<Vec<_>>(),
            vec![3, 4]
        );
        slots.push_back(Voice { id: 5, done: false });
        assert_eq!(slots.len(), 3);
    }

    #[test]
    fn device_health_detects_switch_and_unplug() {
        assert!(!should_reopen_audio_device(Some("Speakers"), Some("Speakers")));
        assert!(should_reopen_audio_device(Some("Speakers"), Some("Headphones")));
        assert!(should_reopen_audio_device(Some("USB Headset"), None));
        assert!(should_reopen_audio_device(None, Some("Speakers")));
        assert!(!should_reopen_audio_device(None, None));
    }

    #[test]
    fn retry_backoff_grows_exponentially_and_caps_for_pipewire_outages() {
        assert_eq!(retry_backoff_for_failures(1), Duration::from_secs(2));
        assert_eq!(retry_backoff_for_failures(2), Duration::from_secs(4));
        assert_eq!(retry_backoff_for_failures(3), Duration::from_secs(8));
        assert_eq!(retry_backoff_for_failures(4), Duration::from_secs(15));
        assert_eq!(retry_backoff_for_failures(15), Duration::from_secs(15));
        assert_eq!(retry_backoff_for_failures(100), Duration::from_secs(15));
    }

    #[test]
    fn tune_note_is_bounded_non_silent_and_click_free() {
        let samples: Vec<f32> = TuneNote::new(523.25, 0.24, 0.9).collect();
        assert!(!samples.is_empty());
        let peak = samples.iter().copied().map(f32::abs).fold(0.0_f32, f32::max);
        assert!(peak > 0.05 && peak <= 0.95, "unexpected peak={peak}");
        assert!(samples.iter().all(|s| s.is_finite()));
        assert!(samples.last().copied().unwrap().abs() < 0.02);
    }
}
