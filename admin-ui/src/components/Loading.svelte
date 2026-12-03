<script lang="ts">
  let { label = "Wird geladen …" }: { label?: string } = $props();
</script>

<div class="loading" aria-busy="true">
  <span class="spinner"></span>
  <span>{label}</span>
</div>
