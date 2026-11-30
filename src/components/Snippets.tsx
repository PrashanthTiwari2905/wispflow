import { useState } from "react";
import { useSettings } from "../useSettings";
import type { Snippet } from "../types";
import { Icon } from "./Icon";

export function Snippets() {
  const { settings, save, error } = useSettings();
  const [editing, setEditing] = useState<number | null>(null);

  if (!settings) return <section className="page" />;
  const list = settings.snippets;

  const commit = async (index: number, s: Snippet) => {
    const next = [...list];
    if (index < 0) next.unshift(s);
    else next[index] = s;
    if (await save({ snippets: next })) setEditing(null);
  };
  const remove = (index: number) => save({ snippets: list.filter((_, i) => i !== index) });

  return (
    <section className="page">
      <header className="page__head">
        <div>
          <h1>Snippets</h1>
          <p className="page__lead">Say a short cue, get the full text: links, addresses, sign-offs.</p>
        </div>
        <button className="btn btn--ink" onClick={() => setEditing(-1)} disabled={editing === -1}>
          <Icon name="plus" /> Add new
        </button>
      </header>

      {error && <p className="message message--error">{error}</p>}
      {editing === -1 && <SnippetForm onCancel={() => setEditing(null)} onSave={(s) => commit(-1, s)} />}

      {list.length === 0 && editing !== -1 ? (
        <div className="empty">
          <p className="empty__title">No snippets yet</p>
          <p className="muted">
            For example, say <em>“my calendar link”</em> and Wispflow types the whole URL.
          </p>
          <button className="btn btn--soft" onClick={() => setEditing(-1)}>
            <Icon name="plus" /> Create a snippet
          </button>
        </div>
      ) : (
        <ul className="list">
          {list.map((s, i) =>
            editing === i ? (
              <li key={i} className="list__form">
                <SnippetForm initial={s} onCancel={() => setEditing(null)} onSave={(n) => commit(i, n)} />
              </li>
            ) : (
              <li key={i} className="list__row">
                <div className="list__main">
                  <span className="cue">“{s.trigger}”</span>
                  <span className="list__sub list__sub--text">{s.text}</span>
                </div>
                <div className="list__actions">
                  <button className="icon-btn" title="Edit" onClick={() => setEditing(i)}>
                    <Icon name="pencil" />
                  </button>
                  <button className="icon-btn icon-btn--danger" title="Delete" onClick={() => remove(i)}>
                    <Icon name="trash" />
                  </button>
                </div>
              </li>
            ),
          )}
        </ul>
      )}
    </section>
  );
}

function SnippetForm(props: { initial?: Snippet; onSave: (s: Snippet) => void; onCancel: () => void }) {
  const [trigger, setTrigger] = useState(props.initial?.trigger ?? "");
  const [text, setText] = useState(props.initial?.text ?? "");
  const ok = trigger.trim().length > 0 && text.trim().length > 0;
  return (
    <form
      className="entry"
      onSubmit={(e) => {
        e.preventDefault();
        if (ok) props.onSave({ trigger: trigger.trim(), text: text.trim() });
      }}
    >
      <label className="field">
        <span>When I say</span>
        <input autoFocus maxLength={60} placeholder="e.g. my calendar link" value={trigger} onChange={(e) => setTrigger(e.target.value)} />
      </label>
      <label className="field">
        <span>Type this</span>
        <textarea rows={3} placeholder="https://cal.example.com/me" value={text} onChange={(e) => setText(e.target.value)} />
      </label>
      <div className="entry__buttons">
        <button type="button" className="btn btn--ghost" onClick={props.onCancel}>
          Cancel
        </button>
        <button type="submit" className="btn btn--ink" disabled={!ok}>
          {props.initial ? "Save changes" : "Add snippet"}
        </button>
      </div>
    </form>
  );
}
