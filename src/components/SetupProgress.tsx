import { useDownload } from "../useDownload";

/** First-launch setup (the speech model downloading in the background), in plain words. */
export function SetupProgress({ file }: { file: string }) {
  const { status, start } = useDownload();
  const active = !!status?.active;
  const pct = status?.total ? Math.min(100, Math.round((status.received / status.total) * 100)) : 0;
  const left =
    active && status && status.speed > 0 && status.total ? Math.ceil((status.total - status.received) / status.speed) : null;
  const error = !active && status?.error && status.error !== "Download cancelled." ? status.error : null;

  return (
    <div className="setup">
      <div>
        <p className="setup__title">{error ? "Waiting to finish setup" : pct >= 100 ? "Almost ready…" : "Setting up Wispflow"}</p>
        <p className="muted small">
          {error
            ? error
            : "This happens once, in the background. You can keep using your Mac; dictation turns on by itself when it's done."}
        </p>
      </div>
      {active || !error ? (
        <div className="download">
          <div className="progress" role="progressbar" aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100}>
            <i style={{ width: `${Math.max(pct, 3)}%` }} />
          </div>
          <span className="muted small">
            {pct}%{left != null && ` · about ${left < 60 ? `${left} s` : `${Math.ceil(left / 60)} min`} left`}
          </span>
        </div>
      ) : (
        <div>
          <button className="primary" onClick={() => start(file)}>Try now</button>
        </div>
      )}
    </div>
  );
}
