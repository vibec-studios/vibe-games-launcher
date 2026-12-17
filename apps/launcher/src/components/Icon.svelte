<script lang="ts" module>
  // Schlichte Strich-Icons (24×24, eigene Pfade).
  const PATHS: Record<string, string> = {
    grid: "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z",
    settings:
      "M12 15.5a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7zM19.4 13.5l1.6 1.2-2 3.4-1.9-.7a7.6 7.6 0 0 1-1.9 1.1L15 20.5h-4l-.2-2a7.6 7.6 0 0 1-1.9-1.1l-1.9.7-2-3.4 1.6-1.2a7.8 7.8 0 0 1 0-3l-1.6-1.2 2-3.4 1.9.7a7.6 7.6 0 0 1 1.9-1.1l.2-2h4l.2 2a7.6 7.6 0 0 1 1.9 1.1l1.9-.7 2 3.4-1.6 1.2a7.8 7.8 0 0 1 0 3z",
    search: "M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM20 20l-4-4",
    download: "M12 4v11M7 10l5 5 5-5M5 20h14",
    play: "M8 5.5v13l10.5-6.5z",
    pause: "M8 5v14M16 5v14",
    x: "M6 6l12 12M18 6L6 18",
    refresh: "M20 11a8 8 0 1 0-2.3 5.7M20 5v6h-6",
    folder: "M3.5 7.5a2 2 0 0 1 2-2h4l2 2.5h7a2 2 0 0 1 2 2v7.5a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z",
    trash: "M4.5 7h15M10 11v6M14 11v6M6 7l1 12.5h10L18 7M9 7V4.5h6V7",
    shield: "M12 3.5l7 2.5v5.5c0 4.3-3 7.8-7 9-4-1.2-7-4.7-7-9V6zM9 12l2 2 4-4",
    sun: "M12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4",
    moon: "M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z",
    monitor: "M3.5 5h17v11h-17zM9 20h6M12 16v4",
    back: "M19 12H5M11 6l-6 6 6 6",
    left: "M15 6l-6 6 6 6",
    right: "M9 6l6 6-6 6",
    check: "M5 12.5l4.5 4.5L19 7.5",
    alert: "M12 8v5M12 16.5v.5M10.3 4.2L2.8 17.5A2 2 0 0 0 4.5 20.5h15a2 2 0 0 0 1.7-3L13.7 4.2a2 2 0 0 0-3.4 0z",
    external: "M14 4h6v6M20 4l-9 9M18 14v4.5a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 4 18.5v-11A1.5 1.5 0 0 1 5.5 6H10",
    plus: "M12 5v14M5 12h14",
    user: "M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM4.5 20a7.5 7.5 0 0 1 15 0",
    key: "M14.5 13.5a5 5 0 1 0-4.6-3.1L3.5 16.8V20.5h3.7l.8-.8v-2h2v-2h2l1.1-1.1a5 5 0 0 0 1.4-1.1zM16.5 7.5h.01",
    logout: "M15 4h3.5A1.5 1.5 0 0 1 20 5.5v13a1.5 1.5 0 0 1-1.5 1.5H15M10 16l4-4-4-4M14 12H4",
    wifiOff: "M3 3l18 18M8.5 16.5a5 5 0 0 1 7 0M5 13a10 10 0 0 1 5-2.8M19 13a10 10 0 0 0-2.3-1.6M2 9.5a15 15 0 0 1 4.5-2.8M22 9.5A15 15 0 0 0 11 6M12 20h.01",
    image: "M4 5h16v14H4zM4 16l5-5 4 4 2-2 5 5M15.5 9.5h.01",
    file: "M6 3.5h8l4 4v13H6zM14 3.5v4h4",
    stop: "M7 7h10v10H7z",
    home: "M4 10.5 12 4l8 6.5V20h-5.5v-5.5h-5V20H4z",
    minimize: "M6 12h12",
    maximize: "M6.5 6.5h11v11h-11z",
    restore: "M8.5 8.5h9v9h-9zM6 15.5V6h9.5",
    sliders: "M4 7h10M18 7h2M4 17h4M12 17h8M14 4.5v5M8 14.5v5",
    palette: "M12 20.5a8.5 8.5 0 1 1 8.5-8.5c0 2.3-1.9 3.5-3.8 3.5H15a1.8 1.8 0 0 0-1.3 3.1c.5.6.2 1.9-1.7 1.9zM7.5 11.5h.01M10 7.5h.01M14.5 7.5h.01M17 11h.01",
    info: "M12 20.5a8.5 8.5 0 1 0 0-17 8.5 8.5 0 0 0 0 17zM12 11v5.5M12 7.8v.2",
    server: "M4.5 4.5h15v6h-15zM4.5 13.5h15v6h-15zM8 7.5h.01M8 16.5h.01",
  };
</script>

<script lang="ts">
  let { name, size = 18, stroke = 1.75 }: { name: keyof typeof PATHS | string; size?: number; stroke?: number } = $props();
  const filled = $derived(name === "play");
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill={filled ? "currentColor" : "none"}
  stroke="currentColor"
  stroke-width={stroke}
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
  focusable="false"
>
  <path d={PATHS[name] ?? ""} />
</svg>
