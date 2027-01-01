<script lang="ts">
  import { untrack } from "svelte";
  import { api, remoteImageUrl, type BrowseEntry } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import { t } from "../lib/i18n.svelte";
  import { Listing } from "../lib/listing.svelte";
  import { keep, place } from "../lib/places.svelte";
  import type { Route } from "../lib/trail";
  import Empty from "../parts/Empty.svelte";
  import GenrePicker from "../parts/GenrePicker.svelte";
  import Icon from "../parts/Icon.svelte";
  import Shelf from "../parts/Shelf.svelte";
  import ShelfItem from "../parts/ShelfItem.svelte";
  import SiteCheck from "../parts/SiteCheck.svelte";

  let { route }: { route: Extract<Route, { page: "source" }> } = $props();
  // The page is made anew for each route.
  const { id, name } = untrack(() => route);
  const listing = keep(() => new Listing(route));
  listing.reopen();
  let query = $state(listing.text);

  // Something may have been added to the library since these were listed.
  let library = $state.raw<Set<string> | null>(null);
  api.mangaList().then((all) => (library = new Set(all.filter((m) => m.source_id === id).map((m) => m.key))), (e) => app.fail(e));
  const inLibrary = (i: BrowseEntry) => library?.has(i.key) ?? i.in_library;

  /** Keeps the search box true to what is listed. */
  const change = (how: () => void) => {
    how();
    query = listing.text;
  };
  async function openManga(item: BrowseEntry) {
    try {
      app.go({ page: "manga-details", id: await api.openSourceManga(id, name, item.key, item.title) });
    } catch (e) {
      app.fail(e);
    }
  }
  const nearEnd = (el: HTMLElement) => {
    const watcher = new IntersectionObserver(([entry]) => entry.isIntersecting && listing.next(), { rootMargin: "600px" });
    watcher.observe(el);
    return () => watcher.disconnect();
  };
</script>

<div class="page" {@attach place(true)}>
  <button class="plain back" onclick={() => app.back()}><Icon name="back" flips />{t("back")}</button>
  <div class="bar">
    <h1 dir="auto">{name}</h1>
    <button class={["plain tab", (listing.kind === "popular") && "on"]} onclick={() => change(() => listing.show("popular"))}>{t("popular")}</button>
    {#if listing.hasLatest && (!listing.genre || listing.genres.latest)}<button class={["plain tab", (listing.kind === "latest") && "on"]} onclick={() => change(() => listing.show("latest"))}>{t("latest")}</button>{/if}
    <GenrePicker groups={listing.genres.groups} genre={listing.genre} onpick={(genre) => change(() => listing.pick(genre))} />
    <form
      onsubmit={(e) => {
        e.preventDefault();
        change(() => listing.search(query.trim()));
      }}
    >
      <input type="search" bind:value={query} placeholder={t("searchSource")} dir="auto" />
      <button class="icon" aria-label={t("search")}><Icon name="search" /></button>
    </form>
  </div>
  {#if app.hideAdult}
    <p class="soft small note">
      {t("adultLeftOut")}
      {#if listing.unsaid}{t("adultUnsaid", { n: listing.unsaid })}{/if}
      <button class="plain small" onclick={() => app.go({ page: "settings" })}>{t("settings")}</button>
    </p>
  {/if}
  {#if listing.items.length}
    <Shelf items={listing.items} key={(i) => i.key}>
      {#snippet item(i)}
        <ShelfItem title={i.title} subtitle={inLibrary(i) ? t("inLibrary") : ""} src={i.thumbnail ? remoteImageUrl(i.thumbnail) : null} dim={inLibrary(i)} onopen={() => openManga(i)} />
      {/snippet}
    </Shelf>
  {/if}
  {#if listing.unchecked.length && !listing.loading}
    <p class="soft small note">{t("adultUnchecked", { n: listing.unchecked.length })} <button class="plain small" onclick={() => listing.checkAgain()}>{t("tryAgain")}</button></p>
  {/if}
  {#if listing.site}
    <SiteCheck site={listing.site} onpassed={() => listing.next()} />
  {:else if listing.noGenre}
    <Empty title={listing.failed}><button class="main" onclick={() => change(() => listing.pick(""))}>{t("allGenres")}</button></Empty>
  {:else if listing.failed}
    <Empty title={t("sourceFailed")} text={listing.failed}><button class="main" onclick={() => listing.next()}>{t("tryAgain")}</button></Empty>
  {:else if listing.loading}
    <div class="wait"><span class="spin"><Icon name="refresh" size={24} /></span></div>
  {:else if listing.left && listing.stuck}
    <Empty title={t("nothingYet")}><button onclick={() => listing.goOn()}>{t("showMore")}</button></Empty>
  {:else if listing.left}
    {#key listing.steps}<div {@attach nearEnd}></div>{/key}
  {:else if !listing.items.length}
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
