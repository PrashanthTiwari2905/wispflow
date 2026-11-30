# Releasing Wispflow

Wispflow is a fully local Mac app: there is no server to deploy. "Deploying" means three things:

1. Build a `.dmg` people can install.
2. Sign and notarize it, so macOS opens it without security warnings.
3. Publish the download and the landing page.

Releases and the website are built by GitHub Actions; see sections 4 and 5.

## 1. Build the app

```bash
cd ~/wispflow
npm run tauri build
```

On the 2017 MacBook Air the first release build takes 10–20 minutes. The output is:

| File | What it is |
|---|---|
| `src-tauri/target/release/bundle/macos/Wispflow.app` | The app |
| `src-tauri/target/release/bundle/dmg/Wispflow_0.1.0_x64.dmg` | Installer to share |

Verify it:

```bash
ls -lh src-tauri/target/release/bundle/dmg/
open src-tauri/target/release/bundle/macos/Wispflow.app
```

**Apple silicon (M1 and later):** an Intel build runs there through Rosetta, but slower. For a native build of both architectures, do this once:

```bash
rustup target add aarch64-apple-darwin
npm run tauri build -- --target universal-apple-darwin
```

It compiles whisper.cpp twice, so expect about twice the build time.

## 2. Sign and notarize (needed for other people's Macs)

Without signing, other Macs show *"Wispflow can't be opened because Apple cannot check it for malicious software"*. People then have to right-click → Open. Unsigned apps also tend to lose their Microphone and Accessibility permissions after every update.

1. Join the Apple Developer Program at https://developer.apple.com/programs/ (99 USD a year).
2. In Xcode → Settings → Accounts, or on the developer website, create a **Developer ID Application** certificate. Install it in your Keychain.
3. Create an app-specific password at https://appleid.apple.com → Sign-In and Security.
4. Build with these variables set. Tauri then signs and notarizes during the build:

```bash
export APPLE_SIGNING_IDENTITY="Developer ID Application: Your Name (TEAMID)"
export APPLE_ID="your-apple-id@example.com"
export APPLE_PASSWORD="xxxx-xxxx-xxxx-xxxx"   # the app-specific password
export APPLE_TEAM_ID="TEAMID"
npm run tauri build
```

Verify the result:

```bash
codesign --verify --deep --strict --verbose=2 src-tauri/target/release/bundle/macos/Wispflow.app
spctl --assess --type execute --verbose src-tauri/target/release/bundle/macos/Wispflow.app   # "accepted, source=Notarized Developer ID"
```

## 3. The speech model

The model is not inside the app, so the download stays small (about 10 MB). The first time Wispflow opens, it downloads the model by itself in the background (57 MB, resumable, retried while offline), checks it, selects it and loads it. Home just says "Setting up Wispflow… 45%". The user doesn't click anything else or touch Terminal or Finder. It comes from Hugging Face's public whisper.cpp repository, so you pay nothing for hosting it.

## 4. Publish the download (automatic)

The repository is public, and GitHub builds the app for you. You don't run a release build on your Mac.

1. Push a version tag:

   ```bash
   git tag v0.1.1
   git push origin v0.1.1
   ```

2. `.github/workflows/release.yml` builds one app for Intel and Apple silicon Macs on GitHub's Mac runners (free for public repositories, about 15 minutes). It attaches the app to a release as **Wispflow.dmg**.
3. The website's buttons point to `https://github.com/PrashanthTiwari2905/wispflow/releases/latest/download/Wispflow.dmg`, which always serves the newest release.

Watch a build:

```bash
gh run list --workflow release.yml --limit 3
gh run watch
```

**Release builds run on every Mac.** A local build tunes whisper.cpp for the processor it's built on (`GGML_NATIVE`), which is fastest on your own Mac but can crash on others. The release workflow loads `src-tauri/cmake/portable.cmake` instead:

| Part of the app | Instructions used |
|---|---|
| Intel | AVX2, FMA and F16C: every Intel Mac from 2013 on, including the 2017 MacBook Air |
| Apple silicon | ARMv8.2 with dot product and fp16: every M-series chip, running natively |

Your local `npm run tauri dev` and `npm run tauri build` don't use that file, so they stay exactly as they were.

**Signing.** The app is ad-hoc signed (`"signingIdentity": "-"`), which Apple silicon requires. Without a paid Developer ID, macOS asks once before the first launch. The website's FAQ explains the step. Section 2 removes it.

**Your own Mac.** The installed app and `npm run tauri dev` share `~/Library/Application Support/com.wispflow.app` (model, settings, history, dictionary). If you install the release, it skips setup and keeps everything. macOS asks for Microphone and Accessibility again once, because it's a different app binary.

## 5. Publish the landing page (automatic)

`landing/index.html` is the website. `.github/workflows/pages.yml` publishes it to GitHub Pages on every push to `main` that changes it:

**https://prashanthtiwari2905.github.io/wispflow/**

Preview it locally at any time:

```bash
npm run landing
```

A custom domain (for example wispflow.app, about 10–20 USD a year) can be connected in the repository's Settings → Pages.

## Accounts, sign-in and authorization

Wispflow doesn't need them, and adding them would make it worse:

- There is no server and no user data in the cloud, so there is nothing to protect behind a login. Everything is on the user's own Mac, protected by their macOS account.
- A sign-in screen would add a step and a network wait before the first dictation, and the app would stop working offline.
- macOS already handles the authorization that matters: the Microphone, Accessibility and Input Monitoring permissions.

Add accounts only if you add something that lives on a server, such as syncing the dictionary across Macs, a team plan, or paid features. Even for a paid app, a **license key** checked once and cached (for example through Lemon Squeezy, Paddle or Gumroad) is lighter than full accounts and keeps the app working offline.
