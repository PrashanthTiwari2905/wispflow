//! Writing styles per kind of app (like Wispr Flow's Styles), rule-based so
//! they add no delay:
//!
//! * **Formal**: the text as transcribed (capitals and full punctuation).
//! * **Casual**: no full stop at the very end ("see you then").
//! * **Very casual**: also lowercase sentence starts ("see you then? cool").
//!
//! With live typing a dictation arrives phrase by phrase, so a phrase's final
//! full stop is held back; if the next phrase starts a new sentence, the stop
//! is typed in front of it, so sentences never run together.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Style {
    #[default]
    Formal,
    Casual,
    VeryCasual,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Styles {
    pub personal: Style,
    pub work: Style,
    pub email: Style,
    pub other: Style,
}

impl Default for Styles {
    fn default() -> Self {
        Self { personal: Style::Casual, work: Style::Formal, email: Style::Formal, other: Style::Formal }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Personal,
    Work,
    Email,
    Other,
}

const PERSONAL: &[&str] = &[
    "com.apple.MobileSMS", "net.whatsapp.WhatsApp", "desktop.WhatsApp", "ru.keepcoder.Telegram", "org.telegram.desktop",
    "org.whispersystems.signal-desktop", "com.facebook.archon", "com.hnc.Discord", "com.viber.osx", "jp.naver.line.mac",
];
const WORK: &[&str] = &[
    "com.tinyspeck.slackmacgap", "com.microsoft.teams", "com.microsoft.teams2", "us.zoom.xos", "com.google.Chat",
    "com.webex.meetingmanager", "com.mattermost.desktop", "im.riot.app",
];
const EMAIL: &[&str] = &[
    "com.apple.mail", "com.microsoft.Outlook", "com.readdle.smartemail-Mac", "it.bloop.airmail2", "com.superhuman.electron",
    "com.mimestream.Mimestream", "com.canarymail.mac", "org.mozilla.thunderbird",
];

pub fn category(bundle_id: &str) -> Category {
    if PERSONAL.contains(&bundle_id) {
        Category::Personal
    } else if WORK.contains(&bundle_id) {
        Category::Work
    } else if EMAIL.contains(&bundle_id) {
        Category::Email
    } else {
        Category::Other
    }
}

impl Styles {
    pub fn for_app(&self, bundle_id: &str) -> Style {
        match category(bundle_id) {
            Category::Personal => self.personal,
            Category::Work => self.work,
            Category::Email => self.email,
            Category::Other => self.other,
        }
    }
}

/// A phrase restyled for typing.
#[derive(Debug, PartialEq, Eq)]
pub struct Styled {
    pub text: String,
    /// Type "." before this phrase: it starts a new sentence and the previous
    /// phrase's full stop was held back.
    pub period_before: bool,
    /// This phrase's final full stop was held back.
    pub held_period: bool,
}

/// Restyles one phrase. `held` = the previous phrase's full stop was held back.
/// `keep_caps`: words that keep their capitals in very casual mode (dictionary names).
pub fn apply(text: &str, style: Style, held: bool, keep_caps: &[String]) -> Styled {
    if style == Style::Formal || text.trim().is_empty() {
        return Styled { text: text.to_string(), period_before: false, held_period: false };
    }
    let starts_sentence = text.trim_start().chars().next().is_some_and(char::is_uppercase);
    let mut out = if style == Style::VeryCasual { lowercase_sentence_starts(text, keep_caps) } else { text.to_string() };
    let held_period = out.ends_with('.') && !out.ends_with("..");
    if held_period {
        out.pop();
    }
    Styled { text: out, period_before: held && starts_sentence, held_period }
}

fn lowercase_sentence_starts(text: &str, keep_caps: &[String]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at_start = true;
    for (i, word) in text.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        if at_start && !keep_word(word, keep_caps) {
            let mut chars = word.chars();
            if let Some(first) = chars.next() {
                out.extend(first.to_lowercase());
                out.push_str(chars.as_str());
            }
        } else {
            out.push_str(word);
        }
        if !word.is_empty() {
            at_start = word.ends_with(['.', '!', '?']) || word.ends_with('\n');
        }
    }
    out
}

/// "I", "I'm", acronyms ("API"), anything with digits or "@", and dictionary names keep their capitals.
fn keep_word(word: &str, keep_caps: &[String]) -> bool {
    let core: String = word.chars().filter(|c| c.is_alphanumeric() || *c == '\'').collect();
    if core.is_empty() {
        return true;
    }
    let letters: Vec<char> = core.chars().filter(|c| c.is_alphabetic()).collect();
    core == "I"
        || core.starts_with("I'")
        || (letters.len() > 1 && letters.iter().all(|c| c.is_uppercase()))
        || word.contains(|c: char| c.is_ascii_digit() || c == '@')
        || keep_caps.iter().any(|k| k.split_whitespace().any(|w| w.trim_matches(|c: char| !c.is_alphanumeric()) == core))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles() {
        let t = "Hey, are you free for lunch tomorrow? Let's do 12 if that works for you.";
        assert_eq!(apply(t, Style::Formal, false, &[]).text, t);
        assert_eq!(apply(t, Style::Casual, false, &[]).text, "Hey, are you free for lunch tomorrow? Let's do 12 if that works for you");
        assert_eq!(
            apply(t, Style::VeryCasual, false, &[]).text,
            "hey, are you free for lunch tomorrow? let's do 12 if that works for you"
        );
        let names = vec!["Prakash Varma".to_string()];
        assert_eq!(apply("Prakash said OK. I agree.", Style::VeryCasual, false, &names).text, "Prakash said OK. I agree");
    }

    #[test]
    fn held_full_stop_returns_between_sentences() {
        let a = apply("I'm free tomorrow.", Style::Casual, false, &[]);
        assert!(a.held_period && !a.period_before);
        let b = apply("Let's do 12.", Style::Casual, a.held_period, &[]);
        assert!(b.period_before, "new sentence: the held stop is typed first");
        let c = apply("and after that", Style::Casual, false, &[]);
        assert!(!c.period_before && !c.held_period);
    }

    #[test]
    fn categories() {
        assert_eq!(category("com.tinyspeck.slackmacgap"), Category::Work);
        assert_eq!(category("com.apple.MobileSMS"), Category::Personal);
        assert_eq!(category("com.apple.mail"), Category::Email);
        assert_eq!(category("com.google.Chrome"), Category::Other);
    }
}
