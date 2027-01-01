<!-- The Books section, and the Comics one. -->
<script lang="ts">
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { open } from "@tauri-apps/plugin-dialog";
  import { api, type FileKind, type Group, type LibraryFile } from "../lib/api";
  import { app, type LibraryView } from "../lib/app.svelte";
  import { fileWords } from "../lib/file-words";
  import { i18n, t } from "../lib/i18n.svelte";
  import { keep, place } from "../lib/places.svelte";
  import { fold } from "../reader/book-text";
  import Empty from "../parts/Empty.svelte";
  import Groups from "../parts/Groups.svelte";
  import Icon from "../parts/Icon.svelte";
  import Shelf from "../parts/Shelf.svelte";
  import ShelfItem from "../parts/ShelfItem.svelte";
  import FileDetails from "./FileDetails.svelte";

  let { of }: { of: FileKind } = $props();
  const words = $derived(fileWords[of]);
  const sort = $derived(of === "book" ? "bookSort" : "comicSort");

  let files = $state<LibraryFile[]>([]);
  let shelves = $state<Group[]>([]);
  let loaded = $state(false);
  const view = keep(() => {
    const view = $state({ selected: null as number | null, query: "" });
    return view;
  });
  let details = $state<number | null>(null);
  const adding = $derived(app.adding);
  let dropping = $state(false);

  async function load() {
    try {
      [files, shelves] = await Promise.all([api.files(of), api.groups(words.shelf)]);
      loaded = true;
    } catch (e) {
      app.fail(e);
    }
  }
  $effect(() => {
    app.libraryTick;
    load();
  });

  $effect(() => {
    const stop = getCurrentWebview().onDragDropEvent(({ payload }) => {
      dropping = payload.type === "enter" || payload.type === "over";
      if (payload.type === "drop") add(payload.paths);
    });
    return () => stop.then((off) => off());
  });

  async function pickFiles() {
    const paths = await open({ multiple: true, filters: [words.picker] });
    if (paths) add(paths);
  }
  async function pickFolder() {
    const path = await open({ directory: true });
    if (path) add([path]);
  }
  async function add(paths: string[]) {
    // New ones should be visible, so don't leave them hidden behind a shelf or a search.
    if (await app.addFiles(of, paths)) {
      view.selected = null;
      view.query = "";
    }
  }

  const compare: Record<LibraryView["bookSort"], (a: LibraryFile, b: LibraryFile) => number> = {
    title: (a, b) => a.title.localeCompare(b.title, i18n.lang, { numeric: true }),
    author: (a, b) => a.author.localeCompare(b.author, i18n.lang),
    added: (a, b) => b.added_at - a.added_at || b.id - a.id,
    read: (a, b) => (b.read_at ?? 0) - (a.read_at ?? 0),
    // Those without a number come after the rest of their series.
    series: (a, b) => Number(!a.series) - Number(!b.series) || a.series.localeCompare(b.series, i18n.lang) || (a.series_index ?? 1e9) - (b.series_index ?? 1e9),
  };
  const shown = $derived.by(() => {
    const q = fold(view.query).text.trim();
    return files
      .filter((f) => (view.selected === null || f.shelves.includes(view.selected)) && (!q || fold(`${f.title} ${f.author} ${f.series}`).text.includes(q)))
      .sort((a, b) => compare[app.libraryView[sort]](a, b) || compare.title(a, b));
  });
  const current = $derived(files.find((f) => f.id === details));
  const addLabel = $derived(!adding ? t(words.add) : adding.total > 1 ? t("addingProgress", { n: adding.done + 1, total: adding.total }) : t("adding"));
</script>

<div class="page" {@attach place(files.length > 0)}>
  <div class="bar">
    <h1>{t(words.title)}</h1>
    {#if files.length}
      <input type="search" bind:value={view.query} placeholder={t(words.search)} dir="auto" />
      <select bind:value={app.libraryView[sort]} onchange={() => app.saveView("library")} aria-label={t("sortBy")}>
        <option value="title">{t("sortTitle")}</option>
        <option value="author">{t("sortAuthor")}</option>
        <option value="series">{t("sortSeries")}</option>
        <option value="added">{t("sortAdded")}</option>
        <option value="read">{t("sortRead")}</option>
      </select>
      <button onclick={pickFolder} disabled={!!adding}><Icon name="folder" />{t("addFolder")}</button>
      <button class="main" onclick={pickFiles} disabled={!!adding}><Icon name={adding ? "refresh" : "plus"} />{addLabel}</button>
    {/if}
  </div>

  {#if files.length}
    <Groups of={words.shelf} groups={shelves} total={files.length} bind:selected={view.selected} onchange={load} />
    {#if shown.length}
      <Shelf items={shown} key={(f) => f.id}>
        {#snippet item(f)}
          <ShelfItem title={f.title} subtitle={f.author} cover={f.cover} percent={f.finished ? 0 : f.percent} onopen={() => (details = f.id)} onmore={() => (details = f.id)} />
        {/snippet}
      </Shelf>
    {:else}
      <Empty title={t("nothingHere")} text={t(view.query ? "tryAnotherSearch" : words.emptyShelf)} />
    {/if}
  {:else if loaded}
    <Empty title={t(words.none)} text={t(words.noneText)}>
      <button class="main" onclick={pickFiles} disabled={!!adding}><Icon name="plus" />{addLabel}</button>
      <button onclick={pickFolder} disabled={!!adding}><Icon name="folder" />{t("addFolder")}</button>
    </Empty>
  {/if}
</div>

{#if dropping}<div class="drop"><h1>{t(words.drop)}</h1></div>{/if}

{#if current}
  <FileDetails {of} file={current} onclose={() => (details = null)} onchange={load} />
{/if}

<style>
  .drop {
    position: fixed;
    inset: 12px;
    display: grid;
    place-items: center;
    border: 3px dashed var(--accent);
    border-radius: 12px;
    background: color-mix(in srgb, var(--bg) 88%, transparent);
    pointer-events: none;
  }
</style>
