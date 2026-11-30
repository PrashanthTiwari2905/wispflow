import { useDownload } from "../useDownload";

const mb = (b: number) => (b / 1048576).toFixed(b < 10485760 ? 1 : 0);

/** One-click model download: button → progress bar → ready (selected and loaded automatically). */
export function ModelDownload({ file, sizeMb, label = "Download" }: { file: string; sizeMb: number; label?: string }) {
  const { status, start, cancel, startError } = useDownload();
  const mine = status?.file === file;
  const busyElsewhere = !!status?.active && !mine;

  if (mine && status.active) {
    const pct = status.total ? Math.min(100, (status.received / status.total) * 100) : 0;
    const left = status.speed > 0 && status.total ? Math.ceil((status.total - status.received) / status.speed) : null;
    return (
      <div className="download">
        <div className="progress" role="progressbar" aria-valuenow={Math.round(pct)} aria-valuemin={0} aria-valuemax={100}>
          <i style={{ width: `${Math.max(pct, 2)}%` }} />
        </div>
        <div className="download__row">
          <span className="muted small">
            {status.total ? `${mb(status.received)} of ${mb(status.total)} MB` : "Connecting…"}
            {status.speed > 0 && ` · ${(status.speed / 1048576).toFixed(1)} MB/s`}
            {left != null && ` · about ${left < 60 ? `${left} s` : `${Math.ceil(left / 60)} min`} left`}
          </span>
          <button className="link" onClick={cancel}>Cancel</button>
        </div>
      </div>
    );
  }
  const error = (mine && status?.error) || startError;
  return (
    <div className="download">
      <button className="primary" disabled={busyElsewhere} onClick={() => start(file)}>
        {error ? "Try again" : `${label} (${sizeMb} MB)`}
      </button>
      {busyElsewhere && <span className="muted small"> Another model is downloading…</span>}
      {error && error !== "Download cancelled." && <p className="message message--error small">{error}</p>}
    </div>
  );
}
