<script lang="ts" module>
  import type { BuildFile } from "../lib/api";

  interface TreeNode {
    name: string;
    path: string;
    size: number;
    count: number;
    file: BuildFile | null;
    children: TreeNode[];
  }

  function buildTree(files: BuildFile[]): TreeNode {
    const root: TreeNode = { name: "", path: "", size: 0, count: 0, file: null, children: [] };
    for (const f of files) {
      const parts = f.path.split("/");
      let node = root;
      node.size += f.size;
      node.count++;
      for (let i = 0; i < parts.length; i++) {
        const name = parts[i];
        const path = parts.slice(0, i + 1).join("/");
        const isFile = i === parts.length - 1;
        let child = node.children.find((c) => c.name === name && (c.file !== null) === isFile);
        if (!child) {
          child = { name, path, size: 0, count: 0, file: isFile ? f : null, children: [] };
          node.children.push(child);
        }
        child.size += f.size;
        child.count++;
        node = child;
      }
    }
    const sort = (n: TreeNode) => {
      n.children.sort((a, b) => {
        if ((a.file === null) !== (b.file === null)) return a.file === null ? -1 : 1;
        return a.name.localeCompare(b.name, "de", { numeric: true, sensitivity: "base" });
      });
      n.children.forEach(sort);
    };
    sort(root);
    return root;
  }
</script>

<script lang="ts">
  import Icon from "./Icon.svelte";
  import Hash from "./Hash.svelte";
  import { api } from "../lib/api";
  import { formatBytes, formatNumber } from "../lib/format";

  let { files, executable = null }: { files: BuildFile[]; executable?: string | null } = $props();

  const tree = $derived(buildTree(files));
  let expanded = $state<Record<string, boolean>>({});

  function toggle(path: string) {
    expanded[path] = !expanded[path];
  }

  function setAll(open: boolean) {
    const next: Record<string, boolean> = {};
    const walk = (n: TreeNode) => {
      for (const c of n.children) {
        if (!c.file) {
          next[c.path] = open;
          walk(c);
        }
      }
    };
    walk(tree);
    expanded = next;
  }
</script>

<div class="card-flush">
  <div class="card-header">
    <div class="small muted">
      {formatNumber(tree.count)} Dateien · insgesamt <strong>{formatBytes(tree.size)}</strong>
    </div>
    <div class="row">
      <button type="button" class="btn btn-sm btn-ghost" onclick={() => setAll(true)}>Alle aufklappen</button>
      <button type="button" class="btn btn-sm btn-ghost" onclick={() => setAll(false)}>Alle zuklappen</button>
    </div>
  </div>
  <div class="table-wrap">
    <table class="table">
      <thead>
        <tr>
          <th>Name</th>
          <th class="text-right">Größe</th>
          <th>SHA-256</th>
          <th class="actions-cell"><span class="visually-hidden">Aktionen</span></th>
        </tr>
      </thead>
      <tbody>
        {@render rows(tree, 0)}
      </tbody>
    </table>
  </div>
</div>

{#snippet rows(node: TreeNode, depth: number)}
  {#each node.children as child (child.path + (child.file ? ":f" : ":d"))}
    <tr>
      <td style:padding-left="{16 + depth * 20}px">
        {#if child.file}
          <span class="row nowrap" style:flex-wrap="nowrap">
            <span class="faint" style:width="16px"></span>
            <Icon name={child.path === executable ? "terminal" : "file"} size={15} />
            <span class="truncate" title={child.path}>{child.name}</span>
            {#if child.path === executable}<span class="badge badge-accent">Startdatei</span>{/if}
            {#if child.file.executable}<span class="badge" title="Unix-Ausführbar-Bit gesetzt">+x</span>{/if}
          </span>
        {:else}
          <button
            type="button"
            class="link-btn row nowrap"
            style:color="var(--text)"
            style:flex-wrap="nowrap"
            onclick={() => toggle(child.path)}
            aria-expanded={!!expanded[child.path]}
          >
            <Icon name={expanded[child.path] ? "chevron-down" : "chevron-right"} size={16} />
            <Icon name="folder" size={15} />
            <span>{child.name}</span>
            <span class="xsmall faint">{formatNumber(child.count)}</span>
          </button>
        {/if}
      </td>
      <td class="text-right num nowrap muted">{formatBytes(child.size)}</td>
      <td>
        {#if child.file}<Hash value={child.file.sha256} />{/if}
      </td>
      <td class="actions-cell">
        {#if child.file}
          <a
            class="btn btn-ghost btn-sm btn-icon"
            href={api.blobUrl(child.file.sha256, child.name)}
            download={child.name}
            title="Herunterladen"
            aria-label="{child.name} herunterladen"
          >
            <Icon name="download" size={14} />
          </a>
        {/if}
      </td>
    </tr>
    {#if !child.file && expanded[child.path]}
      {@render rows(child, depth + 1)}
    {/if}
  {/each}
{/snippet}
