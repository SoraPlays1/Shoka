<script lang="ts">
  import { untrack } from "svelte";
  import { api, remoteImageUrl, type BrowseEntry } from "../lib/api";
  import { app, errorText } from "../lib/app.svelte";
  import { t } from "../lib/i18n.svelte";
  import Empty from "../parts/Empty.svelte";
  import Icon from "../parts/Icon.svelte";
  import Shelf from "../parts/Shelf.svelte";
  import ShelfItem from "../parts/ShelfItem.svelte";

  let { id, name, hasLatest, searchFor = "" }: { id: string; name: string; hasLatest: boolean; searchFor?: string } = $props();
  type Kind = "popular" | "latest" | "search";
  let kind = $state<Kind>("popular");
  // Only the search to start with. The page is made anew for each source.
  // svelte-ignore state_referenced_locally
  let query = $state(searchFor);
  let items = $state<BrowseEntry[]>([]);
  let page = $state(0);
  let more = $state(true);
  let loading = $state(false);
  let failed = $state("");
  let ticket = 0;

  async function next() {
    if (loading || !more) return;
    loading = true;
    failed = "";
    const mine = ticket;
    try {
      const result = await api.browse(id, kind, query.trim(), page + 1);
      if (mine !== ticket) return;
      page++;
      const seen = new Set(items.map((i) => i.key));
      items = [...items, ...result.items.filter((i) => !seen.has(i.key) && seen.add(i.key))];
      more = result.has_next && result.items.length > 0;
    } catch (e) {
      if (mine === ticket) failed = errorText(e);
    } finally {
      if (mine === ticket) loading = false;
    }
  }
  function start(which: Kind) {
    ticket++;
    kind = which;
    items = [];
    page = 0;
    more = true;
    loading = false;
    next();
  }
  start(untrack(() => query) ? "search" : "popular");

  async function openManga(item: BrowseEntry) {
    try {
      app.go({ page: "manga-details", id: await api.openSourceManga(id, name, item.key, item.title) });
    } catch (e) {
      app.fail(e);
    }
  }
  const nearEnd = (el: HTMLElement) => {
    const watcher = new IntersectionObserver(([entry]) => entry.isIntersecting && next(), { rootMargin: "600px" });
    watcher.observe(el);
    return () => watcher.disconnect();
  };
</script>

<div class="page">
  <button class="plain back" onclick={() => app.back()}><Icon name="back" flips />{t("back")}</button>
  <div class="bar">
    <h1 dir="auto">{name}</h1>
    <button class={["plain tab", (kind === "popular") && "on"]} onclick={() => start("popular")}>{t("popular")}</button>
    {#if hasLatest}<button class={["plain tab", (kind === "latest") && "on"]} onclick={() => start("latest")}>{t("latest")}</button>{/if}
    <form
      onsubmit={(e) => {
        e.preventDefault();
        start(query.trim() ? "search" : "popular");
      }}
    >
      <input type="search" bind:value={query} placeholder={t("searchSource")} dir="auto" />
      <button class="icon" aria-label={t("search")}><Icon name="search" /></button>
    </form>
  </div>
  {#if items.length}
    <Shelf {items} key={(i) => i.key}>
      {#snippet item(i)}
        <ShelfItem title={i.title} subtitle={i.in_library ? t("inLibrary") : ""} src={i.thumbnail ? remoteImageUrl(i.thumbnail) : null} dim={i.in_library} onopen={() => openManga(i)} />
      {/snippet}
    </Shelf>
  {/if}
  {#if failed}
    <Empty title={t("sourceFailed")} text={failed}><button class="main" onclick={next}>{t("tryAgain")}</button></Empty>
  {:else if loading}
    <div class="wait"><span class="spin"><Icon name="refresh" size={24} /></span></div>
  {:else if more}
    {#key page}<div {@attach nearEnd}></div>{/key}
  {:else if !items.length}
    <Empty title={t("nothingHere")} text={t("tryAnotherSearch")} />
  {/if}
</div>

<style>
  .back {
    margin: -8px 0 8px -10px;
    padding: 5px 10px;
  }
  form {
    display: flex;
    gap: 6px;
  }
  .wait {
    display: grid;
    place-items: center;
    padding: 40px;
  }
</style>
