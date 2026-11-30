import { useSettings } from "../useSettings";
import type { Style, Styles } from "../types";

const CATEGORIES: { key: keyof Styles; title: string; apps: string; sample: string }[] = [
  { key: "personal", title: "Personal messages", apps: "Messages, WhatsApp, Telegram, Signal, Discord", sample: "Hey, are you free for lunch tomorrow? Let's do 12 if that works for you." },
  { key: "work", title: "Work messages", apps: "Slack, Teams, Zoom chat, Google Chat", sample: "Hey, I pushed the fix. Can you review it before standup?" },
  { key: "email", title: "Email", apps: "Mail, Outlook, Spark, Superhuman, Thunderbird", sample: "Hi Sara, thanks for the update. I'll send the report by Friday." },
  { key: "other", title: "Everything else", apps: "Docs, notes, browsers, code editors", sample: "The meeting moved to Thursday. Bring the draft." },
];

const STYLES: { id: Style; label: string }[] = [
  { id: "formal", label: "Formal" },
  { id: "casual", label: "Casual" },
  { id: "veryCasual", label: "Very casual" },
];

/** Same rules as the Rust side (style.rs), for the previews. */
function preview(text: string, style: Style) {
  if (style === "formal") return text;
  let t = text.replace(/\.$/, "");
  if (style === "veryCasual") t = t.replace(/(^|[.!?]\s+)([A-Z])(?![A-Z'])/g, (_, p, c) => p + c.toLowerCase());
  return t;
}

export function StylesPage() {
  const { settings, save, error } = useSettings();
  if (!settings) return <section className="page" />;
  return (
    <section className="page">
      <header className="page__head">
        <div>
          <h1>Styles</h1>
          <p className="page__lead">Wispflow matches your tone to the app you're typing in. Applied instantly, no AI needed.</p>
        </div>
      </header>
      {error && <p className="message message--error">{error}</p>}
      {CATEGORIES.map((c) => (
        <div key={c.key} className="style-group">
          <div className="style-group__head">
            <h2>{c.title}</h2>
            <span className="muted small">{c.apps}</span>
          </div>
          <div className="style-options">
            {STYLES.map((s) => {
              const active = settings.styles[c.key] === s.id;
              return (
                <button
                  key={s.id}
                  className={`style-card${active ? " is-active" : ""}`}
                  onClick={() => save({ styles: { ...settings.styles, [c.key]: s.id } })}
                >
                  <span className="style-card__label">{s.label}</span>
                  <span className="style-card__sample">{preview(c.sample, s.id)}</span>
                </button>
              );
            })}
          </div>
        </div>
      ))}
      <p className="muted small">
        Browsers count as "Everything else": macOS doesn't tell Wispflow which website (Gmail, WhatsApp Web) is open.
      </p>
    </section>
  );
}
