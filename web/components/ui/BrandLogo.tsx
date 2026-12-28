export default function BrandLogo({
  size = 32,
  className = "",
}: {
  size?: number;
  className?: string;
}) {
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      viewBox="0 0 128 128"
      width={size}
      height={size}
      className={className}
      aria-hidden="true"
    >
      <defs>
        <linearGradient id="sp-tile" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor="#30363d" />
          <stop offset="100%" stopColor="#1c2026" />
        </linearGradient>
        <linearGradient id="sp-rim" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor="#4c5561" />
          <stop offset="100%" stopColor="#14171b" />
        </linearGradient>
        <clipPath id="sp-idc-clip">
          <rect x="24" y="34" width="28" height="56" rx="5" />
        </clipPath>
      </defs>
      <rect x="12" y="14" width="104" height="104" rx="22" fill="#101317" />
      <rect
        x="12"
        y="10"
        width="104"
        height="104"
        rx="22"
        fill="url(#sp-tile)"
        stroke="url(#sp-rim)"
        strokeWidth="2"
      />
      <g stroke="#ffffff" strokeOpacity="0.06" strokeWidth="1">
        <line x1="24" y1="38" x2="104" y2="38" />
        <line x1="24" y1="62" x2="104" y2="62" />
        <line x1="24" y1="86" x2="104" y2="86" />
        <line x1="62" y1="22" x2="62" y2="102" />
        <line x1="84" y1="22" x2="84" y2="102" />
      </g>
      <rect x="24" y="34" width="28" height="56" rx="5" fill="#13161b" />
      <polygon points="24,34 33,34 24,43" fill="#34d399" clipPath="url(#sp-idc-clip)" />
      <rect
        x="24"
        y="34"
        width="28"
        height="56"
        rx="5"
        fill="none"
        stroke="#56606d"
        strokeWidth="1.75"
      />
      <g fill="#d1a84b">
        <rect x="30" y="42" width="6" height="6" rx="1.2" />
        <rect x="40" y="42" width="6" height="6" rx="1.2" />
        <rect x="30" y="59" width="6" height="6" rx="1.2" />
        <rect x="40" y="59" width="6" height="6" rx="1.2" />
        <rect x="30" y="76" width="6" height="6" rx="1.2" />
        <rect x="40" y="76" width="6" height="6" rx="1.2" />
      </g>
      <path
        d="M 52 62 L 62 62 L 62 41 L 76 41 L 76 83 L 89 83 L 89 62 L 96 62"
        fill="none"
        stroke="#34d399"
        strokeWidth="4.5"
        strokeLinecap="butt"
        strokeLinejoin="miter"
      />
      <circle cx="100" cy="62" r="5" fill="#1c2026" stroke="#34d399" strokeWidth="3.2" />
    </svg>
  );
}
