// Zahl der offenen Early-Access-Anfragen (für das Abzeichen in der Navigation).

import { api } from "./api";

export const earlyAccess = $state<{ pending: number }>({ pending: 0 });

export async function refreshEarlyAccessPending(): Promise<void> {
  try {
    earlyAccess.pending = (await api.earlyAccess.list()).pending;
  } catch {
    /* bleibt beim alten Stand */
  }
}
