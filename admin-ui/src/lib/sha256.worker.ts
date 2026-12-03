// Web-Worker: inkrementelles SHA-256, damit große Dateien die Oberfläche nicht blockieren.

import { sha256 } from "@noble/hashes/sha2.js";
import { bytesToHex } from "@noble/hashes/utils.js";

type Request =
  | { id: number; type: "update"; data: ArrayBuffer }
  | { id: number; type: "digest" }
  | { id: number; type: "reset" };

let hash = sha256.create();

self.onmessage = (event: MessageEvent<Request>) => {
  const msg = event.data;
  try {
    if (msg.type === "update") {
      hash.update(new Uint8Array(msg.data));
      self.postMessage({ id: msg.id, ok: true });
    } else if (msg.type === "digest") {
      const hex = bytesToHex(hash.digest());
      hash = sha256.create();
      self.postMessage({ id: msg.id, ok: true, hex });
    } else {
      hash = sha256.create();
      self.postMessage({ id: msg.id, ok: true });
    }
  } catch (err) {
    self.postMessage({ id: msg.id, ok: false, error: err instanceof Error ? err.message : String(err) });
  }
};
