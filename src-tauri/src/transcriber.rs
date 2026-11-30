//! The single whisper.cpp worker thread.
//!
//! * Loads `ggml-base.en-q5_1.bin` once at startup and keeps one context + one
//!   state alive, so each dictation reuses the same compute buffers.
//! * Runs CPU inference with one thread per physical core (2 on this Mac).
//! * Receives a recording as chunks, in order. In live-typing mode each chunk is
//!   a phrase cut at a pause, and its text is typed into the focused app right
//!   away while the user keeps talking. The last chunk finishes the dictation:
//!   history, notification, pill result.
//! * Each phrase goes through `textproc` (fillers, voice commands, dictionary,
//!   snippets) before it is typed.
//! * Hallucination guard: whisper invents words ("Mm-hmm", "Thank you.") from
//!   noise. Its own token confidence separates the two (clean speech ≈ 0.97,
//!   hallucinated noise ≈ 0.2, see `whisper_options_experiment`), so low-confidence
//!   output is dropped. Temperature fallback is disabled: it re-decodes bad audio
//!   up to 5× (slow) and its retries hallucinate *confidently*, defeating the guard.
//! * Repetition loops: without fallback, greedy decoding can loop ("My name is
//!   X. My name is X. …", "jjjjjj") at *high* confidence, burning seconds of CPU.
//!   Output is capped at a token budget proportional to the audio length (a
//!   loop stops after ~1 s of extra decoding instead of 4 s), repeated runs are
//!   collapsed, and a looping phrase is decoded once more with fallback on and
//!   without the prompt (which is what usually seeds the loop).
//! * Warm-up: the first inference after idle is ~300 ms slower (cold caches), so a
//!   tiny silent inference runs at load and when a dictation starts after a break,
//!   while the user is still speaking.
//! * Caption reuse: the audio thread transcribes a phrase speculatively as soon
//!   as the speaker goes quiet. When that caption covered all speech in the
//!   chunk that follows, its result is used directly instead of running whisper
//!   again: the phrase is typed as soon as the pause is confirmed, and stopping
//!   a dictation after a short pause is instant.
//! * The whole "audio → text in your app" pipeline runs off the main thread.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState};

use crate::audio::{Chunk, TARGET_RATE};
use crate::controller::Controller;
use crate::db::{Db, NewTranscription};
use crate::insert::{self, Inserted};
use crate::macos::input;
use crate::macos::workspace::FrontApp;
use crate::settings::SettingsStore;

/// Default model (and the one the automated tests use).
pub const MODEL_FILE: &str = "ggml-base.en-q5_1.bin";
pub const MODEL_BASE_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/";

pub struct ModelSpec {
    pub file: &'static str,
    pub label: &'static str,
    pub mb: u32,
    pub english_only: bool,
    pub note: &'static str,
}

/// Models offered in Settings. All are quantised (q5_1) to keep RAM and load time low.
pub const MODELS: &[ModelSpec] = &[
    ModelSpec { file: "ggml-base.en-q5_1.bin", label: "Base (English)", mb: 57, english_only: true, note: "Fastest. Text about 0.6 s after a pause." },
    ModelSpec { file: "ggml-small-q5_1.bin", label: "Small (multilingual)", mb: 181, english_only: false, note: "Recommended: much better with accents and names, ~100 languages. About 3× slower." },
    ModelSpec { file: "ggml-small.en-q5_1.bin", label: "Small (English)", mb: 181, english_only: true, note: "Best English accuracy here. About 3× slower." },
    ModelSpec { file: "ggml-base-q5_1.bin", label: "Base (multilingual)", mb: 57, english_only: false, note: "Fast languages: same speed as Base English, ~100 languages, a little weaker on English." },
];

pub fn model_spec(file: &str) -> &'static ModelSpec {
    MODELS.iter().find(|m| m.file == file).unwrap_or(&MODELS[0])
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelChoice {
    pub file: String,
    pub label: String,
    pub mb: u32,
    pub english_only: bool,
    pub note: String,
    pub downloaded: bool,
    pub selected: bool,
    pub download_command: String,
}

pub fn model_choices(app: &AppHandle) -> Vec<ModelChoice> {
    let selected = app.state::<SettingsStore>().read().model.clone();
    let dir = models_dir(app);
    MODELS
        .iter()
        .map(|m| {
            let path = dir.join(m.file);
            ModelChoice {
                file: m.file.into(),
                label: m.label.into(),
                mb: m.mb,
                english_only: m.english_only,
                note: m.note.into(),
                downloaded: path.exists(),
                selected: m.file == selected,
                download_command: format!("curl -L -o \"{}\" \\\n  {}{}", path.display(), MODEL_BASE_URL, m.file),
            }
        })
        .collect()
}

pub fn models_dir(app: &AppHandle) -> PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("models")
}

pub fn model_path(app: &AppHandle) -> PathBuf {
    let file = app.state::<SettingsStore>().read().model.clone();
    models_dir(app).join(model_spec(&file).file)
}

