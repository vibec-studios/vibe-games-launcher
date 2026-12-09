<script lang="ts">
  import type { Visibility } from "../lib/api";

  let { visibility }: { visibility: Visibility } = $props();

  const INFO: Record<Visibility, { label: string; cls: string }> = {
    public: { label: "Öffentlich", cls: "badge-success" },
    hidden: { label: "Versteckt", cls: "badge-warning" },
    draft: { label: "Entwurf", cls: "" },
    early_access: { label: "Early Access", cls: "badge-accent" },
  };
  const info = $derived(INFO[visibility] ?? { label: visibility, cls: "" });
</script>

<span class="badge {info.cls}"><span class="dot"></span>{info.label}</span>
