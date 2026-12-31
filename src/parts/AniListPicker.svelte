<!-- Lets the reader say which AniList title a manga is. -->
<script lang="ts">
  import { untrack } from "svelte";
  import { api, type AniListCandidate } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import { i18n, t, type Key } from "../lib/i18n.svelte";
  import Cover from "./Cover.svelte";
  import Modal from "./Modal.svelte";

  let { manga, title, change = false, onclose }: { manga: number; title: string; change?: boolean; onclose: () => void } = $props();
  let text = $state(untrack(() => title));
  let found = $state<AniListCandidate[] | null>(null);
  let busy = $state(false);

  async function search() {
    if (!text.trim() || busy) return;
    busy = true;
    try {
      found = (await api.anilistSearch(text)).filter((c) => !(app.hideAdult && c.adult));
    } catch (e) {
      app.fail(e);
    } finally {
      busy = false;
    }
  }
  search();

  async function done(work: Promise<unknown>) {
    try {
      await work;
      onclose();
    } catch (e) {
      app.fail(e);
    }
  }
  const about = (c: AniListCandidate) => {
    const format = `format_${c.format}`;
    return [i18n.has(format) ? t(format as Key) : "", c.year ?? "", c.author].filter(Boolean).join(" · ");
  };
</script>

<Modal title={t("anilistChooseTitle")} {onclose} width={560} footer={change ? footer : undefined}>
  <form
    onsubmit={(e) => {
      e.preventDefault();
      search();
    }}
  >
    <input type="search" bind:value={text} aria-label={t("anilistSearch")} dir="auto" />
    <button type="submit" disabled={busy || !text.trim()}>{t("search")}</button>
  </form>
  {#if change}<p class="soft small">{t("anilistChangeText")}</p>{/if}
  <div class="found" aria-busy={busy}>
    {#each found ?? [] as c (c.id)}
      <button class="plain" onclick={() => done(api.anilistChoose(manga, c.id, c.title))}>
        <span class="thumb"><Cover cover={null} src={c.cover} title={c.title} /></span>
        <span class="text">
          <span class="oneline" dir="auto">{c.title}</span>
          {#if c.other_title}<small class="soft oneline" dir="auto">{c.other_title}</small>{/if}
          <small class="soft oneline">{about(c)}</small>
        </span>
      </button>
    {:else}
      {#if found}<p class="soft none">{t("nothingHere")}. {t("tryAnotherSearch")}</p>{/if}
    {/each}
  </div>
</Modal>
{#snippet footer()}
  <button onclick={() => done(api.anilistSetSending(manga, false))}>{t("anilistStop")}</button>
{/snippet}

<style>
  form {
    display: flex;
    gap: 10px;
    margin-bottom: 10px;
  }
  input {
    flex: 1;
    min-width: 0;
  }
  .found {
    min-height: 300px;
    margin: 0 -10px;
  }
  .found[aria-busy="true"] {
    opacity: 0.5;
  }
  .found button {
    display: flex;
    justify-content: flex-start;
    gap: 14px;
    width: 100%;
    padding: 8px 10px;
    text-align: start;
  }
  .thumb {
    width: 44px;
    flex: none;
  }
  .text {
    min-width: 0;
  }
  .text > * {
    display: block;
  }
  .none {
    padding: 40px 10px;
    text-align: center;
  }
</style>
