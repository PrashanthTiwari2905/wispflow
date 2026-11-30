//! Post-processing of each transcribed phrase before it is typed, fully local
//! and rule-based (no language model, microseconds per phrase):
//!
//! * **Smart formatting**: drops filler words ("um", "uh", "mm-hmm") and
//!   stutters ("I I think" → "I think"), and fixes capitalisation afterwards.
//! * **Voice commands**: "new line", "new paragraph", spoken punctuation
//!   ("comma", "period", "question mark", "em dash" …), and "scratch that" /
//!   "never mind", which removes what was just said.
//! * **Backtrack**: "at 2 actually 3" → "at 3" (when both sides are values:
//!   numbers, times, days, months).
//! * **Emails and web addresses**: "john at gmail dot com" → "john@gmail.com".
//! * **Dictionary**: "spoken => Written" replacements (plain words are only
//!   used to bias whisper's spelling, see `Settings::vocabulary_prompt`).
//! * **Snippets**: a spoken trigger phrase expands to saved text.
//!
//! Matching works on words with case and punctuation ignored, so "New line."
//! and "new line," both match.

use crate::settings::{Settings, Snippet};

/// What to do with a phrase.
#[derive(Debug, PartialEq, Eq)]
pub struct Processed {
    /// "scratch that" with nothing before it in this phrase: delete the previous phrase.
    pub undo_previous: bool,
    /// Text to type (may be empty).
    pub text: String,
}

const FILLERS: &[&str] = &["um", "umm", "uh", "uhh", "uhm", "er", "erm", "ah", "hmm", "hm", "mm", "mmm", "mhm", "mmhmm", "uhhuh", "shh", "shhh"];
/// Doubled words that are often correct ("I had had enough", "that that").
const LEGIT_DOUBLES: &[&str] = &["had", "that", "is", "do", "very", "so", "really", "no", "bye", "ha"];
const SCRATCH: &[&[&str]] = &[&["scratch", "that"], &["delete", "that"], &["undo", "that"], &["never", "mind"]];
const TLDS: &[&str] = &["com", "org", "net", "io", "ai", "co", "uk", "in", "dev", "app", "edu", "gov", "me", "us", "se", "de", "ca", "au", "info", "xyz"];
const VALUE_WORDS: &[&str] = &[
    "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "fifteen", "twenty", "thirty",
    "forty", "fifty", "hundred", "noon", "midnight", "today", "tomorrow", "tonight", "yesterday", "monday", "tuesday", "wednesday",
    "thursday", "friday", "saturday", "sunday", "january", "february", "march", "april", "may", "june", "july", "august",
    "september", "october", "november", "december", "am", "pm",
];
/// Spoken punctuation: (words, mark, only when it ends the phrase or a sentence follows).
/// "period" and "colon" are guarded so "the trial period ends" stays as it is.
const SPOKEN_PUNCT: &[(&[&str], &str, bool)] = &[
    (&["question", "mark"], "?", false),
    (&["exclamation", "point"], "!", false),
    (&["exclamation", "mark"], "!", false),
    (&["em", "dash"], "—", false),
    (&["emdash"], "—", false),
    (&["full", "stop"], ".", true),
    (&["semicolon"], ";", false),
    (&["comma"], ",", false),
    (&["period"], ".", true),
    (&["colon"], ":", true),
];

