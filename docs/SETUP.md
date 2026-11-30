# Wispflow setup (Intel Mac, macOS 12)

Target machine: MacBook Air 2017, i5-5350U (AVX2/FMA), 8 GB RAM, macOS 12.7.6.

## 1. Prerequisites (verify)

```sh
xcode-select -p                  # /Library/Developer/CommandLineTools
rustc --version && cargo --version
cmake --version                  # needed from step 3 (whisper.cpp build)
node --version && npm --version  # Node 22 LTS recommended on macOS 12
```

Full Xcode is not required.

## 2. Speech model (one file, ~60 MB)

Model: `ggml-base.en-q5_1.bin` (Whisper Base English, Q5_1). `q5_0` is not
published upstream for base.en, so the project uses Q5_1 instead.

**Easiest:** open Wispflow and click **Download speech model** on the Home page.
It downloads, checks and loads the model by itself. Nothing downloads until you click.

**Or by hand in Terminal:**

```sh
MODEL_DIR="$HOME/Library/Application Support/com.wispflow.app/models"
mkdir -p "$MODEL_DIR"
curl -L -o "$MODEL_DIR/ggml-base.en-q5_1.bin" \
  https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en-q5_1.bin
ls -l "$MODEL_DIR"
```

Expected size: 59721011 bytes.

To remove it: `rm -rf "$HOME/Library/Application Support/com.wispflow.app/models"`

## 3. Install project dependencies

```sh
cd ~/wispflow
npm install          # JS deps + Tauri CLI (local to the project)
```

## 4. Run in development

```sh
npm run tauri dev
```

The first build compiles all Rust crates and takes about 20 min on a
dual-core i5 (measured: 19m 28s). Later builds are incremental. Build output lives in
`src-tauri/target` (2–4 GB). Free that space with `cargo clean --manifest-path src-tauri/Cargo.toml`.

## 5. Run the automated tests (optional)

```sh
cd ~/wispflow/src-tauri
cargo test -- --test-threads=1
```

All 26 should pass (plus 4 optional experiments, run with `--ignored`). The Whisper test speaks a sentence with macOS `say` and checks that the transcription matches.

## 6. Build the .app

```sh
npm run tauri build
open src-tauri/target/release/bundle/macos
```

## macOS permissions

Wispflow's **Home** tab shows the status of both permissions and has buttons to open the right pane.

- **Microphone:** macOS asks the first time you record.
- **Accessibility** (needed to type text into other apps): System Preferences →
  Security & Privacy → Privacy → Accessibility. Click the lock, then tick the app.

When you run with `npm run tauri dev`, macOS gives both permissions to the app that
started Wispflow, **Terminal or VS Code**, so that's the entry to tick. After
granting Accessibility, quit and restart `npm run tauri dev`.

A built `Wispflow.app` asks for itself. Unsigned local builds may need permission
re-granted after each rebuild. Reset with
`tccutil reset Accessibility com.wispflow.app`.

## Troubleshooting

Wispflow logs every action to `~/Library/Logs/Wispflow/wispflow.log`, and to the terminal in dev mode. View it with:

```sh
tail -f ~/Library/Logs/Wispflow/wispflow.log
```

| Symptom | Fix |
|---|---|
| Pill says "Model missing" | Run the download command in section 2, then Settings → Speech model → Reload |
| Pill says "Mic is silent" | Allow Microphone for Terminal / VS Code (dev) or Wispflow (built app) |
| Pill says "Copied, press ⌘V" | Grant Accessibility (see above), then restart Wispflow |
| Shortcut does nothing | Another app may own it. Choose a different one in Settings → Shortcut |
