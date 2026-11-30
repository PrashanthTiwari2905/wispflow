import { useCallback, useEffect, useState } from "react";
import { api, errorText } from "../api";
import { bytes } from "../format";
import { usePolling } from "../useStatus";
import { useSettings } from "../useSettings";
import { LanguagePicker, ModelPicker } from "./SpeechSettings";
import type { InsertMethod, ModelInfo, Trigger } from "../types";

const SHORTCUTS = [
  { value: "Fn", label: "fn (hold to talk)" },
  { value: "Alt+Space", label: "⌥ Space" },
  { value: "Alt+Shift+Space", label: "⌥ ⇧ Space" },
  { value: "Control+Alt+Space", label: "⌃ ⌥ Space" },
  { value: "Control+Shift+Space", label: "⌃ ⇧ Space" },
  { value: "F5", label: "F5" },
];

const TRIGGERS: { value: Trigger; label: string; detail: string }[] = [
  { value: "toggle", label: "Press to start, press again to stop", detail: "Tap the shortcut, speak as long as you like, tap it again." },
  { value: "hold", label: "Hold to talk", detail: "Hold the shortcut while you speak; let go to stop. A quick tap instead goes hands-free until you tap again." },
];

const METHODS: { value: InsertMethod; label: string; detail: string }[] = [
  { value: "paste", label: "Paste (recommended)", detail: "Puts the text on the clipboard and presses ⌘V. Works in almost every app." },
  { value: "accessibility", label: "Accessibility", detail: "Inserts at the cursor without using the clipboard. Not every app supports it; falls back to Paste." },
  { value: "clipboard", label: "Copy only", detail: "Copies the text; you press ⌘V yourself." },
];

