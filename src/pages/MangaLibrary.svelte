<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { api, type Group, type Manga } from "../lib/api";
  import { app, type LibraryView } from "../lib/app.svelte";
  import { countGenres, findGenre, genreKey } from "../lib/genres";
  import { i18n, t } from "../lib/i18n.svelte";
  import { keep, place } from "../lib/places.svelte";
  import { fold } from "../reader/book-text";
  import Empty from "../parts/Empty.svelte";
  import GenrePicker from "../parts/GenrePicker.svelte";
  import Groups from "../parts/Groups.svelte";
  import Icon from "../parts/Icon.svelte";
  import Shelf from "../parts/Shelf.svelte";
  import ShelfItem from "../parts/ShelfItem.svelte";

  let manga = $state<Manga[]>([]);
  let categories = $state<Group[]>([]);
  let loaded = $state(false);
  const view = keep(() => {
    const view = $state({ selected: null as number | null, query: "", genre: "" });
    return view;
  });
  let busy = $state(false);

  async function load() {
    try {
      [manga, categories] = await Promise.all([api.mangaList(), api.groups("category")]);
      loaded = true;
    } catch (e) {
      app.fail(e);
    }
  }
  $effect(() => {
    app.libraryTick;
    load();
  });

  async function pickFolder() {
    const dir = await open({ directory: true });
    if (!dir) return;
    busy = true;
    try {
      const n = await api.setLocalMangaDir(dir);
      app.settings.local_manga_dir = dir;
      app.say(t("mangaFound", { n }), n === 0);
      await load();
    } catch (e) {
      app.fail(e);
    } finally {
      busy = false;
    }
  }
  async function refresh() {
    busy = true;
    try {
      if (app.settings.local_manga_dir) await api.scanLocalManga().catch(() => app.say(t("localFolderMissing"), true));
      if (manga.some((m) => m.source_id !== "local")) await api.checkForChapters(false);
      await load();
    } catch (e) {
      app.fail(e);
    } finally {
      busy = false;
    }
  }

  const compare: Record<LibraryView["mangaSort"], (a: Manga, b: Manga) => number> = {
    title: (a, b) => a.title.localeCompare(b.title, i18n.lang, { numeric: true }),
    added: (a, b) => (b.added_at ?? 0) - (a.added_at ?? 0) || b.id - a.id,
    read: (a, b) => (b.read_at ?? 0) - (a.read_at ?? 0),
    unread: (a, b) => b.unread - a.unread,
  };
  const genres = $derived([{ name: "", genres: countGenres(manga.map((m) => m.genres)).map((g) => g.name) }].filter((g) => g.genres.length));
  // The last manga of a genre may have left the library.
  const genre = $derived(findGenre(genres, view.genre) ?? "");
  const shown = $derived.by(() => {
    const q = fold(view.query).text.trim();
    return manga
      .filter((m) => (view.selected === null || m.categories.includes(view.selected)) && (!genre || m.genres.some((g) => genreKey(g) === genreKey(genre))) && (!q || fold(`${m.title} ${m.author}`).text.includes(q)))
      .sort((a, b) => compare[app.libraryView.mangaSort](a, b) || compare.title(a, b));
  });
</script>

<div class="page" {@attach place(manga.length > 0)}>
  <div class="bar">
    <h1>{t("manga")}</h1>
    {#if manga.length}
      {#if app.checking}<span class="soft small">{t("checkingProgress", { n: app.checking.done, total: app.checking.total })}</span>{/if}
      <input type="search" bind:value={view.query} placeholder={t("searchManga")} dir="auto" />
      <GenrePicker groups={genres} {genre} onpick={(genre) => (view.genre = genre)} />
      <select bind:value={app.libraryView.mangaSort} onchange={() => app.saveView("library")} aria-label={t("sortBy")}>
        <option value="title">{t("sortTitle")}</option>
        <option value="unread">{t("sortUnread")}</option>
        <option value="added">{t("sortAdded")}</option>
        <option value="read">{t("sortRead")}</option>
      </select>
      <button onclick={refresh} disabled={busy || !!app.checking}><span class={[(busy || !!app.checking) && "spin"]} style:display="inline-flex"><Icon name="refresh" /></span>{t("refresh")}</button>
    {/if}
  </div>

  {#if manga.length}
    <Groups of="category" groups={categories} total={manga.length} bind:selected={view.selected} onchange={load} />
    {#if shown.length}
      <Shelf items={shown} key={(m) => m.id}>
        {#snippet item(m)}
          <ShelfItem title={m.title} subtitle={m.author || (m.source_id === "local" ? t("onThisComputer") : m.source_name)} cover={m.cover} badge={m.unread ? i18n.number(m.unread) : ""} onopen={() => app.go({ page: "manga-details", id: m.id })} />
        {/snippet}
      </Shelf>
    {:else}
      <Empty title={t("nothingHere")} text={t(view.query || genre ? "tryAnotherSearch" : "emptyCategory")} />
    {/if}
  {:else if loaded}
    <Empty title={t("noManga")} text={t("noMangaText")}>
      <button class="main" onclick={pickFolder} disabled={busy}><Icon name="folder" />{t("chooseFolder")}</button>
      <button onclick={() => app.go({ page: "browse" })}><Icon name="browse" />{t("browse")}</button>
    </Empty>
  {/if}
</div>
