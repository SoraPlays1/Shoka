<script lang="ts">
  import { coverUrl } from "../lib/api";

  let { cover, title, author = "", src = null }: { cover: string | null; title: string; author?: string; src?: string | null } = $props();
  let failed = $state<string | null>(null);
  const url = $derived(src ?? (cover ? coverUrl(cover) : null));

  // A book without a cover gets a plain one, always in the same colour so it stays recognisable.
  const hue = $derived([...title].reduce((h, c) => (h * 31 + c.codePointAt(0)!) % 360, 7));
</script>

{#if url && failed !== url}
  <img src={url} alt="" loading="lazy" draggable="false" onerror={() => (failed = url)} />
{:else}
  <div class="made" style:--hue={hue}>
    <b dir="auto">{title}</b>
    <span dir="auto">{author}</span>
  </div>
{/if}

<style>
  img {
    display: block;
    max-width: 100%;
    max-height: 100%;
    border-radius: 3px;
    box-shadow: var(--shade);
  }
  .made {
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    width: 100%;
    max-height: 100%;
    aspect-ratio: 2 / 3;
    padding: 12% 10% 9%;
    border-radius: 3px;
    border-inline-start: 5px solid hsl(var(--hue) 34% 22%);
    background: hsl(var(--hue) 32% 32%);
    color: #fbf8f2;
    box-shadow: var(--shade);
    overflow: hidden;
    container-type: inline-size;
  }
  b {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 5;
    line-clamp: 5;
    overflow: hidden;
    font-size: clamp(9px, 12.5cqi, 26px);
    font-weight: 600;
    line-height: 1.25;
    overflow-wrap: anywhere;
  }
  span {
    overflow: hidden;
    font-size: clamp(8px, 9cqi, 16px);
    opacity: 0.85;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
