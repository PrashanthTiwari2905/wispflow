/** The Wispflow mark: four voice-level bars on a dark rounded tile (same as the app icon). */
export function Logo({ size = 20 }: { size?: number }) {
  return (
    <svg className="logo" width={size} height={size} viewBox="0 0 32 32" aria-hidden>
      <rect width="32" height="32" rx="7.5" fill="#161616" />
      <g fill="#fff">
        <rect x="7.5" y="13" width="3" height="6" rx="1.5" />
        <rect x="12.5" y="8.5" width="3" height="15" rx="1.5" />
        <rect x="17.5" y="11" width="3" height="10" rx="1.5" />
        <rect x="22.5" y="14" width="3" height="4" rx="1.5" />
      </g>
    </svg>
  );
}
