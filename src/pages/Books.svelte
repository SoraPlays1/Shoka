<script lang="ts">
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { open } from "@tauri-apps/plugin-dialog";
  import { api, type Book, type Group } from "../lib/api";
  import { app, codeText, type LibraryView } from "../lib/app.svelte";
  import { i18n, t } from "../lib/i18n.svelte";
  import { keep, place } from "../lib/places.svelte";
  import { fold } from "../reader/book-text";
  import Empty from "../parts/Empty.svelte";
  import Groups from "../parts/Groups.svelte";
  import Icon from "../parts/Icon.svelte";
  import Shelf from "../parts/Shelf.svelte";
  import ShelfItem from "../parts/ShelfItem.svelte";
  import BookDetails from "./BookDetails.svelte";

  let books = $state<Book[]>([]);
  let shelves = $state<Group[]>([]);
  let loaded = $state(false);
  const view = keep(() => {
    const view = $state({ selected: null as number | null, query: "" });
    return view;
  });
  let details = $state<number | null>(null);
  let adding = $state(false);
  let dropping = $state(false);

  async function load() {
    try {
      [books, shelves] = await Promise.all([api.books(), api.groups("shelf")]);
      loaded = true;
    } catch (e) {
      app.fail(e);
    }
  }
  load();

  $effect(() => {
    const stop = getCurrentWebview().onDragDropEvent(({ payload }) => {
      dropping = payload.type === "enter" || payload.type === "over";
      if (payload.type === "drop") add(payload.paths);
    });
    return () => stop.then((off) => off());
  });

  async function pickFiles() {
    const paths = await open({ multiple: true, filters: [{ name: "EPUB", extensions: ["epub"] }] });
    if (paths) add(paths);
  }
  async function pickFolder() {
    const path = await open({ directory: true });
    if (path) add([path]);
  }
  async function add(paths: string[]) {
    adding = true;
    try {
      const report = await api.addBooks(paths);
      await load();
      if (report.added.length) app.say(t("booksAdded", { n: report.added.length }));
      if (report.duplicates) app.say(t("booksKnown", { n: report.duplicates }));
      for (const f of report.failed.slice(0, 4)) app.say(`${f.file}: ${codeText(f.code)}`, true);
      if (report.failed.length > 4) app.say(t("booksFailed", { n: report.failed.length - 4 }), true);
      if (!report.added.length && !report.duplicates && !report.failed.length) app.say(t("noBooksFound"), true);
      // New books should be visible, so don't leave them hidden behind a shelf or a search.
      if (report.added.length) {
        view.selected = null;
        view.query = "";
      }
    } catch (e) {
      app.fail(e);
    } finally {
      adding = false;
    }
  }

  const compare: Record<LibraryView["bookSort"], (a: Book, b: Book) => number> = {
    title: (a, b) => a.title.localeCompare(b.title, i18n.lang, { numeric: true }),
    author: (a, b) => a.author.localeCompare(b.author, i18n.lang),
    added: (a, b) => b.added_at - a.added_at || b.id - a.id,
    read: (a, b) => (b.read_at ?? 0) - (a.read_at ?? 0),
    series: (a, b) => Number(!a.series) - Number(!b.series) || a.series.localeCompare(b.series, i18n.lang) || (a.series_index ?? 0) - (b.series_index ?? 0),
  };
  const shown = $derived.by(() => {
    const q = fold(view.query).text.trim();
    return books
      .filter((b) => (view.selected === null || b.shelves.includes(view.selected)) && (!q || fold(`${b.title} ${b.author} ${b.series}`).text.includes(q)))
      .sort((a, b) => compare[app.libraryView.bookSort](a, b) || compare.title(a, b));
  });
  const current = $derived(books.find((b) => b.id === details));
</script>

<div class="page" {@attach place(books.length > 0)}>
  <div class="bar">
    <h1>{t("books")}</h1>
    {#if books.length}
      <input type="search" bind:value={view.query} placeholder={t("searchBooks")} dir="auto" />
      <select bind:value={app.libraryView.bookSort} onchange={() => app.saveView("library")} aria-label={t("sortBy")}>
        <option value="title">{t("sortTitle")}</option>
        <option value="author">{t("sortAuthor")}</option>
        <option value="series">{t("sortSeries")}</option>
        <option value="added">{t("sortAdded")}</option>
        <option value="read">{t("sortRead")}</option>
      </select>
      <button onclick={pickFolder} disabled={adding}><Icon name="folder" />{t("addFolder")}</button>
      <button class="main" onclick={pickFiles} disabled={adding}><Icon name={adding ? "refresh" : "plus"} />{t(adding ? "adding" : "addBooks")}</button>
    {/if}
  </div>

  {#if books.length}
    <Groups of="shelf" groups={shelves} total={books.length} bind:selected={view.selected} onchange={load} />
    {#if shown.length}
      <Shelf items={shown} key={(b) => b.id}>
        {#snippet item(b)}
          <ShelfItem title={b.title} subtitle={b.author} cover={b.cover} percent={b.finished ? 0 : b.percent} onopen={() => (details = b.id)} onmore={() => (details = b.id)} />
        {/snippet}
      </Shelf>
    {:else}
      <Empty title={t("nothingHere")} text={t(view.query ? "tryAnotherSearch" : "emptyShelf")} />
    {/if}
  {:else if loaded}
    <Empty title={t("noBooks")} text={t("noBooksText")}>
      <button class="main" onclick={pickFiles} disabled={adding}><Icon name="plus" />{t(adding ? "adding" : "addBooks")}</button>
      <button onclick={pickFolder} disabled={adding}><Icon name="folder" />{t("addFolder")}</button>
    </Empty>
  {/if}
</div>

{#if dropping}<div class="drop"><h1>{t("dropHere")}</h1></div>{/if}

{#if current}
  <BookDetails book={current} onclose={() => (details = null)} onchange={load} />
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
