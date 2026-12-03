// Kurze Hinweise unten rechts.

import { errorMessage } from "./api";

export interface Toast {
  id: number;
  kind: "success" | "error" | "info";
  message: string;
}

export const toasts = $state<{ items: Toast[] }>({ items: [] });

let nextId = 1;

function push(kind: Toast["kind"], message: string, timeout: number): void {
  const id = nextId++;
  toasts.items.push({ id, kind, message });
  if (toasts.items.length > 4) toasts.items.shift();
  window.setTimeout(() => dismissToast(id), timeout);
}

export function dismissToast(id: number): void {
  const i = toasts.items.findIndex((t) => t.id === id);
  if (i >= 0) toasts.items.splice(i, 1);
}

export const toast = {
  success: (message: string) => push("success", message, 3500),
  info: (message: string) => push("info", message, 4500),
  error: (err: unknown) => push("error", typeof err === "string" ? err : errorMessage(err), 7000),
};
