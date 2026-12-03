// Launcher-Selbstupdate über tauri-plugin-updater (signierte GitHub-Releases).
import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { errorMessage } from "./api";

type Status = "idle" | "checking" | "current" | "available" | "downloading" | "error";

class LauncherUpdater {
  status = $state<Status>("idle");
  version = $state<string | null>(null);
  notes = $state<string | null>(null);
  error = $state<string | null>(null);
  progress = $state(0);
  #update: Update | null = null;

  async check(silent = false) {
    if (this.status === "checking" || this.status === "downloading") return;
    this.status = "checking";
    this.error = null;
    try {
      const u = await check({ timeout: 20000 });
      this.#update = u;
      if (u) {
        this.status = "available";
        this.version = u.version;
        this.notes = u.body ?? null;
      } else {
        this.status = "current";
      }
    } catch (e) {
      this.status = silent ? "idle" : "error";
      this.error = errorMessage(e);
    }
  }

  async install() {
    if (!this.#update) return;
    this.status = "downloading";
    this.progress = 0;
    let total = 0;
    let done = 0;
    try {
      await this.#update.downloadAndInstall((ev) => {
        if (ev.event === "Started") total = ev.data.contentLength ?? 0;
        if (ev.event === "Progress") {
          done += ev.data.chunkLength;
          this.progress = total ? Math.min(100, (done / total) * 100) : 0;
        }
      });
      await relaunch();
    } catch (e) {
      this.status = "error";
      this.error = errorMessage(e);
    }
  }
}

export const updater = new LauncherUpdater();