#[derive(Clone, Debug)]
enum Tok {
    Word(String),
    /// Literal text inserted by a command, dictionary entry or snippet (never re-processed).
    Literal(String),
    /// Spoken punctuation, attached to the previous word.
    Punct(&'static str),
    Newline(usize),
}

fn core(word: &str) -> String {
    word.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn phrase_cores(phrase: &str) -> Vec<String> {
    phrase.split_whitespace().map(core).filter(|c| !c.is_empty()).collect()
}

/// Trailing punctuation of a word, e.g. "line." → ".".
fn trailing_punct(word: &str) -> &str {
    let end = word.trim_end_matches(|c: char| !c.is_alphanumeric()).len();
    &word[end..]
}

fn is_terminal(p: &str) -> bool {
    p.contains(['.', '!', '?'])
}

fn capitalise(word: &mut String) {
    if let Some(i) = word.find(char::is_alphabetic) {
        let c = word[i..].chars().next().unwrap();
        if c.is_lowercase() {
            let upper: String = c.to_uppercase().collect();
            word.replace_range(i..i + c.len_utf8(), &upper);
        }
    }
}

fn strip_trailing_comma(word: &mut String) {
    while word.ends_with([',', ';', ':']) {
        word.pop();
    }
}

/// Index of the first token sequence matching `pattern` (word cores) at or after `from`.
fn find(tokens: &[Tok], pattern: &[String], from: usize) -> Option<usize> {
    if pattern.is_empty() || tokens.len() < pattern.len() {
        return None;
    }
    (from..=tokens.len() - pattern.len()).find(|&i| {
        pattern.iter().enumerate().all(|(k, p)| matches!(&tokens[i + k], Tok::Word(w) if core(w) == *p))
    })
}

/// Replaces every occurrence of `pattern` with `make(trailing punctuation of the match)`.
fn replace_all(tokens: &mut Vec<Tok>, pattern: &[String], make: impl Fn(&str) -> Vec<Tok>) {
    let mut from = 0;
    while let Some(i) = find(tokens, pattern, from) {
        let last = match &tokens[i + pattern.len() - 1] {
            Tok::Word(w) => trailing_punct(w).to_string(),
            _ => String::new(),
        };
        let repl = make(&last);
        let n = repl.len();
        tokens.splice(i..i + pattern.len(), repl);
        from = i + n.max(1);
    }
}

pub fn process(piece: &str, s: &Settings) -> Processed {
    process_after(piece, s, "")
}

/// Like `process`, for a phrase that follows `before`: if that text ended
/// mid-sentence, the phrase's first word isn't capitalised ("and so" + "gain
/// experience" stays "and so gain experience", not "and so Gain experience").
pub fn process_after(piece: &str, s: &Settings, before: &str) -> Processed {
    let open = sentence_open(before);
    let mut tokens: Vec<Tok> = piece.split_whitespace().map(|w| Tok::Word(w.to_string())).collect();
    let mut undo_previous = false;

    // 1. "scratch that": keep only what follows the last occurrence. If it opens
    //    the phrase, the previous phrase is deleted; otherwise only what was said
    //    before it in this phrase is dropped.
    if s.voice_commands {
        let (mut first, mut end) = (usize::MAX, 0);
        for pat in SCRATCH {
            let pat: Vec<String> = pat.iter().map(|w| w.to_string()).collect();
            let mut from = 0;
            while let Some(i) = find(&tokens, &pat, from) {
                first = first.min(i);
                end = end.max(i + pat.len());
                from = i + 1;
            }
        }
        if end > 0 {
            undo_previous = first == 0;
            tokens.drain(..end);
            if let Some(Tok::Word(w)) = tokens.first_mut() {
                capitalise(w);
            }
        }
    }

    // 2. Snippets and dictionary replacements (longest triggers first).
    let mut rules: Vec<(Vec<String>, String, bool)> = Vec::new();
    for Snippet { trigger, text } in &s.snippets {
        rules.push((phrase_cores(trigger), text.clone(), true));
    }
    for entry in &s.dictionary {
        if let Some((from, to)) = entry.split_once("=>") {
            rules.push((phrase_cores(from), to.trim().to_string(), false));
        }
    }
    rules.retain(|r| !r.0.is_empty() && !r.1.is_empty());
    rules.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
    for (pattern, text, snippet) in &rules {
        replace_all(&mut tokens, pattern, |punct| {
            // Snippets are inserted verbatim; dictionary words keep the sentence's punctuation.
            let mut t = text.replace("\\n", "\n");
            if !snippet {
                t.push_str(punct);
            }
            vec![Tok::Literal(t)]
        });
    }

    // 2b. Sound-alikes of plain dictionary entries ("Prakashi Warma" → "Prakash Varma").
    fuzzy_dictionary(&mut tokens, &s.dictionary);

    // 3. Line breaks and spoken punctuation.
    if s.voice_commands {
        let breaks: &[(&[&str], usize)] = &[
            (&["start", "a", "new", "paragraph"], 2),
            (&["new", "paragraph"], 2),
            (&["skip", "a", "line"], 2),
            (&["new", "line"], 1),
            (&["next", "line"], 1),
            (&["line", "break"], 1),
        ];
        for (pat, n) in breaks {
            let pat: Vec<String> = pat.iter().map(|w| w.to_string()).collect();
            replace_all(&mut tokens, &pat, |_| vec![Tok::Newline(*n)]);
        }
        for (pat, mark, guarded) in SPOKEN_PUNCT {
            let pat: Vec<String> = pat.iter().map(|w| w.to_string()).collect();
            let mut from = 0;
            while let Some(i) = find(&tokens, &pat, from) {
                let end = i + pat.len();
                let ends_phrase = match tokens.get(end) {
                    None | Some(Tok::Newline(_)) => true,
                    Some(Tok::Word(w)) => w.starts_with(char::is_uppercase),
                    _ => false,
                };
                if i == 0 || (*guarded && !ends_phrase) {
                    from = i + 1;
                    continue;
                }
                tokens.splice(i..end, [Tok::Punct(mark)]);
                from = i + 1;
            }
        }
        backtrack(&mut tokens);
    }
    join_addresses(&mut tokens);
    match_dictionary_emails(&mut tokens, &s.dictionary);

    // 4. Fillers and stutters.
    if s.smart_format {
        let mut out: Vec<Tok> = Vec::with_capacity(tokens.len());
        for tok in tokens {
            let Tok::Word(w) = &tok else {
                out.push(tok);
                continue;
            };
            let c = core(w);
            if FILLERS.contains(&c.as_str()) || c.chars().all(|ch| ch == 'm' || ch == 'h') && c.len() >= 2 {
                // Keep a sentence end the filler carried ("…right, um." → "…right.").
                let p = trailing_punct(w);
                if is_terminal(p) {
                    if let Some(Tok::Word(prev)) = out.last_mut() {
                        strip_trailing_comma(prev);
                        if !is_terminal(trailing_punct(prev)) {
                            prev.push_str(p);
                        }
                    }
                }
                continue;
            }
            if let Some(Tok::Word(prev)) = out.last() {
                let stutter = core(prev) == c && trailing_punct(prev).is_empty() && !LEGIT_DOUBLES.contains(&c.as_str());
                if stutter {
                    let keep_case = prev.chars().next().is_some_and(char::is_uppercase);
                    out.pop();
                    let mut w = w.clone();
                    if keep_case {
                        capitalise(&mut w);
                    }
                    out.push(Tok::Word(w));
                    continue;
                }
            }
            out.push(tok);
        }
        tokens = out;
    }

    Processed { undo_previous, text: render(tokens, open) }
}

fn is_value(word: &str) -> bool {
    let c = core(word);
    !c.is_empty() && (c.chars().any(|ch| ch.is_ascii_digit()) || VALUE_WORDS.contains(&c.as_str()))
}

/// "at 2 actually 3" → "at 3": a value immediately corrected by another value.
/// "I actually liked it" is left alone (neither side is a value).
fn backtrack(tokens: &mut Vec<Tok>) {
    let mut i = 1;
    while i + 1 < tokens.len() {
        let is_actually = matches!(&tokens[i], Tok::Word(w) if core(w) == "actually");
        let values = matches!((&tokens[i - 1], &tokens[i + 1]), (Tok::Word(a), Tok::Word(b)) if is_value(a) && is_value(b));
        if is_actually && values {
            tokens.drain(i - 1..=i); // drop the old value and "actually"
            i = i.saturating_sub(1).max(1);
        } else {
            i += 1;
        }
    }
}

fn tok_text(t: &Tok) -> Option<&str> {
    match t {
        Tok::Word(w) | Tok::Literal(w) => Some(w),
        _ => None,
    }
}

/// Edit distance between two strings (characters).
fn levenshtein(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for j in 0..b.len() {
            let cur = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != b[j])).min(row[j] + 1).min(cur + 1);
            prev = cur;
        }
    }
    row[b.len()]
}

