//! Microphone capture → mono → 16 kHz → speech chunks, on one long-lived thread.
//!
//! ```text
//!  CoreAudio callback (real-time)        audio thread (this module)
//!  ──────────────────────────────        ──────────────────────────────────────────
//!  downmix frame → f32 mono       ──►    drain ring every 30 ms
//!  push into rtrb ring (2 s, fixed)       resample → 16 kHz (rubato FFT)
//!  store peak level (atomic)              voice-activity detection per 20 ms frame
//!  never allocates / never locks          live mode: cut a chunk at each pause and
//!                                         send it to the whisper worker right away
//!                                         on Stop: flush, send the final chunk
//! ```
//!
//! Only the current (unsent) chunk is kept in memory, so long dictations in
//! live mode use a few hundred KB, not minutes of audio.
//!
//! The cpal `Stream` lives on this thread only. Creating a CoreAudio input unit
//! costs ~700 ms on this Mac, but resuming a paused one ~35 ms (measured by the
//! `mic_startup_timing` test), so the stream is built once and *paused* between
//! dictations. A paused unit does no I/O: the microphone is off and macOS shows
//! no recording indicator. It is rebuilt only if the default input device
//! changes or the stream reports an error.
//! While idle the thread blocks on its command channel (0% CPU).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use rtrb::{Consumer, Producer, RingBuffer};
use rubato::{FftFixedIn, Resampler};
use tauri::{AppHandle, Emitter, Manager};

use crate::controller::Controller;
use crate::settings::SettingsStore;

pub const TARGET_RATE: u32 = 16_000;
const POLL: Duration = Duration::from_millis(30);
const LEVEL_EVERY: Duration = Duration::from_millis(66); // ~15 fps for the pill meter
const RING_SECONDS: usize = 2;

// Voice-activity detection, in 20 ms frames.
const FRAME: usize = TARGET_RATE as usize / 50;
const FRAMES_PER_SEC: usize = 50;
/// A chunk needs this much speech before a pause may end it (0.5 s).
const MIN_SPEECH_FRAMES: usize = 25;
/// Silence that counts as a pause between phrases (0.9 s). Shorter pauses happen
/// inside sentences; cutting there splits a thought into fragments that whisper
/// transcribes without context ("…with specialisation. In data science.").
const PAUSE_FRAMES: usize = 45;
/// Live captions: re-transcribe the phrase in progress at most this often…
const CAPTION_MIN_INTERVAL: Duration = Duration::from_millis(900);
/// …and only once this much new audio has arrived since the last caption.
const CAPTION_MIN_NEW: usize = TARGET_RATE as usize * 4 / 10;
/// Speculative caption: once speech is followed by this much silence (240 ms),
/// transcribe the phrase right away. If the pause turns into a phrase cut (at
/// 600 ms) or the user stops, that result is reused and nothing is transcribed
/// twice, so text appears ~0.5 s sooner.
const EAGER_SILENCE_FRAMES: usize = 12;
/// Never let a chunk grow past this without a pause (20 s); cut at the quietest point.
const MAX_CHUNK_FRAMES: usize = 20 * FRAMES_PER_SEC;
/// Where to look for that quietest point (last 3 s).
const FORCED_CUT_WINDOW: usize = 3 * FRAMES_PER_SEC;

pub enum AudioCmd {
    /// Build the input stream ahead of time (paused), so the first dictation starts fast.
    Prewarm,
    /// `live`: cut and send chunks at pauses while recording.
    Start { live: bool },
    Stop,
    /// Stop and throw the recording away (Esc).
    Cancel,
    Shutdown,
}

/// Recording-wide facts, attached to the final chunk.
#[derive(Clone, Debug)]
pub struct SessionInfo {
    pub device: String,
    pub device_rate: u32,
    pub dropped: usize,
    pub auto_stopped: bool,
    pub total_ms: u64,
    pub speech_ms: u64,
    pub peak: f32,
    pub mic_start_ms: u64,
    pub cancelled: bool,
}

