import { useCallback, useState } from "react";
import { api } from "../api";
import { LANGUAGES, languageName } from "../languages";
import { usePolling } from "../useStatus";
import type { ModelChoice, ModelInfo, Settings } from "../types";
import { ModelDownload } from "./ModelDownload";

type Save = (patch: Partial<Settings>) => void;

/** Model picker: which Whisper model to use; a model not on this Mac downloads with one click. */
export function ModelPicker({ settings, save, model }: { settings: Settings; save: Save; model: ModelInfo | null }) {
  const [models, setModels] = useState<ModelChoice[]>([]);
  // Re-check every 2 s so a finished download shows up at once.
  usePolling(useCallback(() => api.models().then(setModels).catch(() => {}), []), 2000);

  return (
    <div className="models">
      {models.map((m) => {
        const active = m.file === settings.model;
        const state = active ? model?.state : undefined;
        return (
          <div key={m.file} className={`model${active ? " is-active" : ""}`}>
            <div className="model__head">
              <label className="model__pick">
                <input type="radio" name="model" checked={active} disabled={!m.downloaded} onChange={() => save({ model: m.file })} />
                <span>
                  <strong>{m.label}</strong>
                  <span className="muted small"> · {m.mb} MB{m.englishOnly ? " · English only" : " · ~100 languages"}</span>
                </span>
              </label>
              <span className={`chip ${m.downloaded ? "chip--ok" : "chip--todo"}`}>
                {active && state === "loading" ? "Loading…" : active && state === "ready" ? "In use" : m.downloaded ? "Downloaded" : "Not downloaded"}
              </span>
            </div>
            <p className="muted small model__note">{m.note}</p>
            {!m.downloaded && (
              <div className="model__download">
                <ModelDownload file={m.file} sizeMb={m.mb} label="Download and use" />
              </div>
            )}
          </div>
        );
      })}
    </div>
  );
}

/** "My languages": one = always that language, several = detected among them, none = any. */
export function LanguagePicker({ settings, save, englishOnly }: { settings: Settings; save: Save; englishOnly: boolean }) {
  const [adding, setAdding] = useState("");
  const chosen = settings.languages;
  const set = (languages: string[]) => save({ languages });

  if (englishOnly) {
    return (
      <p className="muted small">
        The current model understands English only. Choose a multilingual model above (Small multilingual is best) to dictate in
        other languages.
      </p>
    );
  }
  return (
    <div className="form">
      <div className="lang-chips">
        {chosen.length === 0 && <span className="chip chip--ok">Any language (auto-detect)</span>}
        {chosen.map((c) => (
          <span key={c} className="chip chip--lang">
            {languageName(c)}
            <button title={`Remove ${languageName(c)}`} onClick={() => set(chosen.filter((x) => x !== c))}>
              ×
            </button>
          </span>
        ))}
        <select
          value={adding}
          onChange={(e) => {
            if (e.target.value) set([...chosen, e.target.value]);
            setAdding("");
          }}
        >
          <option value="">+ Add a language</option>
          {LANGUAGES.filter(([c]) => !chosen.includes(c)).map(([c, name]) => (
            <option key={c} value={c}>
              {name}
            </option>
          ))}
        </select>
      </div>
      <p className="muted small">
        {chosen.length === 1
          ? `Wispflow always transcribes in ${languageName(chosen[0])}.`
          : chosen.length > 1
            ? "Wispflow listens to the start of each dictation and picks one of these languages. Only list languages you actually speak: fewer choices means fewer mistakes."
            : "Wispflow detects the language each time. Picking your languages instead is more reliable, especially for accented English."}
        {chosen.length > 0 && " Filler removal and spoken punctuation work in English only."}
      </p>
      {chosen.length > 0 && (
        <button className="link" onClick={() => set([])}>
          Detect any language instead
        </button>
      )}
    </div>
  );
}