/// Words said around an email address that aren't part of it ("at the rate", "dot").
const EMAIL_GLUE: &[&str] = &["at", "the", "rate", "dot"];

/// Replaces near-misses of plain dictionary entries with the entry itself.
/// Whisper often gets a name almost right ("Prakashi Warma" for "Prakash
/// Varma"); comparing letters without spaces, a run of words within ~20% edit
/// distance of an entry (same first letter) is taken to be that entry. Email
/// entries also match their spoken form ("prakash varma at the rate gmail
/// dot com"). Entries shorter than 6 letters are only used as hints, since short
/// words have too many look-alikes.
fn fuzzy_dictionary(tokens: &mut Vec<Tok>, dictionary: &[String]) {
    let mut entries: Vec<(&str, String, bool)> = dictionary
        .iter()
        .filter(|e| !e.contains("=>"))
        .map(|e| {
            let e = e.trim();
            let email = e.contains('@') && !e.contains(' ');
            (e, core(e), email)
        })
        .filter(|(_, key, _)| key.chars().count() >= 6)
        .collect();
    entries.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
    for (entry, key, email) in entries {
        let key_len = key.chars().count();
        let limit = (key_len / 5).max(1);
        let max_words = if email { 10 } else { entry.split_whitespace().count() + 2 };
        let first = key.chars().next();
        for _ in 0..4 {
            // Best (lowest distance, then longest) window of plain words.
            let mut best: Option<(usize, usize, usize)> = None; // (distance, start, len)
            for start in 0..tokens.len() {
                let mut joined = String::new();
                for len in 1..=max_words.min(tokens.len() - start) {
                    let Tok::Word(w) = &tokens[start + len - 1] else { break };
                    let c = core(w);
                    if !(email && len > 1 && EMAIL_GLUE.contains(&c.as_str())) {
                        joined.push_str(&c);
                    }
                    let n = joined.chars().count();
                    if n > key_len + key_len * 3 / 10 {
                        break;
                    }
                    if n + key_len * 3 / 10 < key_len || joined.chars().next() != first {
                        continue;
                    }
                    let d = levenshtein(&joined, &key);
                    if d <= limit && best.map_or(true, |(bd, _, bl)| d < bd || (d == bd && len > bl)) {
                        best = Some((d, start, len));
                    }
                }
            }
            let Some((_, start, len)) = best else { break };
            let punct = match &tokens[start + len - 1] {
                Tok::Word(w) => trailing_punct(w).to_string(),
                _ => String::new(),
            };
            tokens.splice(start..start + len, [Tok::Literal(format!("{entry}{punct}"))]);
        }
    }
}