/// A piece of the recording, mono 16 kHz.
pub struct Chunk {
    /// Recording this chunk belongs to (captions are matched against it).
    pub session: u64,
    /// The last caption covered all speech in this chunk, so its text can be used as is.
    pub caption_reusable: bool,
    pub samples: Vec<f32>,
    pub speech_ms: u64,
    pub peak: f32,
    /// Last chunk of the recording; carries the session summary.
    pub final_info: Option<SessionInfo>,
}

pub struct AudioHandle {
    tx: Sender<AudioCmd>,
    join: Mutex<Option<JoinHandle<()>>>,
}

impl AudioHandle {
    pub fn send(&self, cmd: AudioCmd) {
        let _ = self.tx.send(cmd);
    }

    pub fn shutdown(&self, timeout: Duration) {
        self.send(AudioCmd::Shutdown);
        crate::join_with_timeout(self.join.lock().unwrap_or_else(|p| p.into_inner()).take(), timeout);
    }
}

pub fn spawn(app: AppHandle) -> AudioHandle {
    let (tx, rx) = mpsc::channel();
    let join = std::thread::Builder::new()
        .name("wispflow-audio".into())
        .spawn(move || run(app, rx))
        .expect("spawn audio thread");
    AudioHandle { tx, join: Mutex::new(Some(join)) }
}

/// The microphone input stream plus what the audio thread needs to read it.
struct Mic {
    stream: cpal::Stream,
    consumer: Consumer<f32>,
    level: Arc<AtomicU32>,
    dropped: Arc<AtomicUsize>,
    /// Set by the stream's error callback (device unplugged, …): rebuild before reuse.
    broken: Arc<AtomicBool>,
    device_id: Option<u32>,
    /// Device picked by name from Settings (None = following the system default).
    wanted: Option<String>,
    name: String,
    rate: u32,
    channels: usize,
    format: SampleFormat,
}

impl Mic {
    /// Opens the default input device. cpal starts the stream right away.
    /// `preferred`: device name chosen in Settings (None = system default).
    fn open(preferred: Option<&str>) -> Result<Self, String> {
        let device_id = crate::macos::audio_volume::default_input_device_id();
        let host = cpal::default_host();
        let chosen = preferred.and_then(|want| {
            host.input_devices().ok()?.find(|d| d.name().map(|n| n == want).unwrap_or(false))
        });
        if preferred.is_some() && chosen.is_none() {
            crate::wlog!("microphone {:?} not connected; using the default", preferred.unwrap_or(""));
        }
        let wanted = chosen.as_ref().and(preferred).map(str::to_string);
        let device = match chosen {
            Some(d) => d,
            None => host.default_input_device().ok_or("No microphone found")?,
        };
        let name = device.name().unwrap_or_else(|_| "Microphone".into());
        let supported = device.default_input_config().map_err(|e| format!("Microphone unavailable: {e}"))?;
        let rate = supported.sample_rate().0;
        let channels = supported.channels() as usize;
        let format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();

        let (producer, consumer) = RingBuffer::<f32>::new(rate as usize * RING_SECONDS);
        let level = Arc::new(AtomicU32::new(0));
        let dropped = Arc::new(AtomicUsize::new(0));
        let broken = Arc::new(AtomicBool::new(false));
        let stream = match format {
            SampleFormat::F32 => build::<f32>(&device, &config, channels, producer, &level, &dropped, &broken),
            SampleFormat::I16 => build::<i16>(&device, &config, channels, producer, &level, &dropped, &broken),
            SampleFormat::I32 => build::<i32>(&device, &config, channels, producer, &level, &dropped, &broken),
            SampleFormat::U16 => build::<u16>(&device, &config, channels, producer, &level, &dropped, &broken),
            other => Err(format!("Unsupported sample format {other:?}")),
        }?;
        Ok(Self { stream, consumer, level, dropped, broken, device_id, wanted, name, rate, channels, format })
    }

    /// Same device as Settings ask for, and no stream error since it was built?
    fn reusable(&self, preferred: Option<&str>) -> bool {
        if self.broken.load(Ordering::Relaxed) {
            return false;
        }
        match (&self.wanted, preferred) {
            (Some(w), Some(p)) => w == p,
            // Following the system default: rebuild if the default changed.
            (None, None) => self.device_id == crate::macos::audio_volume::default_input_device_id(),
            // Preferred mic was missing last time (or the setting changed): try again.
            _ => false,
        }
    }