// ---------- shared, UI-visible state ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ModelState {
    Missing,
    Loading,
    Ready,
    Error,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub state: ModelState,
    pub file: String,
    pub path: String,
    pub file_bytes: Option<u64>,
    pub load_ms: Option<u64>,
    pub threads: u32,
    pub error: Option<String>,
    pub download_url: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunStats {
    pub audio_ms: u64,
    pub inference_ms: u64,
    /// inference time / audio time; < 1 is faster than real time.
    pub real_time_factor: f64,
    pub chars: usize,
    /// Pieces the dictation was transcribed in (1 unless live typing split it at pauses).
    pub chunks: u32,
    pub speech_ms: u64,
    /// Time from pressing the shortcut until the microphone delivered audio.
    pub mic_start_ms: u64,
    pub peak: f32,
    pub device: String,
    pub device_rate: u32,
    pub dropped_samples: usize,
    pub at: i64,
}

pub struct EngineStatus {
    pub model: Mutex<ModelInfo>,
    pub last_run: Mutex<Option<RunStats>>,
    pub runs: Mutex<u64>,
}

impl EngineStatus {
    pub fn model(&self) -> ModelInfo {
        self.model.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }
    fn update(&self, f: impl FnOnce(&mut ModelInfo)) {
        f(&mut self.model.lock().unwrap_or_else(|p| p.into_inner()));
    }
}

// ---------- worker ----------

pub struct Job {
    pub chunk: Chunk,
    pub target: Option<FrontApp>,
}

pub enum WorkerCmd {
    Transcribe(Job),
    /// Provisional transcription of the phrase in progress, for the live caption.
    /// `seq` = number of chunks already sent; stale captions are dropped.
    Caption { samples: Vec<f32>, session: u64, seq: u64 },
    /// Run a tiny inference if the model has been idle, so the first phrase isn't slowed by cold caches.
    Warm,
    Reload,
    /// Free the model (e.g. before deleting the file). Replies when done.
    Unload(Sender<()>),
    Shutdown,
}

pub struct WorkerHandle {
    tx: Sender<WorkerCmd>,
    join: Mutex<Option<JoinHandle<()>>>,
    caption: Arc<CaptionGate>,
    /// Set when the user cancels (Esc): queued phrases are skipped, not typed.
    cancel: Arc<AtomicBool>,
}

/// Shared between the audio thread (sender) and the worker, so at most one
/// caption is queued and the caption rate adapts to how long they take.
#[derive(Default)]
pub struct CaptionGate {
    in_flight: AtomicBool,
    cost_ms: AtomicU64,
}

impl WorkerHandle {
    pub fn send(&self, cmd: WorkerCmd) {
        let _ = self.tx.send(cmd);
    }
    pub fn caption_in_flight(&self) -> bool {
        self.caption.in_flight.load(Ordering::Acquire)
    }
    pub fn caption_cost_ms(&self) -> u64 {
        self.caption.cost_ms.load(Ordering::Relaxed)
    }
    pub fn send_caption(&self, samples: Vec<f32>, session: u64, seq: u64) {
        self.caption.in_flight.store(true, Ordering::Release);
        self.send(WorkerCmd::Caption { samples, session, seq });
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }
    pub fn shutdown(&self, timeout: Duration) {
        self.send(WorkerCmd::Shutdown);
        crate::join_with_timeout(self.join.lock().unwrap_or_else(|p| p.into_inner()).take(), timeout);
    }
}

fn inference_threads() -> u32 {
    let mut n: i32 = 0;
    let mut len = std::mem::size_of::<i32>();
    let name = std::ffi::CString::new("hw.physicalcpu").unwrap();
    // SAFETY: i32 out-parameter.
    let rc = unsafe { libc::sysctlbyname(name.as_ptr(), &mut n as *mut i32 as *mut _, &mut len, std::ptr::null_mut(), 0) };
    if rc == 0 && n > 0 { (n as u32).min(4) } else { 2 }
}

pub fn initial_status(app: &AppHandle) -> EngineStatus {
    let path = model_path(app);
    let file = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    EngineStatus {
        model: Mutex::new(ModelInfo {
            state: ModelState::Missing,
            file: file.clone(),
            path: path.display().to_string(),
            file_bytes: std::fs::metadata(&path).ok().map(|m| m.len()),
            load_ms: None,
            threads: inference_threads(),
            error: None,
            download_url: format!("{MODEL_BASE_URL}{file}"),
        }),
        last_run: Mutex::new(None),
        runs: Mutex::new(0),
    }
}

pub fn spawn(app: AppHandle) -> WorkerHandle {
    let (tx, rx) = mpsc::channel();
    let caption = Arc::new(CaptionGate::default());
    let gate = Arc::clone(&caption);
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_flag = Arc::clone(&cancel);
    let join = std::thread::Builder::new()
        .name("wispflow-whisper".into())
        // whisper.cpp uses its own threads for the heavy lifting; this one just drives it.
        .stack_size(8 * 1024 * 1024)
        .spawn(move || run(app, rx, gate, cancel_flag))
        .expect("spawn whisper thread");
    WorkerHandle { tx, join: Mutex::new(Some(join)), caption, cancel }
}

