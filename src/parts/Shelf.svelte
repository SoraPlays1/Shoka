<!-- Covers standing on shelves: every row lines up along its bottom edge, on a plank. -->
<script lang="ts" generics="T">
  import type { Snippet } from "svelte";

  let { items, key, item, size = 148 }: { items: T[]; key: (item: T) => string | number; item: Snippet<[T]>; size?: number } = $props();
</script>

<div class="shelf" style:--size="{size}px">
  {#each items as entry (key(entry))}
    {@render item(entry)}
  {/each}
</div>

<style>
  .shelf {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(var(--size), 1fr));
    align-items: start;
    row-gap: 26px;
  }
</style>