    /// Resumes a paused stream, discarding anything left over from last time.
    fn resume(&mut self) -> Result<(), String> {
        let mut scratch = Vec::new();
        drain(&mut self.consumer, &mut scratch);
        self.dropped.store(0, Ordering::Relaxed);
        self.level.store(0, Ordering::Relaxed);
        self.stream.play().map_err(|e| format!("Could not start microphone: {e}"))
    }
}

fn run(app: AppHandle, rx: Receiver<AudioCmd>) {
    let mut mic: Option<Mic> = None;
    let mut session = 0u64;
    while let Ok(cmd) = rx.recv() {
        match cmd {
            AudioCmd::Prewarm => {
                if mic.is_none() {
                    let t = Instant::now();
                    let preferred = app.state::<SettingsStore>().read().input_device.clone();
                    match Mic::open(preferred.as_deref()) {
                        Ok(m) => {
                            let _ = m.stream.pause();
                            crate::wlog!("microphone prepared in {} ms ('{}', paused)", t.elapsed().as_millis(), m.name);
                            mic = Some(m);
                        }
                        Err(e) => crate::wlog!("microphone prepare failed: {e}"),
                    }
                }
            }
            AudioCmd::Start { live } => {
                let t_start = Instant::now();
                session += 1;
                let preferred = app.state::<SettingsStore>().read().input_device.clone();
                let reused = match mic.as_mut() {
                    Some(m) if m.reusable(preferred.as_deref()) => m.resume().is_ok(),
                    _ => false,
                };
                if !reused {
                    mic = None; // release the old unit before opening a new one
                    match Mic::open(preferred.as_deref()) {
                        Ok(m) => mic = Some(m),
                        Err(e) => {
                            app.state::<Controller>().fail(&app, "Microphone error", e);
                            continue;
                        }
                    }
                }
                let m = mic.as_mut().expect("mic just opened");
                let max_secs = app.state::<SettingsStore>().read().max_recording_secs;
                let shutdown = record(&app, &rx, m, max_secs, live, t_start, reused, session);
                if m.stream.pause().is_err() {
                    mic = None;
                }
                if shutdown {
                    return;
                }
            }
            AudioCmd::Stop | AudioCmd::Cancel => {} // stale, after a failed start
            AudioCmd::Shutdown => return,
        }
    }
}

