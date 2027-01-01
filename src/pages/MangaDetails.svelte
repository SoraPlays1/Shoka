<script lang="ts">
  import { api, type Chapter, type GenreGroup, type Manga } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import { ask } from "../lib/ask.svelte";
  import { findGenre } from "../lib/genres";
  import { i18n, t, type Key } from "../lib/i18n.svelte";
  import { keep, place } from "../lib/places.svelte";
  import AniListRow from "../parts/AniListRow.svelte";
  import Cover from "../parts/Cover.svelte";
  import Empty from "../parts/Empty.svelte";
  import GroupPicker from "../parts/GroupPicker.svelte";
  import Icon from "../parts/Icon.svelte";

  let { id }: { id: number } = $props();
  let manga = $state<Manga | null>(null);
  let chapters = $state<Chapter[]>([]);
  let refreshing = $state(false);
  const view = keep(() => {
    const view = $state({ newestFirst: true });
    return view;
  });
  /** What the source can list by genre, if that is known. */
  let listed = $state.raw<GenreGroup[]>([]);

  const local = $derived(manga?.source_id === "local");
  const shown = $derived(view.newestFirst ? chapters.toReversed() : chapters);
  const ready = $derived(chapters.length > 0);
  const unread = $derived(chapters.filter((c) => !c.read));
  // Carry on with the chapter in progress, or else the first unread one.
  const resume = $derived(chapters.find((c) => !c.read && c.last_page > 0) ?? unread[0]);
  const started = $derived(chapters.some((c) => c.read || c.last_page > 0));
  const downloadable = $derived(unread.filter((c) => !c.downloaded && !c.download_state));

  async function load() {
    try {
      ({ manga, chapters } = await api.manga(id));
    } catch (e) {
      app.fail(e);
    }
  }
  async function run(work: () => Promise<unknown>) {
    try {
      await work();
      await load();
    } catch (e) {
      if (await app.recover(e)) await run(work);
    }
  }
  async function refresh() {
    refreshing = true;
    await run(() => (local ? api.scanLocalManga() : api.refreshManga(id)));
    refreshing = false;
  }

  let first = true;
  $effect(() => {
    app.downloadsTick;
    app.libraryTick;
    load().then(() => {
      if (first && manga && !local) {
        findGenres(manga.source_id);
        if (!manga.refreshed_at) refresh();
      }
      first = false;
    });
  });

  /** Starting the engine just for this would be too much. Without an answer, every genre can be tried. */
  async function findGenres(source: string) {
    const running = (await api.engineStatus().catch(() => null))?.running;
    if (running) listed = (await api.genres(source).catch(() => null))?.groups ?? [];
  }

  async function remove() {
    if (!manga) return;
    const downloads = manga.downloaded;
    const answer = await ask({
      title: t("removeNamed", { name: manga.title }),
      text: t(local ? "removeLocalText" : "removeMangaText"),
      option: downloads ? t("alsoDeleteDownloads", { n: downloads }) : undefined,
      yes: t("remove"),
      danger: true,
    });
    if (answer) run(() => api.setInLibrary(id, false, answer.checked));
  }
  async function downloadAll() {
    const ids = downloadable.map((c) => c.id);
    // One click on a long series could otherwise fetch gigabytes.
    if (ids.length > 50 && !(await ask({ title: t("downloadManyTitle", { n: ids.length }), text: t("downloadManyText"), yes: t("download") }))) return;
    run(() => api.queueDownloads(ids));
  }
  const showGenre = (genre: string) => manga && app.go({ page: "source", id: manga.source_id, name: manga.source_name, genre });
  const read = (c: Chapter) => app.go({ page: "read-manga", manga: id, chapter: c.id });
  const statusKey = $derived(manga && i18n.has(`status_${manga.status}`) ? (`status_${manga.status}` as Key) : null);
</script>

