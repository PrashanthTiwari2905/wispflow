//! Dictation state machine.
//!
//! ```text
//!   Idle ──press──► Recording ──press / max length──► Transcribing ──► Pasting ──► Done ─┐
//!    ▲                  │ mic error                        │ no model / no speech        │
//!    │                  ▼                                  ▼                             │
//!    └────────────── Error (shown ~1.6 s) ◄────────────────┘          (shown ~1.6 s) ◄───┘
//! ```
//!
//! Hold-to-talk: hold the shortcut while speaking; a quick tap (< 350 ms)
//! instead *locks* recording hands-free until the next tap.
//! Esc cancels a recording. It is registered as a global key only while
//! recording, so Esc works normally in other apps the rest of the time.
//!
//! Every phase change goes through `transition`, which updates shared state and
//! notifies the UI (event), tray menu and pill from one place. Done / Error fall
//! back to Idle after a short delay, guarded by a generation counter so a new
//! dictation started meanwhile is never clobbered.

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::audio::{AudioCmd, AudioHandle, Chunk};
use crate::macos::workspace::{self, FrontApp};
use crate::settings::{SettingsStore, Trigger};
use crate::transcriber::{EngineStatus, Job, ModelState, WorkerCmd, WorkerHandle};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut};
use crate::{pill, tray};

pub const STATUS_EVENT: &str = "status";
pub const HISTORY_EVENT: &str = "history-changed";
const RESULT_LINGER: Duration = Duration::from_millis(1600);
/// In hold mode, releasing sooner than this counts as a tap: recording stays on (hands-free).
const TAP: Duration = Duration::from_millis(350);

/// Wait this long after the start sound before muting the speakers, so the sound is heard.
const MUTE_DELAY: Duration = Duration::from_millis(250);

pub fn cancel_shortcut() -> Shortcut {
    Shortcut::new(None, Code::Escape)
}

/// ⌃⌘V, as in Wispr Flow.
pub fn paste_last_shortcut() -> Shortcut {
    Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SUPER), Code::KeyV)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Idle,
    Recording,
    Transcribing,
    Pasting,
    Done,
    Error,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub phase: Phase,
    pub shortcut: String,
    /// Longer explanation for the main window.
    pub message: Option<String>,
    /// Short label for the pill.
    pub pill_text: Option<String>,
}

struct Inner {
    phase: Phase,
    generation: u64,
    recording_started: Option<Instant>,
    target: Option<FrontApp>,
    /// Hold mode: hands-free after a quick tap.
    locked: bool,
    /// Output device we muted for this dictation (to unmute afterwards).
    muted: Option<u32>,
    shortcut: String,
    message: Option<String>,
    pill_text: Option<String>,
}

pub struct Controller {
    inner: Mutex<Inner>,
}

impl Default for Controller {
    fn default() -> Self {
        Self {
            inner: Mutex::new(Inner {
                phase: Phase::Idle,
                generation: 0,
                recording_started: None,
                target: None,
                locked: false,
                muted: None,
                shortcut: String::new(),
                message: None,
                pill_text: None,
            }),
        }
    }
}

impl Controller {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn status(&self) -> Status {
        let s = self.lock();
        Status { phase: s.phase, shortcut: s.shortcut.clone(), message: s.message.clone(), pill_text: s.pill_text.clone() }
    }

    pub fn phase(&self) -> Phase {
        self.lock().phase
    }

    pub fn set_shortcut_label(&self, app: &AppHandle, label: String) {
        self.lock().shortcut = label;
        let _ = app.emit(STATUS_EVENT, self.status());
    }

    /// Global shortcut key-down / key-up. Toggle mode acts on key-down only;
    /// hold mode starts on key-down and stops on key-up.
    pub fn on_shortcut(&self, app: &AppHandle, pressed: bool) {
        let trigger = app.state::<SettingsStore>().read().trigger;
        self.on_trigger(app, trigger, pressed);
    }

    /// Fn key down / up: always hold-to-talk (quick tap = hands-free).
    pub fn on_fn(&self, app: &AppHandle, pressed: bool) {
        self.on_trigger(app, Trigger::Hold, pressed);
    }

    /// Another key was pressed while Fn was held: Fn was a modifier (Fn+arrow …),
    /// so a recording that Fn just started is thrown away.
    pub fn on_fn_chord(&self, app: &AppHandle) {
        let just_started = {
            let s = self.lock();
            s.phase == Phase::Recording && !s.locked && s.recording_started.is_some_and(|t| t.elapsed() < Duration::from_secs(2))
        };
        if just_started {
            crate::wlog!("fn used as a modifier; discarding the recording");
            self.cancel(app);
        }
    }