/// Records until Stop / Cancel / Shutdown / max length, emitting chunks to the
/// controller. Returns true if shutdown was requested.
#[allow(clippy::too_many_arguments)]
fn record(app: &AppHandle, rx: &Receiver<AudioCmd>, mic: &mut Mic, max_secs: u32, live: bool, t_start: Instant, reused: bool, session: u64) -> bool {
    let rate = mic.rate;
    crate::wlog!(
        "recording from '{}' at {rate} Hz, {} ch, {:?} ({} mode, {} stream, input volume {})",
        mic.name,
        mic.channels,
        mic.format,
        if live { "live" } else { "batch" },
        if reused { "resumed" } else { "new" },
        crate::macos::audio_volume::input_volume().map(|v| format!("{:.0}%", v * 100.0)).unwrap_or_else(|| "n/a".into())
    );
    let consumer = &mut mic.consumer;
    let level = &mic.level;

    let mut resampler = match To16k::new(rate) {
        Ok(r) => r,
        Err(e) => {
            app.state::<Controller>().fail(app, "Microphone error", e);
            return false;
        }
    };
    let mut segmenter = Segmenter::new(live, session);
    let max_samples = max_secs as usize * TARGET_RATE as usize;
    let mut raw = Vec::with_capacity(rate as usize / 10);
    let mut fresh = Vec::with_capacity(TARGET_RATE as usize / 10);
    let mut last_level = Instant::now();
    let mut mic_start_ms: Option<u64> = None;
    let mut startup_skip = rate as usize / 25; // 40 ms of device-rate samples
    let mut shutdown = false;
    let mut cancelled = false;
    let mut auto_stopped = false;
    let controller = app.state::<Controller>();
    let worker = app.state::<crate::transcriber::WorkerHandle>();
    let mut chunks_sent = 0u64;
    let mut last_caption = Instant::now();
    let mut caption_at_len = 0usize;

    loop {
        match rx.recv_timeout(POLL) {
            Ok(AudioCmd::Stop) => break,
            Ok(AudioCmd::Cancel) => {
                cancelled = true;
                break;
            }
            Ok(AudioCmd::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
                shutdown = true;
                break;
            }
            Ok(AudioCmd::Start { .. } | AudioCmd::Prewarm) | Err(RecvTimeoutError::Timeout) => {}
        }
        drain(consumer, &mut raw);
        if mic_start_ms.is_none() && !raw.is_empty() {
            let ms = t_start.elapsed().as_millis() as u64;
            mic_start_ms = Some(ms);
            crate::wlog!("microphone live after {ms} ms");
            controller.mic_live(app);
        }
        // The first ~40 ms after the device starts often hold a click or pop.
        if startup_skip > 0 && !raw.is_empty() {
            let n = startup_skip.min(raw.len());
            raw.drain(..n);
            startup_skip -= n;
        }
        resampler.push(&raw, &mut fresh);
        raw.clear();
        for chunk in segmenter.push(&fresh) {
            chunks_sent += 1;
            caption_at_len = 0;
            controller.chunk_ready(app, chunk);
        }
        fresh.clear();

        // Live caption of the phrase in progress. Adaptive: never more often than
        // the worker can keep up with, and never two in flight.
        if live {
            let interval = CAPTION_MIN_INTERVAL.max(Duration::from_millis(worker.caption_cost_ms() * 13 / 10));
            let grown = segmenter.pending_samples().saturating_sub(caption_at_len);
            let periodic = last_caption.elapsed() >= interval && grown >= CAPTION_MIN_NEW;
            // Speculative: speech just ended; transcribe now so the result is ready
            // by the time the pause is confirmed or the user stops.
            let eager = segmenter.silence_run() >= EAGER_SILENCE_FRAMES && segmenter.speech_since_caption();
            if (periodic || eager) && !worker.caption_in_flight() {
                if let Some(snapshot) = segmenter.snapshot() {
                    last_caption = Instant::now();
                    caption_at_len = segmenter.pending_samples();
                    segmenter.mark_caption();
                    worker.send_caption(snapshot, session, chunks_sent);
                }
            }
        }

        if last_level.elapsed() >= LEVEL_EVERY && mic_start_ms.is_some() {
            last_level = Instant::now();
            let l = f32::from_bits(level.load(Ordering::Relaxed));
            let _ = app.emit_to(crate::pill::LABEL, "level", l);
        }
        if segmenter.total_samples >= max_samples {
            auto_stopped = true;
            controller.auto_stopped(app);
            break;
        }
    }

    let _ = mic.stream.pause(); // microphone off; the stream is kept for next time
    let consumer = &mut mic.consumer;
    drain(consumer, &mut raw);
    if !cancelled {
        resampler.push(&raw, &mut fresh);
        resampler.finish(&mut fresh);
        for chunk in segmenter.push(&fresh) {
            controller.chunk_ready(app, chunk);
        }
    }

    crate::wlog!("level per second (rms): {}", segmenter.profile_string());
    let total_ms = segmenter.total_samples as u64 * 1000 / TARGET_RATE as u64;
    let info = SessionInfo {
        device: mic.name.clone(),
        device_rate: rate,
        dropped: mic.dropped.load(Ordering::Relaxed),
        auto_stopped,
        total_ms,
        speech_ms: segmenter.session_speech_frames as u64 * 20,
        peak: segmenter.session_peak,
        mic_start_ms: mic_start_ms.unwrap_or(0),
        cancelled,
    };
    if cancelled {
        // Nothing more to transcribe; the worker just closes the session.
        controller.chunk_ready(app, Chunk { session, caption_reusable: false, samples: Vec::new(), speech_ms: 0, peak: 0.0, final_info: Some(info) });
    } else if !shutdown {
        controller.chunk_ready(app, segmenter.finish(info));
    }
    shutdown
}

