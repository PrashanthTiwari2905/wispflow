# Wispflow

A lightweight macOS voice-dictation app, inspired by Wispr Flow. Press a global shortcut, speak, press it again, and the text is typed into whichever app you're using. Speech recognition runs **entirely on your Mac** with [whisper.cpp](https://github.com/ggml-org/whisper.cpp); no audio leaves the machine and none is written to disk.

Built with **Tauri v2 + Rust** (backend, native macOS integration) and **React + TypeScript + Vite** (UI). It targets older Intel Macs with limited RAM.

> **Status:** dictation, live typing and captions work by hand on the target Mac. Steps 10–12 bring it close to Wispr Flow: hold **fn** to talk, start and stop sounds, auto-mute, paste last transcript (⌃⌘V), backtrack, spoken punctuation, emails and URLs, mic selection, instant mic start, a hallucination guard, smart formatting, dictionary, snippets, hands-free mode, Esc to cancel and usage stats. Phrases are also typed sooner because the live caption is reused. All 26 automated tests pass; steps 10–15 are still waiting for a hands-on test. See [Progress](#progress).

## How it works

1. Click where you want the text (a document, an email, a chat box), then press **⌥ Space** (Option+Space). You can change it in Settings.
2. A small floating pill appears at the bottom of the screen. Its dot is grey while the microphone starts, then turns red: start speaking.
3. Speak normally. A **live caption** above the pill shows your words as you say them, updating about once a second. With **live typing** (the default), each phrase is typed into your app about a second after you pause, while you keep talking.
4. Press **⌥ Space** again to stop. The last phrase is typed, the pill shows ✓, and a notification appears (you can turn notifications off).
5. Wispflow returns to idle.

Like Wispr Flow, you can choose **fn** as the shortcut in Settings: hold fn while you speak, let go to finish, or tap it to go hands-free. A soft sound plays when recording starts and stops, and music that's playing is muted while you dictate.

Press **Esc** while recording to cancel. **⌃⌘V** pastes your last transcript again. While dictating you can say punctuation (**"comma"**, **"period"**, **"question mark"**, **"em dash"**, **"new line"**, **"new paragraph"**), correct yourself (**"at 2 actually 3"** → "at 3"), or say **"scratch that"** / **"never mind"** to delete the phrase you just said. Filler words such as "um" and "uh" are removed automatically, and "john at gmail dot com" is typed as john@gmail.com.

Prefer push-to-talk? Choose **Hold to talk** in Settings: hold the shortcut while you speak and let go to stop. A quick tap instead switches to **hands-free**: recording continues until you tap again. Prefer everything inserted at once? Choose **All at once when I stop**.

Wispflow lives in the menu bar and has no Dock icon. Closing its window doesn't quit it; use **Quit Wispflow** in the menu-bar menu.

## Features

| Area | What you get |
|---|---|
| **Dictation** | Global shortcut (press/press or hold-to-talk), floating pill (mic-ready dot, level meter, timer, result), menu-bar Start/Stop |
| **Live typing** | Phrases are typed into your app as you pause, using voice-activity detection, with earlier text as context for the next phrase |
| **Live captions** | While you speak, the phrase in progress is re-transcribed about once a second and shown above the pill: provisional words bright, already-typed text dimmed |
| **Smart formatting** | Removes fillers ("um", "uh", "mm-hmm") and stutters ("I I think"), then fixes capitalisation. Rule-based and local; takes microseconds |
| **Voice commands** | "new line" / "next line", "new paragraph", and "scratch that" / "never mind", which removes the last phrase from your app with backspaces |
| **Spoken punctuation** | "comma", "period" / "full stop", "question mark", "exclamation point", "colon", "semicolon", "em dash". "Period" and "colon" only count at the end of a phrase or before a new sentence, so "the trial period ends" is left alone |
| **Backtrack** | "Let's meet at 2 actually 3" → "Let's meet at 3" when both sides are values (numbers, times, days, months); "I actually liked it" is left alone |
| **Emails and URLs** | "john at gmail dot com" → john@gmail.com, "google dot com" → google.com |
| **Hold fn to talk** | Wispr Flow's signature shortcut, read from a listen-only Core Graphics event tap (needs Input Monitoring). Fn+arrow or Fn+F-key discards a recording fn just started |
| **Sounds and auto-mute** | Soft system sounds on start and stop. Speakers are muted only if something is playing, and unmuted afterwards (also on quit) |
| **Paste last transcript** | ⌃⌘V or the menu-bar item types the latest transcription again |
| **Microphone choice** | Pick any connected mic in Settings; falls back to the default if it's unplugged |
| **Dictionary** | Names and jargon are passed to Whisper as spelling hints; `misheard => Correct` lines fix words that are always misheard |
| **Snippets** | Say a trigger phrase ("my email") to type saved text |
| **Hallucination guard** | Discards words Whisper invents from background noise ("Mm-hmm", "Thank you."), using its own token confidence |
| **Fast start, honest cue** | The microphone stream is kept ready (paused) between dictations. It restarts in about 37 ms if you dictated in the last ~8 s; after a longer gap macOS has powered the mic down and it takes about 0.65 s. The start sound plays only once the mic is actually hearing you, so your first word isn't lost |
| **Hands-free and cancel** | In hold mode, a quick tap locks recording on. Esc cancels |
| **Usage stats** | Words dictated (total and today), speaking speed, and time saved compared with typing at 40 WPM |
| **Text insertion** | Paste via clipboard + ⌘V, with your clipboard restored afterwards. Alternatives: Accessibility insertion, or copy only |
| **History** | Searchable list with time, target app, audio length and transcription time. Copy, delete, clear all |
| **Performance** | CPU (whole Mac and Wispflow), memory, swap, GPU (best-effort), model load time, speed of the last dictation |
| **Settings** | Shortcut and press/hold behaviour, live vs all-at-once typing, insertion method, clipboard restore, notifications, maximum recording length, history on/off, model reload and delete |

## Progress

| Step | Feature | Status |
|---|---|---|
| 1 | App shell: menu-bar icon, global shortcut, floating pill, state machine, hide-on-close | ✅ Tested on the target Mac (fix for the Start button awaiting re-test) |
| 2 | Microphone capture (CoreAudio via cpal), lock-free ring buffer, resampling to 16 kHz | ✅ Tested by hand: records from the built-in mic (44.1 kHz stereo → 16 kHz mono) |
| 3 | Whisper worker thread (whisper.cpp, CPU, Base English Q5_1) | 🧪 Tested with real speech (see [Measured performance](#measured-performance)) |
| 4 | Text insertion (clipboard + ⌘V via Core Graphics, Accessibility option), notifications | ✅ Tested by hand: pasted into Antigravity IDE |
| 7 | Live typing (pause detection, phrase-by-phrase insertion), hold-to-talk, volume normalisation, mic-ready indicator | 🧪 Pipeline tested with synthetic speech. First hands-on try heard only one word because the Mac's input volume was 29% |
| 8 | Microphone volume check and one-click raise (Home tab), "Mic too quiet" warning, leading-silence trimming | ✅ Tested by hand: volume raised from 29% to 80%, phrases typed live |
| 9 | Live captions while speaking; more sensitive pause detection for quiet built-in mics | 🔨 Implemented, awaiting a hands-on test |
| 5 | SQLite history and settings, configurable shortcut, clear history, delete model | 🧪 Database and shortcut parsing tested; UI awaiting a hands-on test |
| 6 | Performance dashboard: CPU and RAM via Mach/libproc, GPU via IOKit/Metal | 🧪 All sources return real data on the target Mac |
| 11 | Wispr Flow parity: hold fn to talk, sounds, auto-mute, paste last (⌃⌘V), backtrack, spoken punctuation, emails and URLs, mic selection, speculative captions with reuse | 🔨 Implemented; 18 automated tests pass. Awaiting a hands-on test |
| 19 | Public release: source on GitHub, website on GitHub Pages (`.github/workflows/pages.yml`, rebuilt on every change to `landing/`), and a universal Intel + Apple silicon `Wispflow.dmg` built by GitHub Actions on every version tag (`.github/workflows/release.yml`) with portable CPU flags for whisper.cpp (`src-tauri/cmake/portable.cmake`; local builds stay tuned to this Mac). Ad-hoc signed. `npm run landing` opens the website locally, and `npm run tauri dev` opens it first, then the app. Personal names and addresses in tests replaced by a made-up person | 🔨 Implemented; 26 automated tests pass. First cloud build pending |
| 18 | Visual redesign, away from the generic "AI template" look. App: native macOS utility style: hidden title bar with real sidebar vibrancy (`titleBarStyle: Overlay`, `windowEffects: sidebar`), system font only, neutral greys, controls follow the macOS accent colour, red only while recording, System Settings-style grouped rows with switches, no greeting or stat cards. Logo (dark tile, four voice bars) in the sidebar, on the landing page and as a new app icon (centred, macOS icon grid). Landing page rewritten: keycap headline, Mail demo with the real HUD, "you say → Wispflow types" examples, spec sheet, honest install FAQ | 🔨 Implemented; type-checks, config validates, landing checked in Chrome at desktop and phone widths. Awaiting a hands-on look at the app |
| 17 | Zero-step setup: on first launch the model downloads in the background ("Setting up Wispflow" with progress and time left on Home, retries while offline, resumes after a dropped connection, size and ggml-signature check), then is selected and loaded automatically. Other models: "Download and use" in Settings. Landing page button "Download Wispflow" points at the latest GitHub release | 🔨 Implemented; type-checks. Awaiting a hands-on test |
| 16 | Smoother interface: every setting, dictionary and snippet change shows instantly and saves in the background (rolled back only if saving fails), history rows disappear at once on delete, gentle page transitions. Landing page (`landing/index.html`, one static file) and a release guide ([docs/DEPLOY.md](docs/DEPLOY.md)). Everything stays local: no cloud, no accounts | 🔨 Implemented; type-checks and builds |
| 15 | Styles per app (Formal / Casual / Very casual for Personal messages, Work messages, Email, Everything else), rule-based so they add no delay; app matched by bundle ID | 🔨 Implemented; 26 automated tests pass. Awaiting a hands-on test |
| 14 | Model choice (Base/Small, English/multilingual) with download commands, "My languages" with restricted auto-detect, English-only rules skipped for other languages, phrases cut at 0.9 s pauses instead of 0.6 s, no capital letter mid-sentence between phrases | 🔨 Implemented; 23 automated tests pass. Small model awaiting download and a hands-on test |
| 13 | Redesigned main window (Wispr Flow-style hub): sidebar, Home with greeting and day-grouped history, Dictionary and Snippets pages with Add new and per-row edit/delete, warm light/dark theme | 🔨 Implemented; type-checks and builds. Awaiting a hands-on look |
| 12 | Voice-capture fixes from a hands-on test: start sound waits for the mic to be live (first word was being cut off), short final words no longer dropped (speech bar 200 → 120 ms), repetition loops stopped (token budget per second of audio, loop collapse, one retry with fallback for finished phrases), fused emails repaired ("johnatgmail.com" → john@gmail.com), sound-alike correction against the dictionary ("Prakashi Warma" → "Prakash Varma", spoken emails → the saved address), "at the rate" understood as "@" (also when glued: "therategmail.com"), near-miss addresses matched to the dictionary ("prakas@" → "prakash@"), mic start-up spikes clamped and a click-proof peak for normalisation | 🔨 Implemented; 22 automated tests pass. Awaiting a hands-on test |
| 10 | Wispr Flow-style features and optimisations: persistent paused mic stream, hallucination guard, model warm-up, no temperature fallback, O(1) pause detection, smart formatting, voice commands, dictionary, snippets, hands-free, Esc cancel, usage stats | 🔨 Implemented; 15 automated tests pass (including the guard on the real model). Awaiting a hands-on test |

## Measured performance

On the target MacBook Air (i5-5350U), using the automated benchmark (`cargo test whisper`):

| Measurement | Result |
|---|---|
| Model load (once, at startup) | about 260–290 ms |
| 5 s of speech → text | **0.83 s** (0.17× real time), word-for-word correct |
| 12 s of quiet speech (peak 0.05) → text | 1.4 s with volume normalisation, word-for-word correct |
| Live typing: a phrase appears after you pause | about 0.7 s pause detection + 0.5–0.7 s transcription |
| Same clip before the `audio_ctx` optimisation | about 3.4 s |
| Microphone start: new CoreAudio stream | about 790 ms (680 ms of it is building the input unit) |
| Microphone start: resuming the kept, paused stream | **about 37 ms** within ~8 s of the last dictation; **about 650 ms** after 15 s, because macOS powers the mic down (`cargo test mic_startup -- --ignored --nocapture`) |
| First transcription after idle, cold vs warm | about 770 ms vs 460 ms for the same 3 s phrase: hence the warm-up |
| Phrase typed after you pause (live mode) | about 1.2 s before (0.6 s pause detection + about 0.5 s transcription) → **about 0.6 s**: transcription runs during the pause and is reused |
| Stopping right after a short pause | final phrase reused: no transcription left to wait for |
| Flash attention on this CPU | about 40% slower, so it's off |
| Dictionary prompt on a "My name is … and my email is …" sentence (synthetic voice) | without: surname misspelled and the address glued together ("…atgmail.com"); with name + email in the dictionary: name right and the address split correctly ("… at gmail.com") (`prompt_names_experiment`) |
| A repetition loop in a live caption | 3.6–4.3 s of decoding before the token budget; now capped at 8 tokens per second of audio + 16 |
| Whisper token confidence: clean speech vs noise hallucinations | 0.86–0.97 vs 0.16–0.39 (the guard drops anything below 0.4) |

Every optimisation above was measured on the target Mac first (see the experiments in [tests.rs](src-tauri/src/tests.rs)). Changes that didn't help, such as single-segment mode or flash attention, were left out.

### Why the GPU stays idle

That's deliberate. `system_profiler` reports this Mac's Intel HD 6000 as **"Metal GPUFamily macOS 1"**. whisper.cpp's Metal kernels rely on SIMD-group reductions, which that family doesn't support. On this Mac the heavy matrix multiplications would fall back to the CPU anyway, while the GPU path would reserve about 1 GB of the shared 8 GB of RAM and add transfer overhead. The CPU path (AVX2 + FMA, Accelerate, 2 threads) is the fastest option here: 5 s of speech is transcribed in about 0.8 s. The GPU is still monitored on the Performance tab, so you can see what it's doing.

**Why it's fast:** the Whisper encoder normally processes a fixed 30-second window, however short the clip. For clips under about 28 s, Wispflow shrinks the window to the clip length plus 2.5 s of margin (`audio_ctx`). Longer clips use the full window.

## Target hardware

| | |
|---|---|
| Mac | MacBook Air 13-inch, 2017 |
| CPU | Intel Core i5-5350U, 1.8 GHz, 2 cores / 4 threads (AVX2, FMA, F16C) |
| RAM | 8 GB |
| GPU | Intel HD Graphics 6000 (integrated, shares system RAM) |
| OS | macOS Monterey 12.7.6 |

Design choices made for this hardware:

- **CPU-only inference** with one thread per physical core (2). Metal is compiled out: whisper.cpp's Metal backend needs a newer GPU family than the HD 6000.
- **One model, loaded once** at startup by a dedicated worker and reused for every dictation. Reloading frees the old one first, so two models are never in memory together.
- **Bounded audio memory.** A fixed 2-second ring buffer feeds the recorder. The recording is capped by the "Maximum length" setting; at 16 kHz mono that's 3.75 MB per minute. It's freed as soon as it has been transcribed.
- **No busy threads.** Worker threads block on channels while idle, so Wispflow uses 0% CPU between dictations. The performance dashboard samples only while its tab is open.

## Speech model

Choose the model in **Settings → Speech model**. All are 5-bit quantised (q5_1) files from the official [whisper.cpp model repository](https://huggingface.co/ggerganov/whisper.cpp):

| Model | File | Size | Languages | Notes |
|---|---|---|---|---|
| Base (English) | `ggml-base.en-q5_1.bin` | 57 MB | English | Default, fastest: text about 0.6 s after a pause |
| **Small (multilingual)** | `ggml-small-q5_1.bin` | 181 MB | ~100 | Recommended: much better with accents and names. About 3× slower |
| Small (English) | `ggml-small.en-q5_1.bin` | 181 MB | English | Best English accuracy on this Mac. About 3× slower |
| Base (multilingual) | `ggml-base-q5_1.bin` | 57 MB | ~100 | Same speed as Base English; the fast way to get other languages |

Models live in `~/Library/Application Support/com.wispflow.app/models/`. On first launch Wispflow sets itself up: the default model downloads in the background (through macOS's own `curl`, resumable, retried every 20 s while offline), its size and file signature are checked, and it's selected and loaded, so dictation turns on by itself. Home shows a plain "Setting up Wispflow… 45%" card; the user never sees the word "model" or a Terminal. Other models have a **Download and use** button in Settings → Speech model. Switching models frees the old one before loading the new one, so only one is ever in memory.

**My languages** (multilingual models only): with one language chosen, it's always used. With several, the first audio of each dictation is checked against only those languages (whisper's language detector, restricted to your list, so accented English isn't mistaken for Hindi), and that language is kept for the rest of the dictation. With none, whisper detects freely. Filler removal, spoken punctuation and "scratch that" apply only to English text; dictionary and snippets work in every language.

## Quick start

Full instructions are in **[docs/SETUP.md](docs/SETUP.md)**.

```sh
npm install
npm run tauri dev
```

To produce `Wispflow.app`, run `npm run tauri build`.

Run the automated tests (no windows or microphone; the Whisper test uses the downloaded model and macOS `say`):

```sh
cd src-tauri
cargo test -- --test-threads=1
```

Requirements: Xcode Command Line Tools, Rust (stable), Node.js (22 LTS recommended on macOS 12), and CMake (used to build whisper.cpp).

## Permissions

| Permission | Why | If it's missing |
|---|---|---|
| Microphone | Recording your voice | Recordings are silent, and the pill shows "Mic is silent" |
| Accessibility | Sending ⌘V / inserting text into other apps | The text is copied to the clipboard instead, and the pill says to press ⌘V |

The **Home** tab shows the status of both permissions and has buttons that open the right System Preferences pane.

When you run with `npm run tauri dev`, macOS attributes both permissions to the app that launched Wispflow (Terminal or VS Code), so that's the app to allow. A built `Wispflow.app` asks for itself. Unsigned local builds may need permission re-granted after a rebuild; reset with `tccutil reset Accessibility com.wispflow.app`.

Input Monitoring is **not** needed. The global shortcut uses the system hotkey API.

## Built with

| Tool | What it does in the background |
|---|---|
| **Tauri v2** (Rust) | Runs the app: menu-bar icon, windows, the floating pill, and the bridge between the UI and Rust |
| **whisper.cpp** (via `whisper-rs`) | Turns your speech into text, on the CPU, entirely on your Mac |
| **cpal** + **rtrb** | Captures the microphone through CoreAudio and passes audio between threads without locks |
| **rubato** | Resamples microphone audio to the 16 kHz Whisper expects |
| **SQLite** (via `rusqlite`) | Stores history, settings, dictionary and snippets locally |
| **tauri-plugin-global-shortcut** | Listens for ⌥ Space (or your own shortcut) in any app |
| **tauri-plugin-notification** | Shows the "Inserted" notification |
| **objc2**, **core-foundation-sys**, **libc** | Call native macOS APIs: typing into apps, the clipboard, permissions, CPU, RAM and GPU stats |
| **React + TypeScript + Vite** | The settings, history and dashboard window |
| **GitHub Actions** | Builds `Wispflow.dmg` on every version tag and publishes the website to GitHub Pages |

## Architecture

```
┌───────────────────────── main thread (AppKit event loop) ──────────────────────────┐
│  global shortcut · menu-bar icon · windows · UI commands · Controller (state)      │
└────────┬──────────────────────────────────────────────────────────▲────────────────┘
         │ Start / Stop (channel)                                    │ status events
┌────────▼──────────────────┐            ┌───────────────────────────┴─────────────────┐
│ wispflow-audio thread     │  ◄──ring── │ CoreAudio callback (real-time, via cpal)    │
│ owns the cpal stream      │   2 s,     │ downmix → mono f32, push to rtrb ring,      │
│ drains ring every 30 ms   │   lock-    │ store peak level in an atomic.              │
│ resamples → 16 kHz        │   free     │ No allocation, no locks.                    │
│ VAD per 20 ms frame:      │            └─────────────────────────────────────────────┘
│ cuts a chunk at each pause│
│ (live mode), level → pill │
└────────┬──────────────────┘
         │ chunks, in order (channel; moved, not copied)
┌────────▼──────────────────────────────────────────────────────────┐
│ wispflow-whisper thread: owns the single whisper.cpp context      │
│ per chunk: normalise volume → transcribe (2 CPU threads, previous │
│ text as context) → type it into the focused app (live mode)       │
│ last chunk: save history → notify → pill ✓                        │
└───────────────────────────────────────────────────────────────────┘
```

**Live typing:** the audio thread runs an energy-based voice-activity detector with an adaptive noise floor (threshold = 2.2× the noise floor, about 7 dB, tuned for the quiet built-in mic). When at least 0.5 s of speech is followed by a 0.6 s pause, everything up to the middle of the pause is sent to the worker as one chunk. Chunks without a pause are capped at 20 s and cut at the quietest point of their last 3 s. Only the unsent chunk is held in memory. Each chunk's text is typed as soon as it's ready, joined with a space and with the previous 200 characters given to Whisper as context.

**Live captions:** about once a second (never more often than the worker can manage: the interval is 1.3× the last caption's transcription time, at least 0.9 s), the audio thread sends a copy of the phrase in progress to the worker. At most one caption is queued at a time; a gate shared between the threads (an atomic flag) prevents a backlog. A caption that arrives after its phrase has already been committed is dropped. Captions are shown in the pill rather than typed into your app, because Whisper revises words as more of the sentence arrives, and correcting text already typed into another app would mean sending backspaces into it.

**Instant mic:** building a CoreAudio input unit takes about 700 ms on this Mac, but resuming a paused one takes about 37 ms, as long as the dictation comes within about 8 s of the last one. After roughly 10–15 s idle, macOS powers the built-in mic down and a resume costs about 650 ms again. Keeping it powered would mean leaving the orange recording indicator on, so instead the start sound and the pill's live dot wait for the first real audio (`Controller::mic_live`). The cue then tells you exactly when speech will be heard. The audio thread therefore builds the stream once (at launch if mic access was already granted, otherwise on first use) and pauses it after each dictation. A paused unit does no I/O, so the microphone is off and macOS shows no recording indicator. The stream is rebuilt only if the default input device changes (checked with one CoreAudio property read per dictation) or the stream reports an error.

**Speculative captions:** as soon as speech is followed by 240 ms of silence, the audio thread sends the phrase for transcription without waiting for the usual caption interval. The audio thread marks where that caption ended. When the pause reaches 600 ms and the phrase is cut, or you stop, the chunk is flagged as reusable if no speech happened between the mark and the cut. The worker then types the caption's text (matched by recording ID and phrase number) and doesn't run Whisper again. If you keep talking, the normal path runs and nothing is lost.

**Text pipeline** ([textproc.rs](src-tauri/src/textproc.rs)): each phrase goes through the hallucination guard, then "scratch that" handling, snippets and dictionary replacements, line-break commands, then filler and stutter removal, and finally it's typed. "Scratch that" at the start of a phrase deletes the previous phrase from your app with backspaces, but only if you're still in the same app.

**CPU cost:** with captions on, Whisper runs most of the time while you speak, keeping both cores fairly busy during dictation. It uses nothing between dictations.

**State machine** ([controller.rs](src-tauri/src/controller.rs)): Idle → Recording → Transcribing → Pasting → Done → Idle. Problems such as no model, no speech or a microphone error go to an Error state that shows briefly in the pill. Every transition updates the pill, menu-bar menu and UI from one place.

**Shutdown:** on Quit, the shortcut is unregistered, the audio thread stops the microphone (1 s timeout), and the whisper worker frees the model (3 s timeout), so a hung thread can never block quitting.

### Native macOS APIs used

| API | Used for | File |
|---|---|---|
| AppKit `NSWindow` | Showing the pill without taking focus (`orderFrontRegardless`) | [pill.rs](src-tauri/src/pill.rs) |
| AppKit `NSPasteboard` | Saving, setting and restoring the clipboard (all types) | [macos/pasteboard.rs](src-tauri/src/macos/pasteboard.rs) |
| AppKit `NSWorkspace` | Frontmost app (for history, and to avoid pasting into Wispflow) | [macos/workspace.rs](src-tauri/src/macos/workspace.rs) |
| Core Graphics `CGEvent` | Synthetic ⌘V | [macos/input.rs](src-tauri/src/macos/input.rs) |
| Accessibility `AXUIElement` | Permission check and prompt, direct text insertion | [macos/input.rs](src-tauri/src/macos/input.rs), [macos/workspace.rs](src-tauri/src/macos/workspace.rs) |
| CoreAudio (via cpal) | Microphone capture | [audio.rs](src-tauri/src/audio.rs) |
| CoreAudio HAL `AudioObject*PropertyData` | Read and raise the microphone input volume | [macos/audio_volume.rs](src-tauri/src/macos/audio_volume.rs) |
| AVFoundation | Microphone permission status | [macos/workspace.rs](src-tauri/src/macos/workspace.rs) |
| Mach `host_statistics`, libproc `proc_pid_rusage`, `sysctl` | CPU, memory, swap, process footprint | [macos/system.rs](src-tauri/src/macos/system.rs) |
| IOKit `IOAccelerator` | GPU utilisation (best-effort, driver-specific) | [macos/gpu.rs](src-tauri/src/macos/gpu.rs) |
| Metal `MTLDevice` | GPU name, working-set budget | [macos/gpu.rs](src-tauri/src/macos/gpu.rs) |
| Notifications (via tauri-plugin-notification) | "Inserted" notification | [transcriber.rs](src-tauri/src/transcriber.rs) |

## Project structure

```
wispflow/
├── README.md
├── docs/SETUP.md                 # install, model download, run, permissions
├── docs/DEPLOY.md                # releases (automatic), signing, website; why no accounts
├── landing/index.html            # website (static, one file, light + dark), published by GitHub Pages
├── .github/workflows/            # pages.yml: website · release.yml: Wispflow.dmg on every version tag
├── index.html                    # single entry for both windows
├── src/                          # React UI
│   ├── main.tsx                  # picks UI by window label (main / pill); focus/key diagnostics in the log
│   ├── api.ts                    # typed wrappers for Rust commands
│   ├── useStatus.ts              # live status + polling hooks
│   ├── useDownload.ts            # model download progress (events) + start / cancel
│   ├── useSettings.ts            # settings + optimistic save(patch): instant, saved in the background, rolled back on error
│   ├── types.ts, format.ts, styles.css   # native macOS look: system font, system accent colour, grouped rows, light + dark
│   └── components/
│       ├── MainWindow.tsx        # sidebar: Home, Dictionary, Snippets, Styles, Performance, Settings
│       ├── Home.tsx              # greeting, dictate card, problems only, stats, tips, history
│       ├── History.tsx           # history grouped by day, search, copy, delete (on Home)
│       ├── Dictionary.tsx        # Add new, search, edit/delete, "Correct a misspelling"
│       ├── Snippets.tsx          # cue → text, Add new, edit/delete
│       ├── StylesPage.tsx        # style per app category with live previews
│       ├── SpeechSettings.tsx    # model picker (one-click download) + My languages
│       ├── ModelDownload.tsx     # Download button → progress bar → ready
│       ├── Icon.tsx              # inline line icons
│       ├── Performance.tsx       # metrics dashboard
│       ├── Sparkline.tsx         # 2-minute trend line with hover readout
│       ├── SettingsPage.tsx      # shortcut, typing, formatting, insertion, recording, model
│       └── Pill.tsx              # floating indicator
└── src-tauri/                    # Rust backend
    ├── tauri.conf.json           # windows (main, pill), bundle settings
    ├── Info.plist                # LSUIElement (menu-bar app), microphone usage text
    ├── build.rs                  # links native frameworks
    └── src/
        ├── main.rs               # setup, threads, shortcut, lifecycle, shutdown
        ├── controller.rs         # dictation state machine
        ├── audio.rs              # capture thread, ring buffer, resampler
        ├── transcriber.rs        # whisper worker, hallucination guard, warm-up, run stats
        ├── textproc.rs           # fillers, commands, punctuation, backtrack, emails, dictionary, snippets
        ├── style.rs              # Formal / Casual / Very casual per app category (no delay)
        ├── download.rs           # one-click model download (curl), verify, select and load
        ├── insert.rs             # paste / accessibility / copy strategies
        ├── db.rs                 # SQLite history + settings
        ├── settings.rs           # settings model
        ├── metrics.rs            # dashboard snapshot
        ├── commands.rs           # commands called from the UI
        ├── log.rs                # logs to stderr + ~/Library/Logs/Wispflow/
        ├── pill.rs, tray.rs      # floating pill, menu-bar icon
        ├── tests.rs              # headless tests + Whisper benchmark
        └── macos/                # FFI: audio_volume (mic volume, speaker mute), cf, objc, pasteboard, input,
                                  #      workspace, system, gpu, fnkey (event tap), sound (NSSound)
```

## Data and disk use

| What | Where | Size | Remove with |
|---|---|---|---|
| Speech model | `~/Library/Application Support/com.wispflow.app/models/` | 59.7 MB | Settings → Delete model |
| History and settings | `~/Library/Application Support/com.wispflow.app/wispflow.db` | Small (text only) | Settings → Clear history |
| Recordings | Not stored | 0 | — |
| Rust build output | `src-tauri/target/` | 2–4 GB | `cargo clean --manifest-path src-tauri/Cargo.toml` |
| JS dependencies | `node_modules/` | about 150 MB | `rm -rf node_modules` |

## Logs

Every action (shortcut presses, state changes, recording and transcription timings, insertion results, errors) is logged to `~/Library/Logs/Wispflow/wispflow.log`. The file is reset at startup once it grows past 1 MB.

## Microphone level matters

Wispflow can only transcribe what the microphone hears. If the Mac's **input volume** is low (below about 50%), normal speech barely registers, and the pause detector treats it as silence. The Home tab shows the current input volume with a **Raise to 80%** button, and Wispflow warns "Mic too quiet" after a dictation that was mostly inaudible. Quieter-but-audible speech is boosted automatically (up to 20×) before transcription.

## Known limitations

- **Keyboard layouts:** ⌘V is sent as the key code for "V" on a US/ANSI layout. On non-QWERTY layouts such as Dvorak, use the "Accessibility" or "Copy only" insertion method.
- **Clipboard restore:** clipboards larger than 32 MB, such as a huge copied image, aren't saved, so they aren't restored after a paste.
- **GPU utilisation** depends on what the Intel driver reports through IOKit. If it reports nothing, the dashboard shows "Unavailable" rather than guessing.
- **fn key:** needs the Input Monitoring permission. In development it's granted to the app you start Wispflow from. If fn opens the emoji picker or Apple dictation, set System Preferences → Keyboard → "Press fn key to" → Do Nothing.
- **Styles in browsers:** Gmail or WhatsApp Web in a browser count as "Everything else", because macOS reports the browser, not the website.
- **Not built (they need a language model):** Command Mode (editing selected text by voice) and AI rewording. Everything runs locally by design; a local language model would be too slow on this Mac.
- **Esc while recording** is captured globally, only for as long as recording lasts, so other apps don't receive it during that time.
- **Dock icon while the window is open:** Wispflow lives in the menu bar, but shows a Dock icon while its window is open and hides it again when you close the window. Without this, macOS showed the window without giving it the keyboard, so the Dictionary and Snippets boxes couldn't be typed into.
- **Mic warm-up after idle:** if you haven't dictated for 10–15 s, the built-in mic needs about 0.65 s to power up. Wait for the start sound (or the pill's red dot) before speaking.
- **Names and emails:** the Base model mishears names it hasn't seen ("Prakashi Warma" for Prakash Varma). Add your name and your email address to Dictionary as **two separate entries**. They're given to Whisper as a hint, and afterwards any run of words within about 20% of an entry's letters (same first letter) is replaced by the entry. A spoken email ("… at the rate gmail dot com") is replaced by the saved address. Entries shorter than 6 letters are hints only, and a very different mishearing still needs a correction entry ("misheard => Right").
- **Launch:** preparing the microphone stream briefly turns it on (under 1 s) when Wispflow starts. It stays off until you dictate.
- **"Scratch that"** removes the last phrase with backspaces. If you moved the cursor in between, the wrong characters can be deleted.
- **Smart formatting** is rule-based, not an AI rewrite: it removes fillers and stutters but doesn't rephrase sentences.
- **Memory figures** cover Wispflow's main process. The interface runs in WebKit helper processes that macOS doesn't attribute to the app.
