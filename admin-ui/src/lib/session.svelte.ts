// Globaler Sitzungszustand: Meta-Infos und angemeldeter Admin.

import { api, onUnauthorized, type Admin, type Meta } from "./api";
import { router } from "./router.svelte";

export const session = $state<{
  meta: Meta | null;
  admin: Admin | null;
  ready: boolean;
  bootError: string | null;
}>({ meta: null, admin: null, ready: false, bootError: null });

export async function boot(): Promise<void> {
  onUnauthorized(() => {
    if (!session.admin) return;
    session.admin = null;
    redirectToLogin();
  });
  try {
    session.meta = await api.meta();
  } catch (err) {
    session.bootError = err instanceof Error ? err.message : String(err);
    session.ready = true;
    return;
  }
  try {
    session.admin = (await api.auth.me()).admin;
  } catch {
    session.admin = null;
  }
  session.ready = true;
  if (!session.admin && router.path !== "/login") redirectToLogin();
  if (session.admin && router.path === "/login") void router.navigate("/", { replace: true, force: true });
}

export function redirectToLogin(): void {
  const next = router.path !== "/login" ? router.path + router.search : "";
  const qs = next && next !== "/" ? "?next=" + encodeURIComponent(next) : "";
  void router.navigate("/login" + qs, { replace: true, force: true });
}

export async function refreshMeta(): Promise<void> {
  try {
    session.meta = await api.meta();
  } catch {
    /* bleibt beim alten Stand */
  }
}

export async function logout(): Promise<void> {
  try {
    await api.auth.logout();
  } catch {
    /* Sitzung ist ohnehin weg */
  }
  session.admin = null;
  void router.navigate("/login", { replace: true, force: true });
}