    fn on_trigger(&self, app: &AppHandle, trigger: Trigger, pressed: bool) {
        match (trigger, pressed) {
            (Trigger::Toggle, true) => self.toggle(app, "shortcut"),
            (Trigger::Toggle, false) => {}
            (Trigger::Hold, true) => match self.phase() {
                Phase::Idle | Phase::Done | Phase::Error => {
                    crate::wlog!("hold started");
                    self.start(app);
                }
                // Tap while hands-free: finish. (Auto-repeat key-downs while held are ignored.)
                Phase::Recording if self.lock().locked => {
                    crate::wlog!("hands-free stopped");
                    self.stop(app);
                }
                _ => {}
            },
            (Trigger::Hold, false) => {
                let (recording, locked, held) = {
                    let s = self.lock();
                    (s.phase == Phase::Recording, s.locked, s.recording_started.map(|t| t.elapsed()))
                };
                if !recording || locked {
                    return;
                }
                if held.is_some_and(|h| h < TAP) {
                    crate::wlog!("quick tap: hands-free until the next tap");
                    self.lock().locked = true;
                    let _ = app.emit(STATUS_EVENT, self.status_with_pill(Some("Hands-free".into())));
                } else {
                    crate::wlog!("hold released");
                    self.stop(app);
                }
            }
        }
    }

    fn status_with_pill(&self, pill_text: Option<String>) -> Status {
        let mut s = self.lock();
        s.pill_text = pill_text;
        Status { phase: s.phase, shortcut: s.shortcut.clone(), message: s.message.clone(), pill_text: s.pill_text.clone() }
    }

    /// Esc while recording: stop and discard. Phrases already typed in live mode stay.
    pub fn cancel(&self, app: &AppHandle) {
        if self.phase() != Phase::Recording {
            return;
        }
        crate::wlog!("cancel requested");
        app.state::<WorkerHandle>().cancel();
        app.state::<AudioHandle>().send(AudioCmd::Cancel);
        self.transition(app, Phase::Transcribing, None, Some("Cancelling".into()));
    }

    /// Tray / button / toggle-shortcut entry point.
    pub fn toggle(&self, app: &AppHandle, source: &str) {
        let phase = self.phase();
        crate::wlog!("toggle from {source} while {phase:?}");
        match phase {
            Phase::Idle | Phase::Done | Phase::Error => self.start(app),
            Phase::Recording => self.stop(app),
            Phase::Transcribing | Phase::Pasting => {} // busy: ignore
        }
    }

    fn start(&self, app: &AppHandle) {
        let model = app.state::<EngineStatus>().model();
        match model.state {
            ModelState::Ready => {}
            ModelState::Loading => return self.fail(app, "Almost ready…", "Wispflow is getting ready. Try again in a moment.".into()),
            _ => {
                let d = app.state::<crate::download::Downloads>().status();
                let pct = if d.total > 0 { d.received * 100 / d.total } else { 0 };
                return if d.active {
                    self.fail(app, &format!("Setting up {pct}%"), format!("Wispflow is finishing setup ({pct}%). It'll be ready in a moment."))
                } else {
                    self.fail(app, "Setup not finished", "Wispflow needs the internet once to finish setting up. Open Wispflow to see progress.".into())
                };
            }
        }
        {
            let mut s = self.lock();
            s.recording_started = Some(Instant::now());
            s.locked = false;
            // Remember where the user was typing (for history; paste goes to whatever is focused).
            s.target = workspace::frontmost_app();
        }
        let live = app.state::<SettingsStore>().read().live_typing;
        // Warm the model (if it sat idle) while the user starts speaking.
        app.state::<WorkerHandle>().send(WorkerCmd::Warm);
        // Recording before the mic starts, so `mic_live` always sees this phase.
        self.transition(app, Phase::Recording, None, None);
        app.state::<AudioHandle>().send(AudioCmd::Start { live });
        // The start sound waits for `mic_live`: the built-in mic can take ~0.7 s
        // to power up, and a sound at key-press would invite speech it can't hear.
    }

