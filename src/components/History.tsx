import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, errorText } from "../api";
import { ms } from "../format";
import type { Transcription } from "../types";
import { Icon } from "./Icon";

const PAGE = 50;

function dayLabel(unixMs: number) {
  const d = new Date(unixMs);
  const today = new Date();
  const yesterday = new Date();
  yesterday.setDate(today.getDate() - 1);
  if (d.toDateString() === today.toDateString()) return "Today";
  if (d.toDateString() === yesterday.toDateString()) return "Yesterday";
  return d.toLocaleDateString([], { weekday: "long", month: "short", day: "numeric" });
}
const time = (unixMs: number) => new Date(unixMs).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });

/** Transcript history grouped by day, with search; embedded on Home. */
export function History() {
  const [items, setItems] = useState<Transcription[]>([]);
  const [query, setQuery] = useState("");
  const [hasMore, setHasMore] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState<number | null>(null);

  const load = useCallback(
    (offset: number) =>
      api
        .history(query, PAGE, offset)
        .then((rows) => {
          setItems((prev) => (offset === 0 ? rows : [...prev, ...rows]));
          setHasMore(rows.length === PAGE);
        })
        .catch((e) => setError(errorText(e))),
    [query],
  );

  useEffect(() => {
    const t = window.setTimeout(() => load(0), 150); // debounce typing
    return () => window.clearTimeout(t);
  }, [load]);

  useEffect(() => {
    const off = listen("history-changed", () => load(0));
    return () => {
      off.then((f) => f());
    };
  }, [load]);

  // Optimistic: the row disappears at once and comes back only if deleting fails.
  const remove = (id: number) => {
    const before = items;
    setItems((p) => p.filter((i) => i.id !== id));
    api.deleteHistory(id).catch((e) => {
      setItems(before);
      setError(errorText(e));
    });
  };
  const copy = (t: Transcription) =>
    api.copy(t.text).then(() => {
      setCopied(t.id);
      window.setTimeout(() => setCopied(null), 1200);
    });

  const groups: { day: string; rows: Transcription[] }[] = [];
  for (const t of items) {
    const day = dayLabel(t.createdAt);
    if (groups[groups.length - 1]?.day !== day) groups.push({ day, rows: [] });
    groups[groups.length - 1].rows.push(t);
  }

  return (
    <div className="history">
      <div className="history__head">
        <h2>History</h2>
        {(items.length > 0 || query) && (
          <div className="searchbar searchbar--small">
            <Icon name="search" />
            <input placeholder="Search" value={query} onChange={(e) => setQuery(e.target.value)} />
          </div>
        )}
      </div>
      {error && <p className="message message--error">{error}</p>}
      {items.length === 0 ? (
        <div className="empty empty--quiet">
          <p className="muted">{query ? "No matches." : "Your dictations will appear here."}</p>
        </div>
      ) : (
        groups.map((g) => (
          <div key={g.day} className="day">
            <div className="day__label">{g.day}</div>
            <ul className="list">
              {g.rows.map((t) => (
                <li key={t.id} className="list__row list__row--top">
                  <span className="entry-time">{time(t.createdAt)}</span>
                  <div className="list__main">
                    <p className="transcript">{t.text}</p>
                    <span className="list__sub">
                      {t.targetApp ?? "Unknown app"} · {ms(t.audioMs)} spoken
                      {t.outcome === "copied" ? " · copied only" : ""}
                    </span>
                  </div>
                  <div className="list__actions">
                    <button className="icon-btn" title={copied === t.id ? "Copied" : "Copy"} onClick={() => copy(t)}>
                      <Icon name={copied === t.id ? "check" : "copy"} />
                    </button>
                    <button className="icon-btn icon-btn--danger" title="Delete" onClick={() => remove(t.id)}>
                      <Icon name="trash" />
                    </button>
                  </div>
                </li>
              ))}
            </ul>
          </div>
        ))
      )}
      {hasMore && (
        <button className="btn btn--soft" onClick={() => load(items.length)}>
          Load more
        </button>
      )}
    </div>
  );
}