/// Mail providers whisper glues onto the user name ("johnatgmail.com").
/// Only these are split, so ordinary domains like "basecamp.com" are left alone.
const MAIL_PROVIDERS: &[&str] = &["googlemail", "gmail", "yahoo", "outlook", "hotmail", "icloud", "protonmail", "proton", "aol", "zoho", "yandex", "gmx"];

/// The spoken "@" glued onto a word: "at", "at the rate", "the rate".
const AT_GLUE: &[&str] = &["attherate", "therate", "at"];

/// Repairs an address whisper glued together:
/// "johnatgmail.com" / "johngmail.com" → "john@gmail.com" (a literal), and
/// "therategmail.com" / "therate@gmail.com" → "gmail.com" (a plain word, so a
/// preceding "john at" still joins with it).
fn split_fused_email(word: &str) -> Option<Tok> {
    let punct = trailing_punct(word);
    let lower = word[..word.len() - punct.len()].to_lowercase();
    if let Some((local, domain)) = lower.split_once('@') {
        let glue = AT_GLUE.contains(&local) || local == "rate";
        return glue.then(|| Tok::Word(format!("{domain}{punct}")));
    }
    let (head, tld) = lower.rsplit_once('.')?;
    if !TLDS.contains(&tld) || head.contains('.') {
        return None;
    }
    let provider = MAIL_PROVIDERS.iter().find(|p| head.ends_with(*p) && head.len() > p.len())?;
    let mut user = &head[..head.len() - provider.len()];
    for glue in AT_GLUE {
        if let Some(u) = user.strip_suffix(glue) {
            // Don't eat a real name ending in "at" ("pat") down to almost nothing.
            if u.is_empty() || u.len() >= 3 {
                user = u;
                break;
            }
        }
    }
    if user.is_empty() {
        return Some(Tok::Word(format!("{provider}.{tld}{punct}")));
    }
    let valid = user.len() >= 2 && user.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    valid.then(|| Tok::Literal(format!("{user}@{provider}.{tld}{punct}")))
}