fn drain(consumer: &mut Consumer<f32>, out: &mut Vec<f32>) {
    while let Ok(s) = consumer.pop() {
        out.push(s);
    }
}

/// Builds the real-time input callback for sample type `T`.
fn build<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    mut producer: Producer<f32>,
    level: &Arc<AtomicU32>,
    dropped: &Arc<AtomicUsize>,
    broken: &Arc<AtomicBool>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let level = Arc::clone(level);
    let dropped = Arc::clone(dropped);
    let broken = Arc::clone(broken);
    let channels = channels.max(1);
    let inv = 1.0 / channels as f32;
    device
        .build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                // Real-time context: no allocation, no locks, no syscalls.
                let mut block_peak = 0f32;
                for frame in data.chunks_exact(channels) {
                    let mut sum = 0f32;
                    for &s in frame {
                        sum += s.to_sample::<f32>();
                    }
                    // Garbage at device start-up can be far outside ±1 (peaks of 14 were
                    // logged); one such sample would make normalisation crush real speech.
                    let mono = (sum * inv).clamp(-1.0, 1.0);
                    let mono = if mono.is_finite() { mono } else { 0.0 };
                    block_peak = block_peak.max(mono.abs());
                    if producer.push(mono).is_err() {
                        dropped.fetch_add(1, Ordering::Relaxed);
                    }
                }
                level.store(block_peak.to_bits(), Ordering::Relaxed);
            },
            move |err| {
                crate::wlog!("audio stream error: {err}");
                broken.store(true, Ordering::Relaxed);
            },
            None,
        )
        .map_err(|e| format!("Could not open microphone: {e}"))
}

// ---------------------------------------------------------------------------
// Voice-activity detection and chunking
// ---------------------------------------------------------------------------

/// Energy-based VAD with an adaptive noise floor. Splits the stream into
/// phrase-sized chunks at pauses (live mode), or keeps one chunk (batch mode).
pub(crate) struct Segmenter {
    live: bool,
    session: u64,
    /// Length of `buf` when the last caption snapshot was taken.
    caption_mark: Option<usize>,
    /// Current, not-yet-sent chunk.
    buf: Vec<f32>,
    /// Samples of `buf` already analysed (always a multiple of FRAME).
    analysed: usize,
    /// Per-frame (rms, is_speech) for `buf`.
    frames: Vec<(f32, bool)>,
    noise: f32,
    /// Speech frames in `buf`, and silent frames at its end (kept incrementally,
    /// so the per-frame pause check is O(1) instead of a scan of the chunk).
    speech_in_buf: usize,
    silence_run: usize,
    pub(crate) total_samples: usize,
    pub(crate) session_peak: f32,
    pub(crate) session_speech_frames: usize,
    /// Max frame RMS for each second of the session (diagnostics).
    profile: Vec<f32>,
    frame_counter: usize,
}

impl Segmenter {
    pub(crate) fn new(live: bool, session: u64) -> Self {
        Self {
            live,
            session,
            caption_mark: None,
            buf: Vec::with_capacity(TARGET_RATE as usize * 10),
            analysed: 0,
            frames: Vec::with_capacity(MAX_CHUNK_FRAMES + FRAMES_PER_SEC),
            noise: f32::MAX,
            speech_in_buf: 0,
            silence_run: 0,
            total_samples: 0,
            session_peak: 0.0,
            session_speech_frames: 0,
            profile: Vec::new(),
            frame_counter: 0,
        }
    }

    fn threshold(&self) -> f32 {
        // 2.2× the noise floor (~7 dB) with a low absolute floor, so quiet
        // built-in-mic speech still counts as speech.
        (self.noise * 2.2).max(0.0008)
    }

