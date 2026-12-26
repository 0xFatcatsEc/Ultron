interface BrandMarkProps {
  className?: string;
  size?: number;
}

export function BrandMark({ className, size = 38 }: BrandMarkProps) {
  return (
    <svg
      aria-hidden="true"
      className={className}
      width={size}
      height={size}
      viewBox="0 0 64 64"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
    >
      <defs>
        <radialGradient id="brand-bg" cx="50%" cy="40%" r="72%">
          <stop offset="0" stopColor="#32140c" />
          <stop offset="0.6" stopColor="#130c0a" />
          <stop offset="1" stopColor="#080606" />
        </radialGradient>
        <radialGradient id="brand-orb" cx="40%" cy="36%" r="70%">
          <stop offset="0" stopColor="#fff5dc" />
          <stop offset="0.28" stopColor="#ffb45f" />
          <stop offset="0.58" stopColor="#ff5a2b" />
          <stop offset="0.86" stopColor="#b31d15" />
          <stop offset="1" stopColor="#4b0d0b" />
        </radialGradient>
      </defs>
      <rect width="64" height="64" rx="14" fill="url(#brand-bg)" />
      <ellipse
        cx="32"
        cy="32"
        rx="25"
        ry="9"
        stroke="#ffb174"
        strokeOpacity="0.55"
        strokeWidth="1"
        transform="rotate(-24 32 32)"
      />
      <circle cx="32" cy="32" r="16.5" fill="url(#brand-orb)" />
      <path
        d="M32 18.5c4.8 4.5 7.6 9.2 7.6 14.8 0 6.2-3.4 10.9-7.6 14.5-4.2-3.6-7.6-8.3-7.6-14.5 0-5.6 2.8-10.3 7.6-14.8Z"
        fill="#fff1d2"
        fillOpacity="0.22"
      />
      <circle cx="27.5" cy="27.5" r="4.2" fill="#fff8e9" fillOpacity="0.42" />
      <circle cx="52" cy="17" r="1.6" fill="#ffc27d" />
      <circle cx="11" cy="42" r="1.2" fill="#ff8b67" />
    </svg>
  );
}
