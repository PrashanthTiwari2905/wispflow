import { useState } from "react";
import { useSettings } from "../useSettings";
import { Icon } from "./Icon";

/** A stored entry is "Word" or "misheard => Word". */
function parse(entry: string) {
  const i = entry.indexOf("=>");
  return i < 0 ? { word: entry.trim(), heard: "" } : { word: entry.slice(i + 2).trim(), heard: entry.slice(0, i).trim() };
}
const format = (word: string, heard: string) => (heard ? `${heard} => ${word}` : word);

export function Dictionary() {
  const { settings, save, error } = useSettings();
  const [query, setQuery] = useState("");
  // null = closed, -1 = adding, n = editing entry n
  const [editing, setEditing] = useState<number | null>(null);

  if (!settings) return <section className="page" />;
  const entries = settings.dictionary.map(parse);
  const q = query.trim().toLowerCase();
  const shown = entries
    .map((e, i) => ({ ...e, i }))
    .filter((e) => !q || e.word.toLowerCase().includes(q) || e.heard.toLowerCase().includes(q));

  const commit = async (index: number, word: string, heard: string) => {
    const list = [...settings.dictionary];
    const value = format(word, heard);
    if (index < 0) list.unshift(value);
    else list[index] = value;
    if (await save({ dictionary: list })) setEditing(null);
  };
  const remove = (index: number) => save({ dictionary: settings.dictionary.filter((_, i) => i !== index) });

  return (
    <section className="page">
      <header className="page__head">
        <div>
          <h1>Dictionary</h1>
          <p className="page__lead">Names, jargon and email addresses, spelled your way.</p>
        </div>
        <button className="btn btn--ink" onClick={() => setEditing(-1)} disabled={editing === -1}>
          <Icon name="plus" /> Add new
        </button>
      </header>

      <div className="tip">
        <Icon name="info" />
        <span>
          Add your own name and email first. Wispflow passes these to the speech model as hints, so they come out right instead
          of as a near-miss.
        </span>
      </div>

      {error && <p className="message message--error">{error}</p>}

      {editing === -1 && <EntryForm onCancel={() => setEditing(null)} onSave={(w, h) => commit(-1, w, h)} />}

      {entries.length > 0 && (
        <div className="searchbar">
          <Icon name="search" />
          <input placeholder="Search dictionary" value={query} onChange={(e) => setQuery(e.target.value)} />
        </div>
      )}

      {entries.length === 0 && editing !== -1 ? (
        <div className="empty">
          <p className="empty__title">No words yet</p>
          <p className="muted">Try your name, your company, or a word that keeps coming out wrong.</p>
          <button className="btn btn--soft" onClick={() => setEditing(-1)}>
            <Icon name="plus" /> Add your first word
          </button>
        </div>
      ) : (
        <ul className="list">
          {shown.map((e) =>
            editing === e.i ? (
              <li key={e.i} className="list__form">
                <EntryForm initial={e} onCancel={() => setEditing(null)} onSave={(w, h) => commit(e.i, w, h)} />
              </li>
            ) : (
              <li key={e.i} className="list__row">
                <div className="list__main">
                  <span className="list__title">{e.word}</span>
                  {e.heard && (
                    <span className="list__sub">
                      replaces <s>{e.heard}</s>
                    </span>
                  )}
                </div>
                <div className="list__actions">
                  <button className="icon-btn" title="Edit" onClick={() => setEditing(e.i)}>
                    <Icon name="pencil" />
                  </button>
                  <button className="icon-btn icon-btn--danger" title="Delete" onClick={() => remove(e.i)}>
                    <Icon name="trash" />
                  </button>
                </div>
              </li>
            ),
          )}
          {q && shown.length === 0 && <li className="list__none muted">No matches for “{query}”.</li>}
        </ul>
      )}
    </section>
  );
}

function EntryForm(props: { initial?: { word: string; heard: string }; onSave: (word: string, heard: string) => void; onCancel: () => void }) {
  const [word, setWord] = useState(props.initial?.word ?? "");
  const [heard, setHeard] = useState(props.initial?.heard ?? "");
  const [fix, setFix] = useState(!!props.initial?.heard);
  const ok = word.trim().length > 0 && (!fix || heard.trim().length > 0);
  const submit = () => ok && props.onSave(word.trim(), fix ? heard.trim() : "");
  return (
    <form
      className="entry"
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
    >
      <label className="field">
        <span>Word or phrase</span>
        <input autoFocus maxLength={60} placeholder="e.g. Siobhan Byrne" value={word} onChange={(e) => setWord(e.target.value)} />
      </label>
      <label className="switch">
        <input type="checkbox" checked={fix} onChange={(e) => setFix(e.target.checked)} />
        <span className="switch__track" />
        Correct a misspelling
      </label>
      {fix && (
        <label className="field">
          <span>What it gets wrong</span>
          <input maxLength={60} placeholder="e.g. Shivon Burn" value={heard} onChange={(e) => setHeard(e.target.value)} />
        </label>
      )}
      <div className="entry__buttons">
        <button type="button" className="btn btn--ghost" onClick={props.onCancel}>
          Cancel
        </button>
        <button type="submit" className="btn btn--ink" disabled={!ok}>
          {props.initial ? "Save changes" : "Add word"}
        </button>
      </div>
    </form>
  );
}
