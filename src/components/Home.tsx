import { useCallback, useState } from "react";
import { api, errorText } from "../api";
import { usePolling, useStatus } from "../useStatus";
import type { ModelInfo, Permissions, Phase, Stats } from "../types";
import { History } from "./History";
import { Icon } from "./Icon";
import { SetupProgress } from "./SetupProgress";

const PHASE_LABEL: Record<Phase, string> = {
  idle: "Ready",
  recording: "Listening",
  transcribing: "Transcribing",
  pasting: "Typing",
  done: "Done",
  error: "Needs attention",
};

/** Below this, the built-in mic hears normal speech only faintly. */
const LOW_VOLUME = 0.5;

export type Tab = "home" | "dictionary" | "snippets" | "styles" | "performance" | "settings";

export function Home({ onNavigate }: { onNavigate: (t: Tab) => void }) {
  const status = useStatus();
  const [model, setModel] = useState<ModelInfo | null>(null);
  const [perms, setPerms] = useState<Permissions | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [stats, setStats] = useState<Stats | null>(null);

  // Permissions can change in System Preferences at any time; re-check every 3 s.
  usePolling(
    useCallback(() => {
      api.model().then(setModel).catch(() => {});
      api.permissions().then(setPerms).catch(() => {});
      api.stats().then(setStats).catch(() => {});
    }, []),
    3000,
  );

  if (!status) return <section className="page" />;
  const busy = status.phase === "transcribing" || status.phase === "pasting";
  const toggle = () => {
    setError(null);
    api.toggle().catch((e) => setError(errorText(e)));
  };

  // Only problems are shown; a healthy setup stays out of the way.
  const issues: { title: string; detail: string; action?: { label: string; run: () => void } }[] = [];
  // A missing model gets its own one-click setup card (below), not an issue row.
  const needsModel = model?.state === "missing";
  if (model?.state === "error")
    issues.push({
      title: "Speech model failed to load",
      detail: `${model.error}`,
      action: { label: "Open Settings", run: () => onNavigate("settings") },
    });
  if (perms && perms.microphone !== "authorized" && perms.microphone !== "notDetermined")
    issues.push({ title: "Microphone blocked", detail: "Allow Wispflow in System Preferences.", action: { label: "Open", run: () => api.openPrivacy("microphone") } });
  if (perms?.inputVolume != null && perms.inputVolume < LOW_VOLUME)
    issues.push({
      title: `Microphone volume is ${Math.round(perms.inputVolume * 100)}%`,
      detail: "Normal speech is barely heard and words get lost.",
      action: { label: "Raise to 80%", run: () => api.setInputVolume(0.8).then(() => api.permissions().then(setPerms)).catch((e) => setError(errorText(e))) },
    });
  if (perms && !perms.accessibility)
    issues.push({ title: "Accessibility not allowed", detail: "Needed to type into other apps. Until then, text is copied.", action: { label: "Grant…", run: () => api.openPrivacy("accessibility") } });

  const recording = status.phase === "recording";

  return (
    <section className="page">
      <div className={`hero${recording ? " hero--live" : ""}`}>
        <div className="hero__text">
          <span className={`status status--${status.phase}`}>
            <i /> {PHASE_LABEL[status.phase]}
          </span>
          <h1 className="hero__title">
            Press <kbd>{status.shortcut || "…"}</kbd> in any app to dictate
          </h1>
          <p className="hero__sub">
            Wait for the chime, speak, then press it again. <kbd>esc</kbd> cancels · <kbd>⌃⌘V</kbd> pastes the last one again
          </p>
        </div>
        <button className={`mic-btn${recording ? " is-live" : ""}`} disabled={busy} onClick={toggle} title={recording ? "Stop" : "Start dictating"}>
          <Icon name={recording ? "check" : "mic"} size={22} />
        </button>
      </div>
      {needsModel && model && <SetupProgress file={model.file} />}
      {model?.state === "loading" && <p className="muted small">Almost ready…</p>}
      {status.message && status.phase === "error" && <p className="message message--error">{status.message}</p>}
      {error && <p className="message message--error">{error}</p>}

      {issues.length > 0 && (
        <div className="issues">
          {issues.map((i) => (
            <div key={i.title} className="issue">
              <Icon name="alert" />
              <div className="issue__body">
                <strong>{i.title}</strong>
                <span className="muted">{i.detail}</span>
              </div>
              {i.action && (
                <button className="btn btn--soft" onClick={i.action.run}>
                  {i.action.label}
                </button>
              )}
            </div>
          ))}
        </div>
      )}

      {stats && stats.dictations > 0 && (
        <div className="stats">
          <Stat value={stats.words.toLocaleString()} label="words dictated" />
          <Stat value={stats.wordsToday.toLocaleString()} label="today" />
          <Stat value={Math.round(stats.wpm).toString()} label="words per minute" />
          <Stat value={formatSaved(stats.minutesSaved)} label="saved vs typing" />
        </div>
      )}

      <div className="tips">
        <span>
          Try saying <q>new paragraph</q>, <q>comma</q>, <q>scratch that</q> or <q>at 2, actually 3</q>.
        </span>
        <button className="link" onClick={() => onNavigate("dictionary")}>
          Teach it your words
        </button>
      </div>

      <History />
    </section>
  );
}

function formatSaved(min: number) {
  return min < 60 ? `${Math.round(min)} min` : `${(min / 60).toFixed(1)} h`;
}

function Stat({ value, label }: { value: string; label: string }) {
  return (
    <div className="stat">
      <div className="stat__value">{value}</div>
      <div className="stat__label">{label}</div>
    </div>
  );
}