pub(crate) struct Engine {
    state: WhisperState,
    _ctx: WhisperContext,
    threads: i32,
    multilingual: bool,
    /// The user's languages (Settings); see `pick_language`.
    languages: Vec<String>,
    /// Language settled for the current dictation: (session id, code).
    session_lang: Option<(u64, String)>,
    session: u64,
}

/// Idle time after which the next dictation warms the model up first.
const WARM_AFTER: Duration = Duration::from_secs(45);

fn run(app: AppHandle, rx: Receiver<WorkerCmd>, gate: Arc<CaptionGate>, cancel: Arc<AtomicBool>) {
    let mut engine = load(&app);
    if let Some(e) = engine.as_mut() {
        e.warm_up();
    }
    let mut last_used = Instant::now();
    let mut session: Option<Session> = None;
    let mut cached: Option<CachedCaption> = None;
    while let Ok(cmd) = rx.recv() {
        match cmd {
            WorkerCmd::Transcribe(job) => {
                handle(&app, engine.as_mut(), &mut session, job, &cancel, &mut cached);
                last_used = Instant::now();
            }
            WorkerCmd::Caption { samples, session: sid, seq } => {
                if !cancel.load(Ordering::Acquire) {
                    cached = caption(&app, engine.as_mut(), &session, samples, sid, seq, &gate);
                }
                gate.in_flight.store(false, Ordering::Release);
                last_used = Instant::now();
            }
            WorkerCmd::Warm => {
                if let Some(e) = engine.as_mut().filter(|_| last_used.elapsed() >= WARM_AFTER) {
                    let t = Instant::now();
                    e.warm_up();
                    crate::wlog!("model warmed up in {} ms after {} s idle", t.elapsed().as_millis(), last_used.elapsed().as_secs());
                    last_used = Instant::now();
                }
            }
            WorkerCmd::Reload => {
                drop(engine.take()); // free the old one first: never two models in RAM
                engine = load(&app);
            }
            WorkerCmd::Unload(done) => {
                engine = None;
                let path = model_path(&app);
                app.state::<EngineStatus>().update(|m| {
                    m.state = ModelState::Missing;
                    m.load_ms = None;
                    m.file_bytes = std::fs::metadata(&path).ok().map(|m| m.len());
                });
                let _ = done.send(());
            }
            WorkerCmd::Shutdown => break,
        }
    }
    drop(engine);
    crate::wlog!("whisper worker stopped");
}

fn load(app: &AppHandle) -> Option<Engine> {
    let status = app.state::<EngineStatus>();
    let path = model_path(app);
    let file_bytes = std::fs::metadata(&path).ok().map(|m| m.len());
    if file_bytes.is_none() {
        status.update(|m| {
            m.state = ModelState::Missing;
            m.file_bytes = None;
            m.error = None;
            m.file = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            m.path = path.display().to_string();
            m.download_url = format!("{MODEL_BASE_URL}{}", m.file);
        });
        crate::wlog!("model not found at {}", path.display());
        return None;
    }
    status.update(|m| {
        m.state = ModelState::Loading;
        m.file_bytes = file_bytes;
        m.error = None;
        m.file = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        m.path = path.display().to_string();
        m.download_url = format!("{MODEL_BASE_URL}{}", m.file);
    });
    let t0 = Instant::now();
    match create_engine(&path, status.model().threads as i32) {
        Ok(engine) => {
            let ms = t0.elapsed().as_millis() as u64;
            crate::wlog!("model {} loaded in {ms} ms ({})", path.display(), if engine.multilingual { "multilingual" } else { "English only" });
            status.update(|m| {
                m.state = ModelState::Ready;
                m.load_ms = Some(ms);
            });
            Some(engine)
        }
        Err(e) => {
            crate::wlog!("model load failed: {e}");
            status.update(|m| {
                m.state = ModelState::Error;
                m.error = Some(e);
            });
            None
        }
    }
}

pub(crate) fn create_engine(path: &Path, threads: i32) -> Result<Engine, String> {
    let mut params = WhisperContextParameters::default();
    // CPU only. This Mac's GPU (Intel HD 6000, "Metal GPUFamily macOS 1") lacks the
    // SIMD-group reductions whisper.cpp's Metal kernels need, so the heavy matrix
    // work would fall back to the CPU anyway, and the GPU would take ~1 GB of the
    // shared 8 GB RAM. Flash attention is also off: measured ~40% slower on this CPU.
    params.use_gpu = false;
    params.flash_attn = false;
    let path_str = path.to_str().ok_or("model path is not valid UTF-8")?;
    let ctx = WhisperContext::new_with_params(path_str, params).map_err(|e| format!("{e:?}"))?;
    let state = ctx.create_state().map_err(|e| format!("{e:?}"))?;
    let multilingual = ctx.is_multilingual();
    Ok(Engine { state, _ctx: ctx, threads, multilingual, languages: vec!["en".into()], session_lang: None, session: 0 })
}