/// An address that is a near-miss of one in the dictionary (same domain, user
/// name within ~20% edit distance) becomes the dictionary's address:
/// "prakas@gmail.com" → "prakash@gmail.com".
fn match_dictionary_emails(tokens: &mut [Tok], dictionary: &[String]) {
    let known: Vec<&str> = dictionary.iter().map(|e| e.trim()).filter(|e| e.contains('@') && !e.contains([' ', '='])).collect();
    if known.is_empty() {
        return;
    }
    for tok in tokens.iter_mut() {
        let Tok::Literal(text) = tok else { continue };
        let punct = trailing_punct(text).to_string();
        let addr = text[..text.len() - punct.len()].to_lowercase();
        let Some((user, domain)) = addr.split_once('@') else { continue };
        let best = known
            .iter()
            .filter_map(|k| {
                let (ku, kd) = k.split_once('@')?;
                let (ku, kd) = (ku.to_lowercase(), kd.to_lowercase());
                let d = levenshtein(user, &ku);
                (kd == domain && d <= (ku.len() / 5).max(1)).then_some((d, *k))
            })
            .min_by_key(|(d, _)| *d);
        if let Some((_, k)) = best {
            *text = format!("{k}{punct}");
        }
    }
}

/// "gmail dot com" → "gmail.com"; "john at gmail.com" → "john@gmail.com".
fn join_addresses(tokens: &mut Vec<Tok>) {
    // "x dot com" (and chains like "co dot uk").
    let mut i = 1;
    while i + 1 < tokens.len() {
        let dot = matches!(&tokens[i], Tok::Word(w) if core(w) == "dot");
        let tld = tokens.get(i + 1).and_then(tok_text).map(core).filter(|c| TLDS.contains(&c.as_str()));
        let prev = tok_text(&tokens[i - 1]).map(|p| p.trim_end_matches(|c: char| !c.is_alphanumeric()).to_lowercase());
        match (dot, tld, prev) {
            (true, Some(tld), Some(prev)) if !prev.is_empty() => {
                let punct = tok_text(&tokens[i + 1]).map(trailing_punct).unwrap_or("").to_string();
                tokens.splice(i - 1..i + 2, [Tok::Literal(format!("{prev}.{tld}{punct}"))]);
            }
            _ => i += 1,
        }
    }
    // "john at the rate gmail.com" (Indian English for "@") → "john at gmail.com"
    let mut i = 0;
    while i + 3 < tokens.len() {
        let said = (0..3).all(|k| matches!(&tokens[i + k], Tok::Word(w) if core(w) == ["at", "the", "rate"][k]));
        let domain = tok_text(&tokens[i + 3]).is_some_and(|d| d.trim_end_matches(['.', ',', '!', '?']).contains('.'));
        if said && domain {
            tokens.drain(i + 1..i + 3);
        }
        i += 1;
    }
    // "johnatgmail.com"
    for tok in tokens.iter_mut() {
        if let Tok::Word(w) = tok {
            if let Some(fixed) = split_fused_email(w) {
                *tok = fixed;
            }
        }
    }
    // "john at gmail.com"
    let mut i = 1;
    while i + 1 < tokens.len() {
        let at = matches!(&tokens[i], Tok::Word(w) if core(w) == "at");
        let domain = tok_text(&tokens[i + 1]).filter(|d| {
            let d = d.trim_end_matches(['.', ',', '!', '?']);
            d.contains('.') && d.chars().all(|c| c.is_alphanumeric() || c == '.' || c == '-') && TLDS.iter().any(|t| d.to_lowercase().ends_with(&format!(".{t}")))
        });
        let user = tok_text(&tokens[i - 1]).filter(|u| u.chars().all(|c| c.is_alphanumeric() || c == '.' || c == '_'));
        match (at, domain, user) {
            (true, Some(d), Some(u)) => {
                let email = format!("{}@{}", u.to_lowercase(), d.to_lowercase());
                tokens.splice(i - 1..i + 2, [Tok::Literal(email)]);
            }
            _ => i += 1,
        }
    }
}