    /// The microphone delivered its first audio: cue the user to speak now,
    /// then (after the cue) mute anything playing on the speakers.
    pub fn mic_live(&self, app: &AppHandle) {
        let generation = {
            let s = self.lock();
            if s.phase != Phase::Recording {
                return;
            }
            s.generation
        };
        let (sounds, mute) = {
            let st = app.state::<SettingsStore>();
            let st = st.read();
            (st.sounds, st.mute_media)
        };
        if sounds {
            play_sound(app, "Tink");
        }
        if mute {
            // After the start sound; only if this recording is still going.
            let app = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(MUTE_DELAY);
                let c = app.state::<Controller>();
                let mut s = c.lock();
                if s.generation == generation && s.phase == Phase::Recording {
                    s.muted = crate::macos::audio_volume::mute_output_if_playing();
                    if s.muted.is_some() {
                        crate::wlog!("speakers muted while dictating");
                    }
                }
            });
        }
    }

    /// ⌃⌘V: types the most recent transcription again (e.g. after it went to the wrong place).
    pub fn paste_last(&self, app: &AppHandle) {
        if matches!(self.phase(), Phase::Recording | Phase::Transcribing | Phase::Pasting) {
            return;
        }
        let app = app.clone();
        // Off the main thread: inserting waits for the target app to read the clipboard.
        std::thread::spawn(move || {
            let last = app.state::<crate::db::Db>().list(None, 1, 0).ok().and_then(|v| v.into_iter().next());
            let Some(item) = last else {
                crate::wlog!("paste last: history is empty");
                return;
            };
            let st = app.state::<SettingsStore>().get();
            crate::macos::input::wait_modifiers_released(Duration::from_secs(2));
            let outcome = crate::insert::insert(&item.text, st.insert_method, st.restore_clipboard);
            crate::wlog!("paste last transcript ({} chars): {outcome:?}", item.text.len());
        });
    }

    fn stop(&self, app: &AppHandle) {
        app.state::<AudioHandle>().send(AudioCmd::Stop);
        self.transition(app, Phase::Transcribing, None, Some("Transcribing".into()));
    }

    /// Audio thread hit the max recording length.
    pub fn auto_stopped(&self, app: &AppHandle) {
        if self.phase() == Phase::Recording {
            self.transition(app, Phase::Transcribing, Some("Reached the maximum recording length.".into()), Some("Transcribing".into()));
        }
    }

    /// Audio thread delivers a chunk (a phrase in live mode, or the final rest);
    /// hand it to the whisper worker, which processes chunks in order.
    pub fn chunk_ready(&self, app: &AppHandle, chunk: Chunk) {
        let target = self.lock().target.clone();
        let secs = chunk.samples.len() as f32 / crate::audio::TARGET_RATE as f32;
        match &chunk.final_info {
            Some(i) => crate::wlog!(
                "final chunk {secs:.1}s; session {:.1}s, speech {:.1}s, peak {:.3}, mic start {} ms, {} samples dropped{}",
                i.total_ms as f32 / 1000.0,
                i.speech_ms as f32 / 1000.0,
                i.peak,
                i.mic_start_ms,
                i.dropped,
                if i.auto_stopped { ", stopped at max length" } else { "" }
            ),
            None => crate::wlog!("phrase chunk {secs:.1}s (speech {:.1}s, peak {:.3})", chunk.speech_ms as f32 / 1000.0, chunk.peak),
        }
        app.state::<WorkerHandle>().send(WorkerCmd::Transcribe(Job { chunk, target }));
    }

    pub fn pasting(&self, app: &AppHandle) {
        self.transition(app, Phase::Pasting, None, Some("Inserting".into()));
    }

    pub fn fail(&self, app: &AppHandle, pill_text: &str, message: String) {
        crate::wlog!("{pill_text}: {message}");
        self.finish(app, false, pill_text, message);
    }

    /// Show the result briefly in the pill, then return to Idle.
    pub fn finish(&self, app: &AppHandle, ok: bool, pill_text: &str, message: String) {
        let phase = if ok { Phase::Done } else { Phase::Error };
        let generation = self.transition(app, phase, Some(message), Some(pill_text.to_string()));
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(RESULT_LINGER);
            let c = app.state::<Controller>();
            let still_same = c.lock().generation == generation;
            if still_same {
                let message = c.lock().message.clone();
                c.transition(&app, Phase::Idle, message, None);
            }
        });
    }

    pub fn history_changed(&self, app: &AppHandle) {
        let _ = app.emit(HISTORY_EVENT, ());
    }

    fn transition(&self, app: &AppHandle, phase: Phase, message: Option<String>, pill_text: Option<String>) -> u64 {
        let (status, generation, prev) = {
            let mut s = self.lock();
            let prev = s.phase;
            s.phase = phase;
            s.generation += 1;
            if message.is_some() || phase == Phase::Recording {
                s.message = message;
            }
            s.pill_text = pill_text;
            (
                Status { phase, shortcut: s.shortcut.clone(), message: s.message.clone(), pill_text: s.pill_text.clone() },
                s.generation,
                prev,
            )
        };
        crate::wlog!("phase → {phase:?}");
        if (phase == Phase::Recording) != (prev == Phase::Recording) {
            set_cancel_key(app, phase == Phase::Recording);
        }
        if prev == Phase::Recording && phase != Phase::Recording {
            if let Some(device) = self.lock().muted.take() {
                crate::macos::audio_volume::unmute_output(device);
            }
            if app.state::<SettingsStore>().read().sounds {
                play_sound(app, "Pop");
            }
        }
        match phase {
            Phase::Idle => pill::hide(app),
            _ => pill::show(app),
        }
        tray::sync(app, phase);
        let _ = app.emit(STATUS_EVENT, status);
        generation
    }
}

/// Grabs Esc globally only while recording. Dispatched to the main thread
/// without waiting, so it is safe to call from any thread.
fn set_cancel_key(app: &AppHandle, on: bool) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let gs = handle.global_shortcut();
        let esc = cancel_shortcut();
        let result = if on { gs.register(esc) } else { gs.unregister(esc) };
        if let Err(e) = result {
            crate::wlog!("Esc shortcut {}: {e}", if on { "register" } else { "unregister" });
        }
    });
}

fn play_sound(app: &AppHandle, name: &'static str) {
    let _ = app.run_on_main_thread(move || crate::macos::sound::play(name, 0.35));
}

/// Unmutes the speakers if a dictation muted them (used on quit).
pub fn restore_output(app: &AppHandle) {
    if let Some(device) = app.state::<Controller>().lock().muted.take() {
        crate::macos::audio_volume::unmute_output(device);
    }
}
