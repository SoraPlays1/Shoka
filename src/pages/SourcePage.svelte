<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import { api, remoteImageUrl, type BrowseEntry } from "../lib/api";
  import { app, errorText, siteOf } from "../lib/app.svelte";
  import { t } from "../lib/i18n.svelte";
  import { sift } from "../lib/sift";
  import Empty from "../parts/Empty.svelte";
  import Icon from "../parts/Icon.svelte";
  import Shelf from "../parts/Shelf.svelte";
  import ShelfItem from "../parts/ShelfItem.svelte";
  import SiteCheck from "../parts/SiteCheck.svelte";

  /** How many titles to look at before waiting for the reader to scroll. */
  const STEP = 12;
  /** After this many steps without anything to show, the reader decides whether to go on. */
  const DRY = 3;

  let { id, name, hasLatest, searchFor = "" }: { id: string; name: string; hasLatest: boolean; searchFor?: string } = $props();
  type Kind = "popular" | "latest" | "search";
  let kind = $state<Kind>("popular");
  // Only the search to start with. The page is made anew for each source.
  // svelte-ignore state_referenced_locally
  let query = $state(searchFor);
  let items = $state<BrowseEntry[]>([]);
  /** Titles from the last page that haven't been gone through yet. */
  let queue = $state.raw<BrowseEntry[]>([]);
  let page = 0;
  let steps = $state(0);
  let dry = $state(0);
  let more = $state(true);
  let loading = $state(false);
  let failed = $state("");
  let site = $state("");
  let unsaid = $state(0);
  let unchecked = $state.raw<BrowseEntry[]>([]);
  let seen = new Set<string>();
  let ticket = 0;
  onDestroy(() => ticket++);

  async function next() {
    if (loading || !(more || queue.length)) return;
    loading = true;
    failed = site = "";
    const mine = ticket;
    const stopped = () => mine !== ticket;
    const before = items.length;
    try {
      if (!queue.length) {
        const result = await api.browse(id, kind, query.trim(), page + 1);
        if (stopped()) return;
        page++;
        more = result.has_next;
        unsaid += result.unsaid;
        queue = result.items.filter((i) => !seen.has(i.key) && seen.add(i.key));
      }
      const result = await sift(queue, (i) => api.lookAt(id, i), (i) => items.push(i), { wanted: STEP, stopped, fatal: (e) => !!siteOf(e) });
      if (stopped()) return;
      queue = result.rest;
      unsaid += result.unsaid;
      unchecked = [...unchecked, ...result.failed];
      if (result.error) throw result.error;
    } catch (e) {
      if (stopped()) return;
      site = siteOf(e);
      failed = errorText(e);
    } finally {
      if (!stopped()) {
        loading = false;
        dry = items.length > before ? 0 : dry + 1;
        steps++;
      }
    }
  }
  function start(which: Kind) {
    ticket++;
    kind = which;
    items = [];
    queue = [];
    unchecked = [];
    seen = new Set();
    unsaid = page = dry = 0;
    more = true;
    loading = false;
    next();
  }
  function checkAgain() {
    queue = [...unchecked, ...queue];
    unchecked = [];
    next();
  }
  function goOn() {
    dry = 0;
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
  {#if app.hideAdult}
    <p class="soft small note">
      {t("adultLeftOut")}
      {#if unsaid}{t("adultUnsaid", { n: unsaid })}{/if}
      <button class="plain small" onclick={() => app.go({ page: "settings" })}>{t("settings")}</button>
    </p>
  {/if}
  {#if items.length}
    <Shelf {items} key={(i) => i.key}>
      {#snippet item(i)}
        <ShelfItem title={i.title} subtitle={i.in_library ? t("inLibrary") : ""} src={i.thumbnail ? remoteImageUrl(i.thumbnail) : null} dim={i.in_library} onopen={() => openManga(i)} />
      {/snippet}
    </Shelf>
  {/if}
  {#if unchecked.length && !loading}
    <p class="soft small note">{t("adultUnchecked", { n: unchecked.length })} <button class="plain small" onclick={checkAgain}>{t("tryAgain")}</button></p>
  {/if}
  {#if site}
    <SiteCheck {site} onpassed={next} />
  {:else if failed}
    <Empty title={t("sourceFailed")} text={failed}><button class="main" onclick={next}>{t("tryAgain")}</button></Empty>
  {:else if loading}
    <div class="wait"><span class="spin"><Icon name="refresh" size={24} /></span></div>
  {:else if (more || queue.length) && dry >= DRY}
    <Empty title={t("nothingYet")}><button onclick={goOn}>{t("showMore")}</button></Empty>
  {:else if more || queue.length}
    {#key steps}<div {@attach nearEnd}></div>{/key}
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
  .note {
    margin: 0 0 14px;
  }
  .wait {
    display: grid;
    place-items: center;
    padding: 40px;
  }
</style>
