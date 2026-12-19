// Shared 24px line icons for the desktop renderer.
// Icon names describe the control or status they represent.
const paths: Record<string, string> = {
  settings: "M4 7h8m4 0h4M4 17h4m4 0h8",
  chevron: "m9 6 6 6-6 6",
  close: "M6 6l12 12M18 6 6 18",
  plus: "M12 5v14M5 12h14",
  terminal: "m5 8 4 4-4 4m6 0h8",
  check: "M5 12.5l4.2 4.2L19 7.5",
  alert: "M12 8v4.5",
  waiting: "M12 7.5V12l3 1.8",
  done: "M8.5 12.5l2.2 2.2L15.5 9.8",
  canceled: "M9.2 9.2l5.6 5.6m0-5.6-5.6 5.6",
  attach: "m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l9.19-9.19a4 4 0 0 1 5.66 5.66l-9.2 9.19a2 2 0 0 1-2.83-2.83l8.49-8.48",
  send: "M12 19V5m-6 6 6-6 6 6",
  reply: "M9 14 4 9l5-5M4 9h10.5a5.5 5.5 0 0 1 0 11H13",
  spinner: "M12 3a9 9 0 0 1 8.46 5.92",
  expand: "M8 3H5a2 2 0 0 0-2 2v3m18 0V5a2 2 0 0 0-2-2h-3m0 18h3a2 2 0 0 0 2-2v-3M3 16v3a2 2 0 0 0 2 2h3",
  collapse: "M8 3v3a2 2 0 0 1-2 2H3m18 0h-3a2 2 0 0 1-2-2V3m0 18v-3a2 2 0 0 1 2-2h3M3 16h3a2 2 0 0 1 2 2v3",
  reset: "M3 12a9 9 0 1 0 3-6.7L3 8m0-5v5h5",
  menu: "M4 7h16M4 12h16M4 17h16",
  project: "M3.5 7.5a2 2 0 0 1 2-2h4.2l1.8 2H18.5a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z",
  phone: "M8 3h8a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zm4 15h.01",
  cpu: "M9 9h6v6H9zm-3-3h12a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1zm3-3v3m6-3v3M9 18v3m6-3v3M3 9h3m-3 6h3m12-6h3m-3 6h3",
  pulse: "M3 12h4l2.5-6 5 12 2.5-6H21",
  clock: "M12 7v5l3 2",
  edit: "M12 20h9M16.5 3.5a2.12 2.12 0 1 1 3 3L7 19l-4 1 1-4Z",
  "arrow-up": "M12 19V5m-5 5 5-5 5 5",
  "arrow-down": "M12 5v14m-5-5 5 5 5-5",
  filter: "M4 6h16M7 12h10M10 18h4",
  layers: "M12 3 3 7.5 12 12l9-4.5L12 3ZM3 12l9 4.5 9-4.5M3 16.5 12 21l9-4.5",
  sidebar: "M4 5a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2zM9 3v18",
  globe: "M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18",
};
const fills: Record<string, string> = {
  progress: "M12 6.5a5.5 5.5 0 0 1 0 11Z",
  stop: "M7 7h10v10H7Z",
};
const circles: Record<string, [number, number, number][]> = {
  settings: [[14, 7, 2], [10, 17, 2]],
  alert: [[12, 12, 9]],
  todo: [[12, 12, 9]],
  progress: [[12, 12, 9]],
  waiting: [[12, 12, 9]],
  done: [[12, 12, 9]],
  canceled: [[12, 12, 9]],
  clock: [[12, 12, 9]],
  globe: [[12, 12, 9]],
};
const dots: Record<string, [number, number, number][]> = {
  alert: [[12, 16, 1]],
  more: [[5, 12, 1.4], [12, 12, 1.4], [19, 12, 1.4]],
  grip: [[9, 6, 1.3], [15, 6, 1.3], [9, 12, 1.3], [15, 12, 1.3], [9, 18, 1.3], [15, 18, 1.3]],
};

export type IconName =
  | "settings" | "chevron" | "close" | "plus" | "terminal"
  | "check" | "alert" | "more" | "todo" | "progress" | "waiting"
  | "done" | "canceled" | "attach" | "send" | "reply" | "spinner"
  | "expand" | "collapse" | "reset" | "menu" | "project"
  | "phone" | "cpu" | "pulse" | "clock" | "edit"
  | "stop" | "grip" | "arrow-up" | "arrow-down" | "filter" | "layers" | "sidebar" | "globe";

function syncSpinner(node: SVGSVGElement | null) {
  node?.getAnimations().forEach((animation) => { animation.startTime = 0; });
}

export function Icon({ name, size = 16, className }: { name: IconName | string; size?: number; className?: string }) {
  return <svg ref={name === "spinner" ? syncSpinner : undefined} onAnimationStart={name === "spinner" ? (event) => syncSpinner(event.currentTarget) : undefined}
    className={className} viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor"
    strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    {name === "spinner" && <circle cx={12} cy={12} r={9} opacity={0.22} />}
    {paths[name] && <path d={paths[name]} />}
    {fills[name] && <path d={fills[name]} fill="currentColor" stroke="none" />}
    {circles[name]?.map(([cx, cy, r]) => <circle key={`${cx},${cy}`} cx={cx} cy={cy} r={r} />)}
    {dots[name]?.map(([cx, cy, r]) => <circle key={`d-${cx},${cy}`} cx={cx} cy={cy} r={r} fill="currentColor" stroke="none" />)}
  </svg>;
}
