<script lang="ts">
  let {
    checked = $bindable(false),
    label,
    description,
    disabled = false,
    onchange,
  }: {
    checked?: boolean;
    label: string;
    description?: string;
    disabled?: boolean;
    onchange?: (checked: boolean) => void;
  } = $props();
</script>

<label class="switch">
  <input type="checkbox" role="switch" bind:checked {disabled} onchange={() => onchange?.(checked)} />
  <span>
    <span>{label}</span>
    {#if description}<small class="hint" style:display="block">{description}</small>{/if}
  </span>
</label>
