const PATHS: Record<string, string> = {
  play: "M8 5.5v13l10.5-6.5z",
  pause: "M7 5h3.5v14H7zM13.5 5H17v14h-3.5z",
  next: "M6 5.5v13l9-6.5zM16 5.5h2.5v13H16z",
};
const LINES: Record<string, string> = {
  loud: "M4 9.5v5h3.5L12 18.500V5.500L7.500 9.500zM15 9a4 4 0 0 1 0 6M17.500 6.500a7.500 7.500 0 0 1 0 11",
  low: "M4 9.500v5h3.500L12 18.500V5.500L7.500 9.500zM15 9a4 4 0 0 1 0 6",
  mute: "M4 9.500v5h3.500L12 18.500V5.500L7.500 9.500zM15.500 9.500l5 5M20.500 9.500l-5 5",
  full: "M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5",
  window: "M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5",
  external: "M13 5h6v6M19 5l-8.500 8.500M17 14v5H5V7h5",
};

export function Icon({ name }: { name: string }) {
  const solid = PATHS[name];
  return (
    <svg viewBox="0 0 24 24" width="24" height="24" aria-hidden="true">
      {solid ? (
        <path d={solid} fill="currentColor" />
      ) : (
        <path d={LINES[name]} fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
      )}
    </svg>
  );
}