impl Engine {
    #[cfg(test)]
    pub(crate) fn transcribe(&mut self, samples: &[f32]) -> Result<String, String> {
        self.transcribe_with(samples, audio_ctx_for(samples.len()), None).map(|t| t.text)
    }

    /// One short silent inference: pages the weights back in and warms the caches.
    fn warm_up(&mut self) {
        let silence = vec![0f32; TARGET_RATE as usize * 11 / 10];
        // Fixed language: no detection pass, and the dictation's language is untouched.
        let saved = (self.session_lang.take(), self.session);
        self.session = u64::MAX;
        self.session_lang = Some((u64::MAX, "en".into()));
        let _ = self.transcribe_with(&silence, Some(384), None);
        (self.session_lang, self.session) = saved;
    }

    /// `audio_ctx`: encoder window in 20 ms frames (None = full 30 s).
    /// `prompt`: preceding text, which helps continuity across chunks.
    pub(crate) fn transcribe_with(&mut self, samples: &[f32], audio_ctx: Option<i32>, prompt: Option<&str>) -> Result<Transcript, String> {
        self.decode(samples, audio_ctx, prompt, false)
    }

    /// A finished phrase: like `transcribe_with`, but a looping result is
    /// decoded again with fallback and no prompt, and the better one kept.
    pub(crate) fn transcribe_phrase(&mut self, samples: &[f32], audio_ctx: Option<i32>, prompt: Option<&str>) -> Result<Transcript, String> {
        let first = self.decode(samples, audio_ctx, prompt, false)?;
        if !first.looped {
            return Ok(first);
        }
        let t = Instant::now();
        let retry = self.decode(samples, audio_ctx, None, true)?;
        crate::wlog!("looping output {:?}; retried in {} ms: {:?}", first.text, t.elapsed().as_millis(), retry.text);
        Ok(if retry.looped && retry.text.len() < first.text.len() / 2 { first } else { retry })
    }

    /// Sets the user's languages and which dictation the next audio belongs to.
    pub(crate) fn prepare(&mut self, languages: &[String], session: u64) {
        if self.languages != languages {
            self.languages = languages.to_vec();
            self.session_lang = None;
        }
        self.session = session;
    }

    /// Language for this audio. English-only models: "en". One language chosen:
    /// that one. Several: detected on the first audio of each dictation, but only
    /// among the chosen ones (so accented English isn't taken for another
    /// language), then kept for the rest of it. None chosen: whisper's own
    /// detection ("auto"), also kept once known.
    fn pick_language(&mut self, samples: &[f32]) -> String {
        if !self.multilingual {
            return "en".into();
        }
        if let Some((sid, lang)) = &self.session_lang {
            if *sid == self.session {
                return lang.clone();
            }
        }
        match self.languages.len() {
            0 => "auto".into(),
            1 => self.languages[0].clone(),
            _ => {
                let t = Instant::now();
                let threads = self.threads.max(1) as usize;
                let detected = self
                    .state
                    .pcm_to_mel(samples, threads)
                    .ok()
                    .and_then(|_| self.state.lang_detect(0, threads).ok())
                    .and_then(|(_, probs)| {
                        self.languages
                            .iter()
                            .filter_map(|l| Some((l.clone(), *probs.get(whisper_rs::get_lang_id(l)? as usize)?)))
                            .max_by(|a, b| a.1.total_cmp(&b.1))
                    });
                let lang = detected.map(|(l, _)| l).unwrap_or_else(|| self.languages[0].clone());
                crate::wlog!("language detected among {:?}: {lang} ({} ms)", self.languages, t.elapsed().as_millis());
                self.session_lang = Some((self.session, lang.clone()));
                lang
            }
        }
    }