<div class="page" {@attach place(ready)}>
  <button class="plain back" onclick={() => app.back()}><Icon name="back" flips />{t("back")}</button>
  {#if manga}
    <section>
      <div class="cover"><Cover cover={manga.cover} title={manga.title} author={manga.author} /></div>
      <div class="info">
        <h1 class="selectable" dir="auto">{manga.title}</h1>
        {#if manga.author}<p class="author" dir="auto">{manga.author}</p>{/if}
        <p class="soft">{[local ? t("onThisComputer") : manga.source_name, statusKey ? t(statusKey) : ""].filter(Boolean).join(" · ")}</p>
        <div class="actions">
          {#if resume}<button class="main" onclick={() => read(resume)}>{t(started ? "continueNamed" : "startReading", { name: resume.name })}</button>{/if}
          {#if manga.in_library}
            <button onclick={remove}><Icon name="check" />{t("inLibrary")}</button>
          {:else}
            <button onclick={() => run(() => api.setInLibrary(id, true))}><Icon name="plus" />{t("addToLibrary")}</button>
          {/if}
          <button onclick={refresh} disabled={refreshing}><span class={[refreshing && "spin"]} style:display="inline-flex"><Icon name="refresh" /></span>{t("refresh")}</button>
        </div>
        {#if manga.genres.length}
          <div class="genres">
            {#each manga.genres as genre}
              {#if !local && (!listed.length || findGenre(listed, genre))}
                <button onclick={() => showGenre(genre)} title={t("moreOfGenre", { genre })} dir="auto">{genre}</button>
              {:else}
                <span dir="auto">{genre}</span>
              {/if}
            {/each}
          </div>
        {/if}
        {#if manga.description}<p class="description selectable" dir="auto">{manga.description}</p>{/if}
        {#if manga.in_library}
          <div class="categories"><span class="soft">{t("categories")}</span><GroupPicker of="category" item={id} chosen={manga.categories} onchange={load} /></div>
          <AniListRow manga={id} title={manga.title} />
        {/if}
      </div>
    </section>

    <div class="bar">
      <h2>{t("chapterCount", { n: chapters.length })}</h2>
      <button class="plain" onclick={() => (view.newestFirst = !view.newestFirst)}>{t(view.newestFirst ? "newestFirst" : "oldestFirst")}</button>
      {#if !local && downloadable.length}<button class="plain" onclick={downloadAll}><Icon name="downloads" />{t("downloadUnread", { n: downloadable.length })}</button>{/if}
      {#if unread.length}
        <button class="plain" onclick={() => run(() => api.markRead(unread.map((c) => c.id), true))}><Icon name="check" />{t("markAllRead")}</button>
      {:else if chapters.length}
        <button class="plain" onclick={() => run(() => api.markRead(chapters.map((c) => c.id), false))}>{t("markAllUnread")}</button>
      {/if}
    </div>
    <div class="rows">
      {#each shown as c (c.id)}
        <div class={["row", c.read && "read"]}>
          <button class="plain grow name" onclick={() => read(c)}>
            <span class="oneline" dir="auto">{c.name}</span>
            <small class="soft oneline">
              {[c.uploaded_at ? i18n.day(c.uploaded_at) : "", c.scanlator === "Unknown" ? "" : c.scanlator, !c.read && c.last_page > 0 ? t("pageOf", { n: c.last_page + 1, total: c.page_count ?? c.last_page + 1 }) : ""].filter(Boolean).join(" · ")}
            </small>
          </button>
          <button class="plain icon" onclick={() => run(() => api.markRead([c.id], !c.read))} title={t(c.read ? "markUnread" : "markRead")} aria-label={t(c.read ? "markUnread" : "markRead")}><span class={["tick", c.read && "ticked"]}><Icon name="check" /></span></button>
          {#if !local}
            {#if c.downloaded}
              <button class="plain icon" onclick={() => run(() => api.deleteDownloads([c.id]))} title={t("deleteDownload")} aria-label={t("deleteDownload")}><Icon name="trash" /></button>
            {:else if c.download_state && c.download_state !== "failed"}
              <button class="plain icon" onclick={() => run(() => api.cancelDownloads([c.id]))} title={t("cancelDownload")} aria-label={t("cancelDownload")}><span class="spin" style:display="inline-flex"><Icon name="refresh" /></span></button>
            {:else}
              <button class="plain icon" onclick={() => run(() => api.queueDownloads([c.id]))} title={t("download")} aria-label={t("download")}><Icon name="downloads" /></button>
            {/if}
          {/if}
        </div>
      {:else}
        <Empty title={t(refreshing ? "loadingChapters" : "noChapters")} />
      {/each}
    </div>
  {/if}
</div>

<style>
  .back {
    margin: -8px 0 14px -10px;
    padding: 5px 10px;
  }
  section {
    display: grid;
    grid-template-columns: 200px 1fr;
    gap: 28px;
    max-width: 960px;
    margin-bottom: 30px;
  }
  .info {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    margin: 8px 0;
  }
  .actions .main {
    max-width: 100%;
  }
  .author {
    text-align: -webkit-match-parent;
    text-align: match-parent;
  }
  .genres {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-bottom: 4px;
  }
  .genres > * {
    min-height: 28px;
    padding: 2px 11px;
    border: 1px solid var(--line);
    border-radius: 14px;
    font-size: 13px;
    line-height: 22px;
  }
  .genres > span {
    border-color: transparent;
    background: var(--hover);
    color: var(--soft);
  }
  .description {
    max-width: 68ch;
    max-height: 9.2em;
    overflow-y: auto;
    white-space: pre-line;
  }
  .categories {
    display: flex;
    align-items: baseline;
    gap: 16px;
  }
  .bar {
    max-width: 860px;
    margin-bottom: 6px;
  }
  .bar h2 {
    margin-inline-end: auto;
  }
  .row {
    gap: 4px;
    padding: 3px 0;
  }
  .name {
    display: block;
    padding: 5px 10px;
    text-align: start;
  }
  .name span,
  .name small {
    display: block;
  }
  .read .name > span {
    color: var(--soft);
  }
  .tick {
    display: inline-flex;
    opacity: 0.3;
  }
  .ticked {
    color: var(--accent);
    opacity: 1;
  }
</style>
