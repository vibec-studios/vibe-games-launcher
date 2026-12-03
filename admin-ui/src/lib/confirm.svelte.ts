// Globaler Bestätigungsdialog (siehe components/ConfirmHost.svelte).

export interface ConfirmOptions {
  title: string;
  message?: string;
  confirmLabel?: string;
  cancelLabel?: string;
  danger?: boolean;
  /** Wenn gesetzt, muss dieser Text eingetippt werden, bevor bestätigt werden kann. */
  requireText?: string;
}

interface PendingConfirm extends ConfirmOptions {
  resolve: (ok: boolean) => void;
}

export const confirmState = $state<{ current: PendingConfirm | null }>({ current: null });

export function confirmDialog(options: ConfirmOptions): Promise<boolean> {
  confirmState.current?.resolve(false);
  return new Promise((resolve) => {
    confirmState.current = { ...options, resolve };
  });
}

export function settleConfirm(ok: boolean): void {
  const current = confirmState.current;
  confirmState.current = null;
  current?.resolve(ok);
}