    fn decode(&mut self, samples: &[f32], audio_ctx: Option<i32>, prompt: Option<&str>, fallback: bool) -> Result<Transcript, String> {
        let lang = self.pick_language(samples);
        let mut p = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        p.set_n_threads(self.threads);
        p.set_language(Some(&lang));
        p.set_translate(false);
        p.set_no_context(true);
        p.set_suppress_blank(true);
        p.set_print_special(false);
        p.set_print_progress(false);
        p.set_print_realtime(false);
        p.set_print_timestamps(false);
        p.set_no_timestamps(true); // dictation needs text only
        p.set_suppress_nst(true); // drop non-speech tokens like "(music)"
        // No fallback re-decoding (see module docs), except to escape a loop.
        p.set_temperature_inc(if fallback { 0.2 } else { 0.0 });
        p.set_max_tokens(token_budget(samples.len()));
        if let Some(ctx) = audio_ctx {
            p.set_audio_ctx(ctx);
        }
        if let Some(prompt) = prompt.filter(|s| !s.is_empty()) {
            p.set_initial_prompt(prompt);
        }
        self.state.full(p, samples).map_err(|e| format!("{e:?}"))?;
        let n = self.state.full_n_segments().map_err(|e| format!("{e:?}"))?;
        let mut parts = Vec::new();
        let (mut prob_sum, mut tokens) = (0f32, 0u32);
        for i in 0..n {
            if let Ok(seg) = self.state.full_get_segment_text(i) {
                parts.push(seg);
            }
            for j in 0..self.state.full_n_tokens(i).unwrap_or(0) {
                // Skip special tokens like [_BEG_] / [_TT_42].
                let special = self.state.full_get_token_text_lossy(i, j).map(|t| t.starts_with("[_")).unwrap_or(true);
                if !special {
                    prob_sum += self.state.full_get_token_prob(i, j).unwrap_or(0.0);
                    tokens += 1;
                }
            }
        }
        let confidence = if tokens > 0 { prob_sum / tokens as f32 } else { 0.0 };
        let language = if lang == "auto" {
            let id = self.state.full_lang_id_from_state().unwrap_or(-1);
            let code = whisper_rs::get_lang_str(id).unwrap_or("en").to_string();
            self.session_lang = Some((self.session, code.clone()));
            code
        } else {
            lang
        };
        let raw = clean(&parts);
        let text = collapse_repeats(&raw);
        let looped = text.split_whitespace().count() < raw.split_whitespace().count() || text.len() + 3 < raw.len() || tokens >= token_budget(samples.len()) as u32;
        Ok(Transcript { text, confidence, looped, language })
    }
}

#[derive(Clone)]
pub(crate) struct Transcript {
    pub text: String,
    /// Mean token probability, 0–1.
    pub confidence: f32,
    /// Whisper repeated itself or ran out of token budget.
    pub looped: bool,
    /// Language code the text is in ("en", "hi" …).
    pub language: String,
}

/// Most tokens a clip of `samples` can plausibly need: fast speech is ~3 words
/// (~4–5 tokens) per second, so 8/s plus a margin never cuts real speech.
pub(crate) fn token_budget(samples: usize) -> i32 {
    (samples as u64 * 8 / TARGET_RATE as u64) as i32 + 16
}

/// Removes decoding loops: a phrase (2–8 words) repeated three or more times
/// back to back keeps one copy, a single word keeps two ("very very"), and a
/// run of five or more of one letter ("jjjjjjj") is cut to two ("www" survives).
pub(crate) fn collapse_repeats(text: &str) -> String {
    let mut words: Vec<String> = text.split_whitespace().map(|w| {
        let chars: Vec<char> = w.chars().collect();
        let mut out = String::new();
        let mut i = 0;
        while i < chars.len() {
            let run = chars[i..].iter().take_while(|&&c| c == chars[i]).count();
            let keep = if run >= 5 && chars[i].is_alphabetic() { 2 } else { run };
            out.extend(std::iter::repeat(chars[i]).take(keep));
            i += run;
        }
        out
    }).collect();
    let key = |w: &String| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    for n in 1..=8 {
        let mut i = 0;
        while i + 2 * n <= words.len() {
            let same = |a: usize, b: usize| (0..n).all(|k| key(&words[a + k]) == key(&words[b + k]));
            // Count back-to-back copies of words[i..i+n].
            let mut copies = 1;
            while i + (copies + 1) * n <= words.len() && same(i, i + copies * n) {
                copies += 1;
            }
            if copies > 2 {
                let keep = if n == 1 { 2 } else { 1 };
                words.drain(i + keep * n..i + copies * n);
            }
            i += 1;
        }
    }
    words.join(" ")
}

/// Phrases whisper typically invents from silence or noise.
const HALLUCINATIONS: &[&str] = &["thank you", "thanks for watching", "thank you for watching", "you", "bye", "okay", "so", "and", "i"];

/// Whether to discard a transcript as a likely hallucination.
pub(crate) fn is_hallucination(t: &Transcript) -> bool {
    if t.confidence < 0.4 {
        return true;
    }
    let core: String = t.text.chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect::<String>().to_lowercase();
    HALLUCINATIONS.contains(&core.trim()) && t.confidence < 0.75
}

/// Whisper's prompt: dictionary words first (spelling bias), then the end of
/// the text so far (continuity across phrases).
fn build_prompt(settings: &crate::settings::Settings, text: &str) -> String {
    let vocab = settings.vocabulary_prompt();
    let tail = tail_chars(text, 200);
    match (vocab.is_empty(), tail.is_empty()) {
        (true, _) => tail.to_string(),
        (false, true) => format!("{vocab}."),
        (false, false) => format!("{vocab}. {tail}"),
    }
}

/// Encoder context (in 20 ms frames) for a clip, or None to use the full 30 s window.
pub(crate) fn audio_ctx_for(samples: usize) -> Option<i32> {
    const FULL: i32 = 1500;
    let frames = (samples as u64 * 50 / TARGET_RATE as u64) as i32; // 50 frames per second
    let ctx = frames + 128; // ~2.5 s of margin keeps accuracy at clip edges
    (ctx < FULL - 100).then_some(ctx.max(384))
}