    /// Adds audio; returns any chunks completed by a pause (live mode only).
    pub(crate) fn push(&mut self, samples: &[f32]) -> Vec<Chunk> {
        let mut out = Vec::new();
        self.buf.extend_from_slice(samples);
        self.total_samples += samples.len();
        while self.analysed + FRAME <= self.buf.len() {
            let frame = &self.buf[self.analysed..self.analysed + FRAME];
            let mut sq = 0f32;
            let mut peak = 0f32;
            for &s in frame {
                sq += s * s;
                peak = peak.max(s.abs());
            }
            let rms = (sq / FRAME as f32).sqrt();
            self.session_peak = self.session_peak.max(peak);
            // Noise floor: follows quiet frames immediately, rises very slowly (~20 s).
            self.noise = if rms < self.noise { rms.max(1e-5) } else { self.noise + (rms - self.noise) * 0.001 };
            let speech = rms > self.threshold();
            if speech {
                self.session_speech_frames += 1;
                self.speech_in_buf += 1;
                self.silence_run = 0;
            } else {
                self.silence_run += 1;
            }
            self.frames.push((rms, speech));
            self.analysed += FRAME;

            if self.frame_counter % FRAMES_PER_SEC == 0 {
                self.profile.push(0.0);
            }
            if let Some(last) = self.profile.last_mut() {
                *last = last.max(rms);
            }
            self.frame_counter += 1;

            if self.live {
                if let Some(cut) = self.cut_point() {
                    out.push(self.take(cut));
                }
            }
        }
        out
    }

    /// Frame index to cut at, if the current chunk should end here.
    fn cut_point(&self) -> Option<usize> {
        let n = self.frames.len();
        let silence_run = self.silence_run;
        if self.speech_in_buf >= MIN_SPEECH_FRAMES && silence_run >= PAUSE_FRAMES {
            // Cut in the middle of the pause.
            return Some(n - silence_run / 2);
        }
        if n >= MAX_CHUNK_FRAMES {
            let start = n - FORCED_CUT_WINDOW;
            let quietest = (start..n)
                .min_by(|&a, &b| self.frames[a].0.total_cmp(&self.frames[b].0))
                .unwrap_or(n);
            return Some(quietest.max(1));
        }
        None
    }

    /// Any speech in frames between a and b (either order)?
    fn speech_between(&self, a: usize, b: usize) -> bool {
        let (lo, hi) = (a.min(b), a.max(b).min(self.frames.len()));
        self.frames[lo.min(hi)..hi].iter().any(|f| f.1)
    }

    /// The caption taken at `caption_mark` covered all speech up to `end_frame`
    /// and nothing beyond it, so it is exactly this chunk's text.
    fn caption_covers(&self, end_frame: usize) -> bool {
        self.caption_mark.is_some_and(|m| !self.speech_between(m / FRAME, end_frame))
    }

    pub(crate) fn mark_caption(&mut self) {
        self.caption_mark = Some(self.buf.len());
    }

    /// Speech arrived since the last caption (or there was none yet)?
    pub(crate) fn speech_since_caption(&self) -> bool {
        match self.caption_mark {
            None => self.speech_in_buf > 0,
            Some(m) => self.speech_between(m / FRAME, self.frames.len()),
        }
    }

    pub(crate) fn silence_run(&self) -> usize {
        self.silence_run
    }

    /// Removes frames [0, cut) from the buffer as a chunk.
    fn take(&mut self, cut_frame: usize) -> Chunk {
        let reusable = self.caption_covers(cut_frame);
        self.caption_mark = None;
        let cut = cut_frame * FRAME;
        let samples: Vec<f32> = self.buf.drain(..cut).collect();
        let taken: Vec<(f32, bool)> = self.frames.drain(..cut_frame).collect();
        self.analysed -= cut;
        self.speech_in_buf = self.frames.iter().filter(|f| f.1).count();
        self.silence_run = self.frames.iter().rev().take_while(|f| !f.1).count();
        make_chunk(self.session, reusable, samples, &taken, None)
    }

    /// Everything left, as the final chunk.
    pub(crate) fn finish(&mut self, info: SessionInfo) -> Chunk {
        let reusable = self.caption_covers(self.frames.len());
        self.caption_mark = None;
        let samples = std::mem::take(&mut self.buf);
        let frames = std::mem::take(&mut self.frames);
        self.analysed = 0;
        self.speech_in_buf = 0;
        self.silence_run = 0;
        make_chunk(self.session, reusable, samples, &frames, Some(info))
    }

