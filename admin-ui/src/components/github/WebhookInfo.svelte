<script lang="ts">
  import Icon from "../Icon.svelte";
  import CopyButton from "../CopyButton.svelte";
  import { api } from "../../lib/api";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";

  const settings = new Resource(() => api.settings.get());
  const gh = $derived(session.meta?.features.github);
</script>

<section class="card stack">
  <div class="row-between">
    <h3 class="section-title">Automatischer Import</h3>
    <div class="row">
      {#if gh?.tokenConfigured}
        <span class="badge badge-success"><span class="dot"></span>Token hinterlegt</span>
      {:else}
        <span class="badge badge-warning"><span class="dot"></span>Kein Token</span>
      {/if}
      {#if gh?.webhookConfigured}
        <span class="badge badge-success"><span class="dot"></span>Webhook-Secret gesetzt</span>
      {:else}
        <span class="badge"><span class="dot"></span>Kein Webhook-Secret</span>
      {/if}
    </div>
  </div>

  {#if !gh?.tokenConfigured}
    <div class="alert alert-info">
      <Icon name="info" />
      <span>
        Ohne <code>GITHUB_TOKEN</code> auf dem Server funktionieren nur öffentliche Repositories, und GitHub erlaubt nur
        wenige Abfragen pro Stunde.
      </span>
    </div>
  {/if}

  <p class="small muted">
    Verknüpfungen mit Auto-Import fragt der Server alle {gh?.pollMinutes ?? 10} Minuten ab. Schneller geht es mit einem
    Webhook: in GitHub unter <em>Settings → Webhooks</em> die folgende Adresse eintragen, Content-Type
    <code>application/json</code>, Ereignis <em>Releases</em>, Secret = <code>GITHUB_WEBHOOK_SECRET</code> des Servers.
  </p>
  {#if settings.data?.webhookUrl}
    <div class="secret-box">
      <code>{settings.data.webhookUrl}</code>
      <CopyButton text={settings.data.webhookUrl} label="Webhook-URL kopieren" />
    </div>
  {:else if settings.error}
    <p class="small danger-text">Die Webhook-URL konnte nicht geladen werden.</p>
  {/if}
  {#if !gh?.webhookConfigured}
    <p class="xsmall faint">Ohne gesetztes <code>GITHUB_WEBHOOK_SECRET</code> nimmt der Server keine Webhooks an.</p>
  {/if}
</section>