/// Joins segments and drops whisper's non-speech markers like "[BLANK_AUDIO]" or "(wind blowing)".
pub(crate) fn clean(segments: &[String]) -> String {
    let mut out = String::new();
    for seg in segments {
        let s = seg.trim();
        let marker = (s.starts_with('[') && s.ends_with(']')) || (s.starts_with('(') && s.ends_with(')'));
        if s.is_empty() || marker {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(s);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The latest caption's raw result, reusable for the chunk it covered.
struct CachedCaption {
    session: u64,
    seq: u64,
    transcript: Transcript,
    ms: u64,
}

/// One dictation in progress: the text produced so far and running totals.
#[derive(Default)]
struct Session {
    /// Recording ID from the audio thread.
    id: u64,
    text: String,
    /// Each addition typed so far (so "scratch that" can remove the last one).
    pieces: Vec<String>,
    audio_ms: u64,
    inference_ms: u64,
    chunks: u32,
    /// Chunks received (transcribed or skipped); used to drop stale captions.
    received: u64,
    /// How live insertion went (Pasted / Accessibility), once something was inserted.
    inserted: Option<Inserted>,
    /// Why live insertion stopped (no permission, Wispflow focused, copy-only mode).
    /// The full text is then copied to the clipboard at the end.
    blocked: Option<String>,
    model_missing: bool,
    /// The last phrase's full stop was held back by a casual style.
    held_period: bool,
}

/// Raises quiet recordings to a consistent level (whisper is level-sensitive).
/// Gain is capped so near-silence isn't amplified into loud noise.
pub(crate) fn normalise(samples: &mut [f32], peak: f32) {
    if peak <= 0.0 {
        return;
    }
    let gain = (0.9 / peak).min(20.0);
    if gain > 1.05 {
        for s in samples.iter_mut() {
            *s *= gain;
        }
    }
}

pub(crate) fn tail_chars(s: &str, n: usize) -> &str {
    let count = s.chars().count();
    if count <= n {
        return s;
    }
    let skip = s.char_indices().nth(count - n).map(|(i, _)| i).unwrap_or(0);
    &s[skip..]
}

/// The text to append after `prev`: a separating space unless `piece` starts with punctuation.
pub(crate) fn join_piece(prev: &str, piece: &str) -> String {
    let punct = piece.starts_with(|c: char| ".,!?;:)".contains(c));
    if prev.is_empty() || punct {
        piece.to_string()
    } else {
        format!(" {piece}")
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Caption<'a> {
    /// End of the text already typed into the app.
    committed: &'a str,
    /// Provisional text of the phrase being spoken (may still change).
    partial: &'a str,
}

fn emit_caption(app: &AppHandle, committed: &str, partial: &str) {
    let _ = app.emit_to(crate::pill::LABEL, "caption", Caption { committed: tail_chars(committed, 120), partial });
}

/// Live caption: transcribe the phrase in progress without committing it.
fn caption(
    app: &AppHandle,
    engine: Option<&mut Engine>,
    session: &Option<Session>,
    mut samples: Vec<f32>,
    sid: u64,
    seq: u64,
    gate: &CaptionGate,
) -> Option<CachedCaption> {
    let engine = engine?;
    // A session still open from an older recording can't be this one's.
    let current = session.as_ref().filter(|s| s.id == sid);
    let received = current.map(|s| s.received).unwrap_or(0);
    if seq < received {
        return None; // that phrase was already committed
    }
    let committed = current.map(|s| s.text.as_str()).unwrap_or("");
    let peak = crate::audio::robust_peak(&samples);
    normalise(&mut samples, peak);
    let min = TARGET_RATE as usize * 11 / 10;
    if samples.len() < min {
        samples.resize(min, 0.0);
    }
    let settings = app.state::<SettingsStore>().get();
    let prompt = build_prompt(&settings, committed);
    engine.prepare(&settings.languages, sid);
    let t0 = Instant::now();
    let result = engine.transcribe_with(&samples, audio_ctx_for(samples.len()), Some(&prompt));
    let ms = t0.elapsed().as_millis() as u64;
    gate.cost_ms.store(ms, Ordering::Relaxed);
    let t = result.ok()?;
    crate::wlog!("caption ({} ms audio, {ms} ms, conf {:.2}): {:?}", samples.len() / 16, t.confidence, t.text);
    if !is_hallucination(&t) {
        let shown = crate::textproc::process(&t.text, &for_language(&settings, &t.language));
        emit_caption(app, committed, &shown.text);
    }
    Some(CachedCaption { session: sid, seq, transcript: t, ms })
}

/// The English rules (fillers, spoken punctuation, "scratch that") only make
/// sense for English text; other languages keep dictionary and snippets only.
fn for_language(settings: &crate::settings::Settings, language: &str) -> crate::settings::Settings {
    let mut s = settings.clone();
    if language != "en" {
        s.smart_format = false;
        s.voice_commands = false;
    }
    s
}

/// Removes the last typed phrase ("scratch that").
fn undo_last(s: &mut Session, live: bool, target: Option<&FrontApp>) {
    let Some(last) = s.pieces.pop() else { return };
    s.text.truncate(s.text.len() - last.len());
    if !live || s.blocked.is_some() || s.inserted.is_none() {
        return; // not typed into the app yet
    }
    // Only press delete if the user is still in the app we typed into.
    let front = crate::macos::workspace::frontmost_app().map(|a| a.pid);
    if target.is_some_and(|t| Some(t.pid) != front) {
        crate::wlog!("scratch that: focus moved to another app, not deleting");
        return;
    }
    let n = last.chars().count();
    crate::wlog!("scratch that: deleting {n} characters");
    input::post_backspaces(n);
}

fn handle(
    app: &AppHandle,
    engine: Option<&mut Engine>,
    session: &mut Option<Session>,
    job: Job,
    cancel: &AtomicBool,
    cached: &mut Option<CachedCaption>,
) {
    let Job { chunk, target } = job;
    let Chunk { session: sid, caption_reusable, samples, speech_ms, peak, final_info } = chunk;
    if cancel.load(Ordering::Acquire) {
        if let Some(info) = final_info.filter(|i| i.cancelled) {
            cancel.store(false, Ordering::Release);
            let s = session.take().unwrap_or_default();
            crate::wlog!("dictation cancelled ({} chars were already typed)", s.text.len());
            let msg = if s.text.is_empty() || !app.state::<SettingsStore>().read().live_typing {
                "Cancelled. Nothing was typed.".to_string()
            } else {
                "Cancelled. Phrases already typed were kept.".to_string()
            };
            let _ = info;
            return app.state::<Controller>().finish(app, false, "Cancelled", msg);
        }
        return; // a phrase from the cancelled dictation: skip it
    }
    let settings = app.state::<SettingsStore>().get();
    let s = session.get_or_insert_with(|| Session { id: sid, ..Session::default() });
    // The speculative caption for exactly this chunk, if there is one.
    let reuse = cached
        .take()
        .filter(|c| caption_reusable && c.session == sid && c.seq == s.received);
    let chunk_ms = samples.len() as u64 * 1000 / TARGET_RATE as u64;
    s.audio_ms += chunk_ms;
    s.received += 1;

    // 1. Transcribe this chunk if it contains speech.
    match engine {
        None => s.model_missing = true,
        // A short last word ("yes", "dot com") can be ~150 ms of loud frames, so
        // the bar is low; the confidence guard below catches noise that slips in.
        Some(_) if speech_ms < 120 || chunk_ms < 300 => {
            crate::wlog!("chunk {chunk_ms} ms skipped (speech {speech_ms} ms)");
        }
        Some(engine) => {
            let mut samples = samples;
            normalise(&mut samples, peak);
            // whisper.cpp ignores input shorter than 1 s, so pad short clips with silence.
            let min = TARGET_RATE as usize * 11 / 10;
            if samples.len() < min {
                samples.resize(min, 0.0);
            }
            // Dictionary words + earlier text as context: spelling and punctuation
            // stay consistent across chunks.
            let (result, ms) = match reuse {
                Some(c) => {
                    crate::wlog!("chunk {chunk_ms} ms: reused the live caption (saved ~{} ms)", c.ms);
                    (Ok(c.transcript), 0)
                }
                None => {
                    let prompt = build_prompt(&settings, &s.text);
                    engine.prepare(&settings.languages, sid);
                    let t0 = Instant::now();
                    let r = engine.transcribe_phrase(&samples, audio_ctx_for(samples.len()), Some(&prompt));
                    (r, t0.elapsed().as_millis() as u64)
                }
            };
            drop(samples); // release audio before inserting
            s.inference_ms += ms;
            s.chunks += 1;
            match result {
                Ok(t) if is_hallucination(&t) && !t.text.is_empty() => {
                    crate::wlog!("chunk {chunk_ms} ms: dropped likely hallucination {:?} (conf {:.2}, {ms} ms)", t.text, t.confidence);
                }
                Ok(t) if !t.text.is_empty() => {
                    crate::wlog!("chunk {chunk_ms} ms transcribed in {ms} ms (conf {:.2}): {:?}", t.confidence, t.text);
                    let processed = crate::textproc::process_after(&t.text, &for_language(&settings, &t.language), &s.text);
                    if processed.undo_previous {
                        undo_last(s, settings.live_typing, target.as_ref());
                    }
                    if processed.text != t.text {
                        crate::wlog!("formatted: {:?}", processed.text);
                    }
                    let piece = processed.text;
                    if piece.is_empty() {
                        emit_caption(app, &s.text, "");
                        return finish_if_final(app, session, final_info, target, &settings);
                    }
                    // Style for the app being typed into (Formal / Casual / Very casual).
                    let style = settings.styles.for_app(target.as_ref().map(|t| t.bundle_id.as_str()).unwrap_or(""));
                    let styled = crate::style::apply(&piece, style, s.held_period, &settings.dictionary);
                    s.held_period = styled.held_period;
                    let piece = styled.text;
                    let mut addition = if piece.starts_with('\n') || s.text.ends_with('\n') {
                        piece.clone()
                    } else {
                        join_piece(&s.text, &piece)
                    };
                    if styled.period_before {
                        addition.insert(0, '.');
                    }
                    s.text.push_str(&addition);
                    s.pieces.push(addition.clone());
                    if settings.live_typing && s.blocked.is_none() {
                        match insert::insert(&addition, settings.insert_method, settings.restore_clipboard) {
                            Inserted::Copied(reason) => {
                                crate::wlog!("live typing stopped: {reason}");
                                s.blocked = Some(reason);
                            }
                            done => s.inserted = Some(done),
                        }
                    }
                }
                Ok(_) => crate::wlog!("chunk {chunk_ms} ms: no words recognised ({ms} ms)"),
                Err(e) => crate::wlog!("chunk transcription failed: {e}"),
            }
        }
    }

    emit_caption(app, &s.text, "");
    finish_if_final(app, session, final_info, target, &settings);
}

/// After the last chunk: history, notification, pill result.
fn finish_if_final(
    app: &AppHandle,
    session: &mut Option<Session>,
    final_info: Option<crate::audio::SessionInfo>,
    target: Option<FrontApp>,
    settings: &crate::settings::Settings,
) {
    let Some(info) = final_info else { return }; // more chunks to come
    let s = session.take().unwrap_or_default();
    let controller = app.state::<Controller>();
    if s.model_missing {
        return controller.fail(app, "Model not loaded", "Speech model is missing or failed to load. Open Settings → Speech model.".into());
    }
    if info.peak == 0.0 {
        return controller.fail(
            app,
            "Mic is silent",
            "The microphone delivered pure silence. Check System Preferences → Security & Privacy → Microphone.".into(),
        );
    }

    let status = app.state::<EngineStatus>();
    *status.last_run.lock().unwrap_or_else(|p| p.into_inner()) = Some(RunStats {
        audio_ms: s.audio_ms,
        inference_ms: s.inference_ms,
        real_time_factor: s.inference_ms as f64 / s.audio_ms.max(1) as f64,
        chars: s.text.chars().count(),
        chunks: s.chunks,
        speech_ms: info.speech_ms,
        mic_start_ms: info.mic_start_ms,
        peak: info.peak,
        device: info.device.clone(),
        device_rate: info.device_rate,
        dropped_samples: info.dropped,
        at: crate::db::now_ms(),
    });
    *status.runs.lock().unwrap_or_else(|p| p.into_inner()) += 1;

    // Speech detected for under a quarter of the recording at a low level usually
    // means the Mac's input volume is too low.
    let too_quiet = info.peak < 0.1 && info.speech_ms * 4 < info.total_ms;
    let quiet_hint = "Your microphone is very quiet. Raise the input volume on Wispflow's Home tab \
                      (or System Preferences → Sound → Input).";
    if too_quiet {
        crate::wlog!("microphone too quiet: peak {:.3}, speech {} of {} ms", info.peak, info.speech_ms, info.total_ms);
    }
    if s.text.is_empty() {
        let (pill, msg) = if too_quiet || info.speech_ms < 300 {
            ("Mic too quiet", quiet_hint.to_string())
        } else {
            ("No speech", "Whisper couldn't recognise any words.".to_string())
        };
        return controller.finish(app, false, pill, msg);
    }

    controller.pasting(app);
    let outcome = if settings.live_typing {
        match s.blocked {
            Some(reason) => {
                insert::copy(&s.text); // the whole dictation, not just the last phrase
                Inserted::Copied(reason)
            }
            None => s.inserted.unwrap_or(Inserted::Pasted),
        }
    } else {
        insert::insert(&s.text, settings.insert_method, settings.restore_clipboard)
    };
    crate::wlog!("dictation done: {} chars, {} chunks, outcome {outcome:?}", s.text.len(), s.chunks);

    let target_name = crate::macos::workspace::frontmost_app()
        .map(|a| a.name)
        .or(target.map(|t| t.name));
    if settings.keep_history {
        let _ = app.state::<Db>().insert(&NewTranscription {
            text: &s.text,
            audio_ms: s.audio_ms,
            inference_ms: s.inference_ms,
            target_app: target_name.as_deref(),
            outcome: outcome.code(),
        });
        controller.history_changed(app);
    }

    let (pill, mut message) = match &outcome {
        Inserted::Pasted | Inserted::Accessibility => {
            ("Inserted", format!("Inserted into {}", target_name.as_deref().unwrap_or("the focused app")))
        }
        Inserted::Copied(reason) => ("Copied, press ⌘V", reason.clone()),
    };
    if too_quiet {
        message = format!("{message}. Only part of what you said may have been heard: {quiet_hint}");
    }
    if settings.notifications {
        let preview: String = s.text.chars().take(120).collect();
        let _ = app.notification().builder().title(format!("Wispflow: {pill}")).body(preview).show();
    }
    controller.finish(app, true, pill, message);
}