    /// Copy of the phrase in progress for a live caption (None if it has no speech yet).
    pub(crate) fn snapshot(&self) -> Option<Vec<f32>> {
        if self.speech_in_buf < 10 {
            return None;
        }
        let first = self.frames.iter().position(|f| f.1).unwrap_or(0);
        let start = (first.saturating_sub(15) * FRAME).min(self.buf.len());
        Some(self.buf[start..].to_vec())
    }

    /// Samples in the phrase in progress.
    pub(crate) fn pending_samples(&self) -> usize {
        self.buf.len()
    }

    pub(crate) fn profile_string(&self) -> String {
        self.profile.iter().map(|v| format!("{v:.3}")).collect::<Vec<_>>().join(" ")
    }
}

/// Keeps 0.3 s before the first speech frame and drops the silence before it:
/// less audio for whisper to process, so the phrase appears sooner.
fn make_chunk(session: u64, caption_reusable: bool, mut samples: Vec<f32>, frames: &[(f32, bool)], final_info: Option<SessionInfo>) -> Chunk {
    const LEAD_FRAMES: usize = 15;
    if let Some(first) = frames.iter().position(|f| f.1) {
        let start = first.saturating_sub(LEAD_FRAMES) * FRAME;
        if start > 0 && start < samples.len() {
            samples.drain(..start);
        }
    }
    Chunk {
        session,
        caption_reusable,
        speech_ms: frames.iter().filter(|f| f.1).count() as u64 * 20,
        peak: robust_peak(&samples),
        samples,
        final_info,
    }
}

/// Loudest level ignoring the top 0.05% of samples, so a click of a few
/// samples can't set the normalisation gain (and leave the speech quiet).
pub(crate) fn robust_peak(samples: &[f32]) -> f32 {
    const BINS: usize = 1024;
    let mut hist = [0u32; BINS];
    for &s in samples {
        hist[((s.abs().min(1.0)) * (BINS - 1) as f32) as usize] += 1;
    }
    let mut allowance = samples.len() / 2000;
    for bin in (0..BINS).rev() {
        let n = hist[bin] as usize;
        if n > allowance {
            return (bin + 1) as f32 / BINS as f32;
        }
        allowance -= n;
    }
    0.0
}

// ---------------------------------------------------------------------------
// Resampling
// ---------------------------------------------------------------------------

/// Streaming mono resampler to 16 kHz with fixed, reused buffers.
pub(crate) struct To16k {
    inner: Option<FftFixedIn<f32>>,
    pending: Vec<f32>,
    out_buf: Vec<Vec<f32>>,
    chunk: usize,
}

impl To16k {
    pub(crate) fn new(rate: u32) -> Result<Self, String> {
        if rate == TARGET_RATE {
            return Ok(Self { inner: None, pending: Vec::new(), out_buf: Vec::new(), chunk: 0 });
        }
        let r = FftFixedIn::<f32>::new(rate as usize, TARGET_RATE as usize, 1024, 2, 1)
            .map_err(|e| format!("Resampler: {e}"))?;
        let chunk = r.input_frames_next();
        let out_buf = r.output_buffer_allocate(true);
        Ok(Self { inner: Some(r), pending: Vec::with_capacity(chunk * 2), out_buf, chunk })
    }

    pub(crate) fn push(&mut self, input: &[f32], out: &mut Vec<f32>) {
        let Some(r) = self.inner.as_mut() else {
            out.extend_from_slice(input);
            return;
        };
        self.pending.extend_from_slice(input);
        let mut start = 0;
        while self.pending.len() - start >= self.chunk {
            let block = [&self.pending[start..start + self.chunk]];
            if let Ok((_, n)) = r.process_into_buffer(&block, &mut self.out_buf, None) {
                out.extend_from_slice(&self.out_buf[0][..n]);
            }
            start += self.chunk;
        }
        self.pending.drain(..start);
    }

    pub(crate) fn finish(&mut self, out: &mut Vec<f32>) {
        let Some(r) = self.inner.as_mut() else { return };
        if self.pending.is_empty() {
            return;
        }
        let block = [&self.pending[..]];
        if let Ok((_, n)) = r.process_partial_into_buffer(Some(&block), &mut self.out_buf, None) {
            out.extend_from_slice(&self.out_buf[0][..n]);
        }
        self.pending.clear();
    }
}
