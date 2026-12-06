// Minimal stroke icons (16–20 px). Inline SVG keeps the bundle dependency-free
// and the icons crisp on both themes.

import type { ReactNode } from 'react'

const PATHS: Record<string, ReactNode> = {
  home: (
    <>
      <path d="M3 9.5 12 3l9 6.5" />
      <path d="M5.5 9v11h13V9" />
    </>
  ),
  restore: (
    <>
      <path d="M3.5 12a8.5 8.5 0 1 0 2.6-6.1" />
      <path d="M3.5 4.5V9H8" />
      <path d="M12 8v4.5l3 1.8" />
    </>
  ),
  device: (
    <>
      <rect x="3" y="6" width="18" height="12" rx="2" />
      <circle cx="16.5" cy="12" r="1.2" />
      <path d="M3 10h13" />
    </>
  ),
  tools: (
    <>
      <path d="M14.5 4.5a4 4 0 0 1 5 5L9 20l-5-5L14.5 4.5Z" />
      <path d="M6.5 9.5 3 6l3-3 3.5 3.5" />
    </>
  ),
  backup: (
    <>
      <rect x="3" y="4" width="18" height="6" rx="1.5" />
      <path d="M5 10v9a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-9" />
      <path d="M10 14h4" />
    </>
  ),
  history: (
    <>
      <circle cx="12" cy="12" r="8.5" />
      <path d="M12 7.5V12l3 1.8" />
    </>
  ),
  settings: (
    <>
      <path d="M4 7h9" />
      <path d="M17 7h3" />
      <circle cx="15" cy="7" r="2" />
      <path d="M4 17h3" />
      <path d="M11 17h9" />
      <circle cx="9" cy="17" r="2" />
    </>
  ),
  shield: (
    <>
      <path d="M12 3 20 6v6c0 4.5-3.2 7.6-8 9-4.8-1.4-8-4.5-8-9V6l8-3Z" />
      <path d="m8.8 12 2.2 2.2 4.2-4.4" />
    </>
  ),
}

export function Icon({ name, size = 18 }: { name: keyof typeof PATHS | string; size?: number }) {
  const content = PATHS[name] ?? PATHS.home
  return (
    <svg
      className="nav-icon"
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.7"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      {content}
    </svg>
  )
}
