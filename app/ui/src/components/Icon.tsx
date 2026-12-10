// Shared 24px line icons for the desktop renderer.
// Icon names describe the control or status they represent.
const paths: Record<string, string> = {
  settings: "M4 7h8m4 0h4M4 17h4m4 0h8",
  chevron: "m9 6 6 6-6 6",
  alert: "M12 8v5M12 16h.01",
  progress: "M12 3a9 9 0 1 1-6.36 2.64",
  waiting: "M8 12h8",
  done: "M8.5 12.5l2.2 2.2L15.5 9.8",
  attach: "m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l9.19-9.19a4 4 0 0 1 5.66 5.66l-9.2 9.19a2 2 0 0 1-2.83-2.83l8.49-8.48",
  send: "M12 19V5m-6 6 6-6 6 6",
  reply: "M9 14 4 9l5-5M4 9h10.5a5.5 5.5 0 0 1 0 11H13",
  spinner: "M12 3a9 9 0 0 1 9 9",
};
const circles: Record<string, [number, number, number][]> = {
  settings: [[14, 7, 2], [10, 17, 2]],
  alert: [[12, 12, 9]],
  more: [[5, 12, 1.5], [12, 12, 1.5], [19, 12, 1.5]],
  waiting: [[12, 12, 9]],
  done: [[12, 12, 9]],
};

export function Icon({ name, size = 16 }: { name: string; size?: number }) {
  return <svg viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor"
    strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    {name === "spinner" && <circle cx={12} cy={12} r={9} opacity={0.24} />}
    {paths[name] && <path d={paths[name]} />}
    {circles[name]?.map(([cx, cy, r]) => <circle key={`${cx},${cy}`} cx={cx} cy={cy} r={r} />)}
  </svg>;
}