/// Joins tokens: spaces between words, none around line breaks, a capital
/// letter at the start and after each line break or sentence end.
/// Whether text so far stops in the middle of a sentence.
fn sentence_open(before: &str) -> bool {
    let t = before.trim_end_matches(' ');
    !t.is_empty() && !t.ends_with(['.', '!', '?', '\n', ':'])
}

fn render(tokens: Vec<Tok>, continues: bool) -> String {
    let mut out = String::new();
    // Mid-sentence: keep whisper's own casing for the first word (names stay capitalised).
    let mut cap_next = !continues;
    let mut after_newline = true;
    for tok in tokens {
        match tok {
            Tok::Punct(mark) => {
                // Replaces punctuation whisper may already have put there ("Hello, comma").
                while out.ends_with([' ', ',', '.', ';', ':', '!', '?']) {
                    out.pop();
                }
                if out.is_empty() || out.ends_with('\n') {
                    continue;
                }
                out.push_str(mark);
                cap_next = is_terminal(mark);
                // An em dash joins words: "this—that".
                after_newline = mark == "—";
            }
            Tok::Newline(n) => {
                // "Hello, new line" → "Hello" + "\n"
                while out.ends_with([' ', ',', ';', ':']) {
                    out.pop();
                }
                out.push_str(&"\n".repeat(n));
                cap_next = true;
                after_newline = true;
            }
            tok @ (Tok::Word(_) | Tok::Literal(_)) => {
                let literal = matches!(tok, Tok::Literal(_));
                let (Tok::Word(mut w) | Tok::Literal(mut w)) = tok else { unreachable!() };
                if after_newline && w.chars().all(|c| !c.is_alphanumeric()) {
                    continue; // stray punctuation left by a command ("new line." → ".")
                }
                if cap_next && !literal {
                    capitalise(&mut w); // snippets / dictionary text is typed exactly as saved
                }
                if !out.is_empty() && !after_newline {
                    out.push(' ');
                }
                cap_next = is_terminal(trailing_punct(&w)) || w.ends_with('\n');
                after_newline = w.ends_with('\n');
                out.push_str(&w);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        let mut s = Settings::default();
        s.dictionary = vec!["Wispflow".into(), "wisp flow => Wispflow".into(), "kubernetes => Kubernetes".into()];
        s.snippets = vec![Snippet { trigger: "my email".into(), text: "me@example.com".into() }];
        s
    }

    fn p(text: &str) -> String {
        process(text, &settings()).text
    }

    #[test]
    fn fillers_and_stutters() {
        assert_eq!(p("Um, I think we should, uh, ship it."), "I think we should, ship it.");
        assert_eq!(p("So I I think the the plan works."), "So I think the plan works.");
        assert_eq!(p("Mm-hmm"), "");
        assert_eq!(p("It's done, um."), "It's done.");
        assert_eq!(p("I had had enough."), "I had had enough.");
    }

    #[test]
    fn commands() {
        assert_eq!(p("Dear Sam, new paragraph. Thanks for the notes."), "Dear Sam\n\nThanks for the notes.");
        assert_eq!(p("First item. New line. Second item."), "First item.\nSecond item.");
        let r = process("Scratch that.", &settings());
        assert!(r.undo_previous);
        assert_eq!(r.text, "");
        let r = process("Meet at five, scratch that, meet at six.", &settings());
        assert!(!r.undo_previous);
        assert_eq!(r.text, "Meet at six.");
        let r = process("Delete that. Let's meet tomorrow.", &settings());
        assert!(r.undo_previous);
        assert_eq!(r.text, "Let's meet tomorrow.");
    }

    #[test]
    fn spoken_punctuation_and_backtrack() {
        assert_eq!(p("Hello comma how are you question mark"), "Hello, how are you?");
        assert_eq!(p("Wait, exclamation point. That works period"), "Wait! That works.");
        assert_eq!(p("The trial period ends Friday."), "The trial period ends Friday.");
        assert_eq!(p("It was great em dash really great."), "It was great—really great.");
        assert_eq!(p("Let's do coffee at 2 actually 3."), "Let's do coffee at 3.");
        assert_eq!(p("See you Tuesday, actually Wednesday."), "See you Wednesday.");
        assert_eq!(p("I actually enjoyed the movie."), "I actually enjoyed the movie.");
        assert_eq!(p("Hi there. Next line. Bye."), "Hi there.\nBye.");
        let r = process("Never mind.", &settings());
        assert!(r.undo_previous);
    }

    #[test]
    fn emails_and_urls() {
        assert_eq!(p("Email john at gmail dot com today."), "Email john@gmail.com today.");
        assert_eq!(p("Write to Sara at example.com."), "Write to sara@example.com.");
        assert_eq!(p("Go to google dot com."), "Go to google.com.");
        assert_eq!(p("Meet me at five."), "Meet me at five.");
        // Whisper often glues the address together.
        assert_eq!(p("The address is Prakashatgmail.com."), "The address is prakash@gmail.com.");
        assert_eq!(p("The address is Prakashgmail.com"), "The address is prakash@gmail.com");
        assert_eq!(p("Prakash at gmail.com."), "prakash@gmail.com.");
        assert_eq!(p("Try basecamp.com or gmail.com today."), "Try basecamp.com or gmail.com today.");
    }

    #[test]
    fn dictionary_sound_alikes() {
        let mut s = settings();
        s.dictionary = vec!["Prakash Varma".into(), "prakashvarma@gmail.com".into(), "Wispflow".into()];
        let p = |t: &str| process(t, &s).text;
        // The kind of near-misses whisper produced in a hands-on test.
        assert_eq!(
            p("I am Prakashi Warma and my Gmail is Prakashi Warma at the rate gmail.com."),
            "I am Prakash Varma and my Gmail is prakashvarma@gmail.com."
        );
        assert_eq!(p("My name is Prakas Varma."), "My name is Prakash Varma.");
        assert_eq!(p("Email prakash varma at gmail dot com"), "Email prakashvarma@gmail.com");
        // And on the next try.
        s.dictionary = vec!["prakash@gmail.com".into(), "Prakash Varma".into()];
        let p = |t: &str| process(t, &s).text;
        assert_eq!(
            p("Hi, I am Prakash Jarma and my Gmail is Prakas at therategmail.com."),
            "Hi, I am Prakash Varma and my Gmail is prakash@gmail.com."
        );
        assert_eq!(p("Mail Prakas at therate@gmail.com"), "Mail prakash@gmail.com");
        assert_eq!(p("Mail someone at gmail.com"), "Mail someone@gmail.com");
        // Ordinary words stay put.
        assert_eq!(p("I went with flow and a pressing worry."), "I went with flow and a pressing worry.");
        assert_eq!(p("The present time is fine."), "The present time is fine.");
    }

    #[test]
    fn continuing_phrase_keeps_lowercase() {
        let s = settings();
        assert_eq!(process_after("gain an experience.", &s, "And so").text, "gain an experience.");
        assert_eq!(process_after("Prashanth joined.", &s, "And so").text, "Prashanth joined.");
        assert_eq!(process_after("gain an experience.", &s, "Done.").text, "Gain an experience.");
    }

    #[test]
    fn at_the_rate_means_at_sign() {
        assert_eq!(p("Write to sara at the rate example.com."), "Write to sara@example.com.");
        assert_eq!(p("Interest at the rate of five percent."), "Interest at the rate of five percent.");
    }

    #[test]
    fn dictionary_and_snippets() {
        assert_eq!(p("I use wisp flow every day."), "I use Wispflow every day.");
        assert_eq!(p("We deploy on kubernetes."), "We deploy on Kubernetes.");
        assert_eq!(p("Send it to my email."), "Send it to me@example.com");
        assert_eq!(p("My email"), "me@example.com");
    }

    #[test]
    fn options_off_leave_text_alone() {
        let mut s = Settings::default();
        s.smart_format = false;
        s.voice_commands = false;
        assert_eq!(process("Um, new line, scratch that.", &s).text, "Um, new line, scratch that.");
    }
}
