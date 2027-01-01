<script lang="ts">
  import { api, type HistoryEntry } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import { ask } from "../lib/ask.svelte";
  import { i18n, t } from "../lib/i18n.svelte";
  import { place } from "../lib/places.svelte";
  import Cover from "../parts/Cover.svelte";
  import Empty from "../parts/Empty.svelte";
  import Icon from "../parts/Icon.svelte";

  let entries = $state<HistoryEntry[] | null>(null);
  const load = () => api.history().then((h) => (entries = h)).catch((e) => app.fail(e));
  load();
  const ready = $derived(!!entries?.length);
  const days = $derived(Object.entries(Object.groupBy(entries ?? [], (h) => i18n.day(h.read_at))));

  const read = (h: HistoryEntry) => app.go(h.kind === "manga" ? { page: "read-manga", manga: h.item_id, chapter: h.chapter_id! } : { page: `read-${h.kind}`, id: h.item_id });
  async function clear() {
    if (await ask({ title: t("clearHistory"), text: t("clearHistoryText"), yes: t("clear"), danger: true })) api.deleteHistory(null).then(load, (e) => app.fail(e));
  }
</script>

<div class="page" {@attach place(ready)}>
  <div class="bar">
    <h1>{t("history")}</h1>
    {#if entries?.length}<button onclick={clear}>{t("clearHistory")}</button>{/if}
  </div>
  {#each days as [day, list] (day)}
    <h2 class="day">{day}</h2>
    <div class="rows">
      {#each list ?? [] as h (h.id)}
        <div class="row">
          <button class="plain grow entry" onclick={() => read(h)}>
            <span class="thumb"><Cover cover={h.cover} title={h.title} /></span>
            <span class="text"><span class="oneline" dir="auto">{h.title}</span><small class="soft oneline" dir="auto">{h.detail}</small></span>
            <small class="soft">{h.percent >= 1 ? t("finished") : t("percentRead", { n: Math.max(1, Math.round(h.percent * 100)) })}</small>
          </button>
          <button class="plain icon" onclick={() => api.deleteHistory(h.id).then(load, (e) => app.fail(e))} title={t("removeFromHistory")} aria-label={t("removeFromHistory")}><Icon name="close" size={16} /></button>
        </div>
      {/each}
    </div>
  {:else}
    {#if entries}<Empty title={t("noHistory")} text={t("noHistoryText")} />{/if}
  {/each}
</div>

<style>
  .entry {
    justify-content: flex-start;
    gap: 14px;
    padding: 4px 8px;
    text-align: start;
  }
  .thumb {
    width: 38px;
    flex: none;
  }
  .text {
    flex: 1;
    min-width: 0;
  }
  .text > * {
    display: block;
  }
</style>
