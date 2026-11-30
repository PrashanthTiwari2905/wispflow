import { useState, type MouseEvent } from "react";

/** Single-series sparkline with a hover readout. `max` fixes the y-scale (e.g. 100 for %). */
export function Sparkline(props: { values: (number | null)[]; max: number; format: (v: number) => string; label: string }) {
  const { values, max, format, label } = props;
  const [hover, setHover] = useState<number | null>(null);
  const W = 240;
  const H = 48;
  const n = Math.max(values.length, 2);
  const x = (i: number) => (i / (n - 1)) * W;
  const y = (v: number) => H - 2 - (Math.min(v, max) / max) * (H - 4);

  // Break the line at missing samples instead of drawing through them.
  const segments: string[] = [];
  let cur: string[] = [];
  values.forEach((v, i) => {
    if (v == null) {
      if (cur.length) segments.push(cur.join(" "));
      cur = [];
    } else cur.push(`${x(i).toFixed(1)},${y(v).toFixed(1)}`);
  });
  if (cur.length) segments.push(cur.join(" "));

  const onMove = (e: MouseEvent<SVGSVGElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    const i = Math.round(((e.clientX - r.left) / r.width) * (n - 1));
    setHover(i >= 0 && i < values.length ? i : null);
  };
  const hv = hover != null ? values[hover] : null;
  const secondsAgo = hover != null ? (values.length - 1 - hover) * 2 : 0;

  return (
    <div className="spark">
      <svg
        viewBox={`0 0 ${W} ${H}`}
        preserveAspectRatio="none"
        role="img"
        aria-label={label}
        onMouseMove={onMove}
        onMouseLeave={() => setHover(null)}
      >
        <line x1="0" x2={W} y1={H - 1} y2={H - 1} className="spark__base" />
        {segments.map((pts, i) => (
          <polyline key={i} points={pts} className="spark__line" vectorEffect="non-scaling-stroke" />
        ))}
        {hover != null && <line x1={x(hover)} x2={x(hover)} y1="0" y2={H} className="spark__cross" vectorEffect="non-scaling-stroke" />}
        {hover != null && hv != null && <circle cx={x(hover)} cy={y(hv)} r="3" className="spark__dot" />}
      </svg>
      <div className="spark__tip">
        {hover != null ? (hv != null ? `${format(hv)} · ${secondsAgo === 0 ? "now" : `${secondsAgo}s ago`}` : "no data") : "last 2 min"}
      </div>
    </div>
  );
}