export function SettingsPage() {
  // Optimistic: every switch and menu reacts instantly; saving happens in the background.
  const { settings, save, error, setError, saved } = useSettings();
  const [model, setModel] = useState<ModelInfo | null>(null);
  const [customShortcut, setCustomShortcut] = useState("");
  const [devices, setDevices] = useState<string[]>([]);

  useEffect(() => {
    api.inputDevices().then(setDevices).catch(() => {});
  }, []);
  usePolling(useCallback(() => api.model().then(setModel).catch(() => {}), []), 2000);

  if (!settings) return <section className="page"><h1>Settings</h1>{error && <p className="message message--error">{error}</p>}</section>;
  const isPreset = SHORTCUTS.some((s) => s.value === settings.shortcut);


  return (
    <section className="page">
      <header className="page__head">
        <div>
          <h1>Settings</h1>
          <p className="page__lead">Shortcut, microphone, formatting and the speech model. Changes save instantly.</p>
        </div>
        {saved && <span className="saved">Saved</span>}
      </header>
      {error && (
        <p className="message message--error">
          {error}{" "}
          {error.includes("Input Monitoring") && (
            <button className="link" onClick={() => api.openPrivacy("input")}>Open Input Monitoring</button>
          )}
        </p>
      )}

      <h2>Shortcut</h2>
      <div className="card form">
        <label className="row">
          <span>Start / stop dictation</span>
          <select value={isPreset ? settings.shortcut : "custom"} onChange={(e) => e.target.value !== "custom" && save({ shortcut: e.target.value })}>
            {SHORTCUTS.map((s) => (
              <option key={s.value} value={s.value}>{s.label}</option>
            ))}
            <option value="custom">{isPreset ? "Custom…" : `Custom: ${settings.shortcut}`}</option>
          </select>
        </label>
        <div className="row">
          <input
            placeholder="Custom, e.g. Control+Alt+D"
            value={customShortcut}
            onChange={(e) => setCustomShortcut(e.target.value)}
          />
          <button className="secondary" disabled={!customShortcut.trim()} onClick={() => save({ shortcut: customShortcut.trim() })}>
            Use
          </button>
        </div>
        <p className="muted small">Modifiers: Control, Alt (⌥), Shift, Command. Keys: A–Z, 0–9, F1–F12, Space.</p>
        {settings.shortcut === "Fn" && (
          <p className="muted small">
            Hold fn and speak; let go to finish. A quick tap goes hands-free. If fn opens the emoji picker or Apple dictation, set
            System Preferences → Keyboard → "Press fn key to" → Do Nothing.
          </p>
        )}
        <p className="muted small">
          <kbd>⌃⌘V</kbd> pastes your last transcript again. <kbd>Esc</kbd> cancels a recording.
        </p>
        {TRIGGERS.map((t) => (
          <label key={t.value} className="radio">
            <input type="radio" name="trigger" checked={settings.trigger === t.value} onChange={() => save({ trigger: t.value })} />
            <span>
              <strong>{t.label}</strong>
              <span className="muted small block">{t.detail}</span>
            </span>
          </label>
        ))}
      </div>

      <h2>Typing</h2>
      <div className="card form">
        <label className="radio">
          <input type="radio" name="live" checked={settings.liveTyping} onChange={() => save({ liveTyping: true })} />
          <span>
            <strong>Live: type as I speak</strong>
            <span className="muted small block">
              Each phrase is typed into your app when you pause (about 1 s after you stop talking), while you keep going.
            </span>
          </span>
        </label>
        <label className="radio">
          <input type="radio" name="live" checked={!settings.liveTyping} onChange={() => save({ liveTyping: false })} />
          <span>
            <strong>All at once when I stop</strong>
            <span className="muted small block">The whole dictation is transcribed and inserted after you stop.</span>
          </span>
        </label>
      </div>

      <h2>Smart formatting</h2>
      <div className="card form">
        <label className="toggle">
          <input type="checkbox" checked={settings.smartFormat} onChange={(e) => save({ smartFormat: e.target.checked })} />
          Remove filler words ("um", "uh") and stutters ("I I think")
        </label>
        <label className="toggle">
          <input type="checkbox" checked={settings.voiceCommands} onChange={(e) => save({ voiceCommands: e.target.checked })} />
          Voice commands and spoken punctuation
        </label>
        <p className="muted small">
          Say "comma", "period", "question mark", "em dash", "new line" or "new paragraph". "Scratch that" or "never mind" deletes
          the phrase you just said; "at 2 actually 3" becomes "at 3". Emails like "john at gmail dot com" are typed as
          john@gmail.com.
        </p>
      </div>

      <h2>Inserting text</h2>
      <div className="card form">
        {METHODS.map((m) => (
          <label key={m.value} className="radio">
            <input type="radio" name="method" checked={settings.insertMethod === m.value} onChange={() => save({ insertMethod: m.value })} />
            <span>
              <strong>{m.label}</strong>
              <span className="muted small block">{m.detail}</span>
            </span>
          </label>
        ))}
        <label className="toggle">
          <input type="checkbox" checked={settings.restoreClipboard} onChange={(e) => save({ restoreClipboard: e.target.checked })} />
          Restore my previous clipboard after pasting
        </label>
        <label className="toggle">
          <input type="checkbox" checked={settings.notifications} onChange={(e) => save({ notifications: e.target.checked })} />
          Show a notification when text is inserted
        </label>
      </div>

      <h2>Recording</h2>
      <div className="card form">
        <label className="row">
          <span>Microphone</span>
          <select
            value={settings.inputDevice ?? ""}
            onChange={(e) => save({ inputDevice: e.target.value || null })}
            onFocus={() => api.inputDevices().then(setDevices).catch(() => {})}
          >
            <option value="">System default</option>
            {[...new Set([...devices, ...(settings.inputDevice ? [settings.inputDevice] : [])])].map((d) => (
              <option key={d} value={d}>{devices.includes(d) ? d : `${d} (not connected)`}</option>
            ))}
          </select>
        </label>
        <label className="toggle">
          <input type="checkbox" checked={settings.sounds} onChange={(e) => save({ sounds: e.target.checked })} />
          Play a sound when recording starts and stops
        </label>
        <label className="toggle">
          <input type="checkbox" checked={settings.muteMedia} onChange={(e) => save({ muteMedia: e.target.checked })} />
          Mute music and videos while I dictate
        </label>
        <label className="row">
          <span>Maximum length</span>
          <select value={settings.maxRecordingSecs} onChange={(e) => save({ maxRecordingSecs: Number(e.target.value) })}>
            {[30, 60, 120, 300, 600].map((s) => (
              <option key={s} value={s}>{s < 60 ? `${s} seconds` : `${s / 60} minute${s > 60 ? "s" : ""}`}</option>
            ))}
          </select>
        </label>
        <p className="muted small">Audio is held in memory only (about 3.75 MB per minute) and discarded after transcription.</p>
      </div>

      <h2>History</h2>
      <div className="card form">
        <label className="toggle">
          <input type="checkbox" checked={settings.keepHistory} onChange={(e) => save({ keepHistory: e.target.checked })} />
          Save transcriptions to history
        </label>
        <div className="row">
          <span>Delete every saved transcription</span>
          <button
            className="secondary danger"
            onClick={() => window.confirm("Delete all transcription history?") && api.clearHistory().catch((e) => setError(errorText(e)))}
          >
            Clear history
          </button>
        </div>
      </div>

      <h2>Speech model</h2>
      <div className="card form">
        <ModelPicker settings={settings} save={save} model={model} />
        {model && (
          <>
            {model.state === "error" && <p className="message message--error">Failed to load: {model.error}</p>}
            <div className="row-buttons">
              <button className="secondary" onClick={() => api.reloadModel()}>Reload</button>
              <button className="secondary" onClick={() => api.revealModelFolder()}>Show in Finder</button>
              <button
                className="secondary danger"
                disabled={model.fileBytes == null}
                onClick={() =>
                  window.confirm(`Delete ${model.file} (${bytes(model.fileBytes)})? Dictation won't work until you download it again.`) &&
                  api.deleteModel().then(setModel).catch((e) => setError(errorText(e)))
                }
              >
                Delete this model
              </button>
            </div>
          </>
        )}
      </div>

      <h2>My languages</h2>
      <div className="card">
        <LanguagePicker settings={settings} save={save} englishOnly={settings.model.includes(".en")} />
      </div>
    </section>
  );
}
