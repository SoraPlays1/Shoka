<script lang="ts">
  import type { GenreGroup } from "../lib/api";
  import { findGenre } from "../lib/genres";
  import { i18n, t } from "../lib/i18n.svelte";

  let { groups, genre, onpick }: { groups: GenreGroup[]; genre: string; onpick: (genre: string) => void } = $props();
  const listed = $derived(findGenre(groups, genre));
</script>

{#snippet options(genres: string[])}
  {#each genres.toSorted((a, b) => a.localeCompare(b, i18n.lang)) as g}<option value={g}>{g}</option>{/each}
{/snippet}

{#if groups.length || genre}
  <select value={listed ?? genre} onchange={(e) => onpick(e.currentTarget.value)} aria-label={t("genre")}>
    <option value="">{t("allGenres")}</option>
    {#if genre && !listed}<option value={genre}>{genre}</option>{/if}
    {#each groups as g}
      {#if groups.length > 1}<optgroup label={g.name}>{@render options(g.genres)}</optgroup>{:else}{@render options(g.genres)}{/if}
    {/each}
  </select>
{/if}

<style>
  select {
    max-width: 220px;
  }
</style>
