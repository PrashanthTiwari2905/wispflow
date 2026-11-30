//! User settings, persisted as JSON in the SQLite `settings` table.

use std::sync::{RwLock, RwLockReadGuard};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InsertMethod {
    /// Put text on the clipboard and send ⌘V (works almost everywhere).
    Paste,
    /// Accessibility `AXSelectedText` (no clipboard use; not every app supports it).
    Accessibility,
    /// Only copy to the clipboard; the user pastes manually.
    Clipboard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Trigger {
    /// Press once to start, press again to stop.
    Toggle,
    /// Hold the shortcut while speaking; release to stop.
    Hold,
}

/// A spoken trigger phrase that expands to saved text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snippet {
    pub trigger: String,
    pub text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Global shortcut in Tauri syntax, e.g. "Alt+Space".
    pub shortcut: String,
    pub trigger: Trigger,
    /// Type each phrase into the app as soon as you pause, instead of all at the end.
    pub live_typing: bool,
    pub insert_method: InsertMethod,
    /// Put the previous clipboard contents back after pasting.
    pub restore_clipboard: bool,
    pub notifications: bool,
    pub keep_history: bool,
    /// Hard cap per dictation; bounds memory (16 kHz mono f32 = 3.75 MB/min).
    pub max_recording_secs: u32,
    /// Remove filler words ("um", "uh") and stutters.
    pub smart_format: bool,
    /// "new line", "new paragraph", "scratch that".
    pub voice_commands: bool,
    /// Words whisper should spell your way ("Wispflow"), or "spoken => Written" replacements.
    pub dictionary: Vec<String>,
    pub snippets: Vec<Snippet>,
    /// Microphone by name; None follows the system default.
    pub input_device: Option<String>,
    /// Soft sounds when recording starts and stops.
    pub sounds: bool,
    /// Mute the speakers while dictating if something is playing.
    pub mute_media: bool,
    /// Speech model file in the models folder (see `transcriber::MODELS`).
    pub model: String,
    /// Languages you speak (ISO codes, e.g. "en", "hi"). One: always used.
    /// Several: detected once per dictation among these. Empty: any language.
    /// English-only models always use English.
    pub languages: Vec<String>,
    /// Writing style per kind of app (Personal / Work / Email / Other).
    pub styles: crate::style::Styles,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            shortcut: "Alt+Space".into(),
            trigger: Trigger::Toggle,
            live_typing: true,
            insert_method: InsertMethod::Paste,
            restore_clipboard: true,
            notifications: true,
            keep_history: true,
            max_recording_secs: 300,
            smart_format: true,
            voice_commands: true,
            dictionary: Vec::new(),
            snippets: Vec::new(),
            input_device: None,
            sounds: true,
            mute_media: true,
            model: crate::transcriber::MODEL_FILE.into(),
            languages: vec!["en".into()],
            styles: crate::style::Styles::default(),
        }
    }
}

impl Settings {
    pub fn sanitized(mut self) -> Self {
        self.max_recording_secs = self.max_recording_secs.clamp(10, 600);
        self.shortcut = self.shortcut.trim().to_string();
        self.input_device = self.input_device.filter(|d| !d.trim().is_empty());
        let mut seen = std::collections::HashSet::new();
        self.dictionary = self
            .dictionary
            .iter()
            .map(|w| w.trim().to_string())
            .filter(|w| !w.is_empty() && seen.insert(w.to_lowercase()))
            .take(200)
            .collect();
        self.snippets.retain(|s| !s.trigger.trim().is_empty() && !s.text.is_empty());
        self.snippets.truncate(100);
        if !crate::transcriber::MODELS.iter().any(|m| m.file == self.model) {
            self.model = crate::transcriber::MODEL_FILE.into();
        }
        let mut seen = std::collections::HashSet::new();
        self.languages.retain(|l| whisper_rs::get_lang_id(l).is_some() && seen.insert(l.clone()));
        self.languages.truncate(10);
        self
    }

    /// Dictionary words for whisper's prompt, which biases it towards these
    /// spellings (names, jargon). For "spoken => Written" entries the written
    /// form is used. Capped so the prompt stays short (longer prompts cost time).
    pub fn vocabulary_prompt(&self) -> String {
        let mut out = String::new();
        for entry in &self.dictionary {
            let word = entry.split_once("=>").map_or(entry.as_str(), |(_, to)| to).trim();
            if word.is_empty() || out.len() + word.len() > 160 {
                continue;
            }
            if !out.is_empty() {
                out.push_str(", ");
            }
            out.push_str(word);
        }
        out
    }
}

pub struct SettingsStore(RwLock<Settings>);

impl SettingsStore {
    pub fn new(s: Settings) -> Self {
        Self(RwLock::new(s))
    }
    pub fn get(&self) -> Settings {
        self.read().clone()
    }
    pub fn read(&self) -> RwLockReadGuard<'_, Settings> {
        self.0.read().unwrap_or_else(|p| p.into_inner())
    }
    pub fn set(&self, s: Settings) {
        *self.0.write().unwrap_or_else(|p| p.into_inner()) = s;
    }
}

/// "Alt+Shift+Space" → "⌥ ⇧ Space"
pub fn pretty_shortcut(s: &str) -> String {
    if is_fn(s) {
        return "fn (hold)".into();
    }
    s.split('+')
        .map(|t| match t.trim().to_ascii_lowercase().as_str() {
            "alt" | "option" => "⌥".to_string(),
            "shift" => "⇧".to_string(),
            "ctrl" | "control" => "⌃".to_string(),
            "cmd" | "command" | "super" | "meta" | "cmdorctrl" | "commandorcontrol" => "⌘".to_string(),
            other => {
                let t = t.trim();
                if other.len() == 1 { t.to_ascii_uppercase() } else { t.to_string() }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The special "Fn" shortcut (hold Fn to talk), handled by `macos::fnkey`.
pub fn is_fn(spec: &str) -> bool {
    spec.trim().eq_ignore_ascii_case("fn")
}
