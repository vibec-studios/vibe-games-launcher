// Plattform-IDs laut PROTOCOL.md §3 „Builds“.

export interface PlatformInfo {
  id: string;
  label: string;
  short: string;
}

export const PLATFORMS: PlatformInfo[] = [
  { id: "windows-x86_64", label: "Windows (x64)", short: "Win x64" },
  { id: "windows-aarch64", label: "Windows (ARM64)", short: "Win ARM" },
  { id: "linux-x86_64", label: "Linux (x64)", short: "Linux x64" },
  { id: "linux-aarch64", label: "Linux (ARM64)", short: "Linux ARM" },
  { id: "macos-x86_64", label: "macOS (Intel)", short: "Mac Intel" },
  { id: "macos-aarch64", label: "macOS (Apple Silicon)", short: "Mac ARM" },
  { id: "macos-universal", label: "macOS (Universal)", short: "Mac Univ." },
  { id: "any", label: "Alle Plattformen", short: "Alle" },
];

const byId = new Map(PLATFORMS.map((p) => [p.id, p]));

export function platformLabel(id: string): string {
  return byId.get(id)?.label ?? id;
}

export function platformShort(id: string): string {
  return byId.get(id)?.short ?? id;
}

export const CHANNEL_LABELS: Record<string, string> = {
  stable: "Stabil",
  beta: "Beta",
};

export function channelLabel(channel: string): string {
  return CHANNEL_LABELS[channel] ?? channel;
}
