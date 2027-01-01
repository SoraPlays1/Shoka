<script lang="ts">
  import { api, remoteImageUrl, type BrowseEntry, type Source } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import { everywhere } from "../lib/everywhere.svelte";
  import { i18n, t } from "../lib/i18n.svelte";
  import { allowedSources, sourcesIn } from "../lib/sources";
  import Empty from "../parts/Empty.svelte";
  import GenrePicker from "../parts/GenrePicker.svelte";
  import Icon from "../parts/Icon.svelte";
  import Shelf from "../parts/Shelf.svelte";
  import ShelfItem from "../parts/ShelfItem.svelte";

  const COVER = 148;
  let page: HTMLElement;
  let width = $state(0);
  let query = $state(everywhere.query);
  let sources = $state<Source[] | null>(null);
  let library = $state(new Set<string>());
  let failed = $state(false);

  const allowed = $derived(allowedSources(sources ?? [], app.showAdult, app.hideAdult));
  const languages = $derived([...new Set(allowed.map((s) => s.lang))].filter((l) => l !== "all").sort((a, b) => i18n.language(a).localeCompare(i18n.language(b), i18n.lang)));
  /** With many sources, start with the reader's own language, or most of what comes back is in ones they can't read. */
  const lang = $derived.by(() => {
    const chosen = app.libraryView.searchLang ?? (allowed.length > 8 ? i18n.lang : "");
    return languages.includes(chosen) ? chosen : "";
  });
  const shown = $derived(sourcesIn(allowed, lang, i18n.lang));
  const genres = $derived(
    [
      { name: t("genresShared"), genres: everywhere.genreGroups.shared },
      { name: t("genresOther"), genres: everywhere.genreGroups.others },
    ].filter((g) => g.genres.length),
  );
  const nothing = $derived(everywhere.asked.length - everywhere.found.length - everywhere.failed.length);
  const columns = $derived(Math.max(1, Math.floor(width / COVER)));
  const inLibrary = (source: Source, item: BrowseEntry) => library.has(`${source.id} ${item.key}`);

  async function load() {
    failed = false;
    try {
      const [all, manga] = await Promise.all([api.sources(), api.mangaList()]);
      library = new Set(manga.map((m) => `${m.source_id} ${m.key}`));
      sources = all;
    } catch (e) {
      failed = true;
      return app.fail(e);
    }
    const ids = (list: Source[]) => list.map((s) => s.id).join();
    if (ids(shown) !== ids(everywhere.wanted) || everywhere.clean !== app.hideAdult) everywhere.search(everywhere.query, shown);
  }
  load();

  // Return to the same place once there is something to scroll.
  let returned = false;
  $effect(() => {
    if (!width || returned) return;
    returned = true;
    const place = everywhere.scroll;
    requestAnimationFrame(() => page?.scrollTo(0, place));
  });

  function setLanguage(value: string) {
    app.libraryView.searchLang = value;
    app.saveView("library");
    everywhere.search(everywhere.query, shown);
  }
  async function openManga(source: Source, item: BrowseEntry) {
    try {
      app.go({ page: "manga-details", id: await api.openSourceManga(source.id, source.name, item.key, item.title) });
    } catch (e) {
      app.fail(e);
    }
  }
  // Those that only want their check passed have a button of their own.
  const silent = $derived(everywhere.failed.filter((f) => !f.site));
  let checking = $state(false);
  async function pass(source: Source, site: string) {
    checking = true;
    if (await app.passCheck(site)) everywhere.retry(source);
    checking = false;
  }
  const openSource = (s: Source) => app.go({ page: "source", id: s.id, name: s.name, hasLatest: s.has_latest, query: everywhere.query, genre: everywhere.genre });
</script>

<div class="page" bind:this={page} onscroll={() => (everywhere.scroll = page.scrollTop)}>
  <button class="plain back" onclick={() => app.back()}><Icon name="back" flips />{t("back")}</button>
  <div class="bar">
    <h1>{t("allSources")}</h1>
    <form
      onsubmit={(e) => {
        e.preventDefault();
        everywhere.search(query.trim(), shown);
      }}
    >
      <!-- svelte-ignore a11y_autofocus -->
      <input type="search" bind:value={query} placeholder={t("searchAll")} dir="auto" autofocus />
      <button class="icon" aria-label={t("search")} disabled={!shown.length}><Icon name="search" /></button>
    </form>
    <GenrePicker groups={genres} genre={everywhere.genre} onpick={(genre) => everywhere.search(everywhere.query, shown, genre)} />
    {#if languages.length > 1}
      <select value={lang} onchange={(e) => setLanguage(e.currentTarget.value)} aria-label={t("language")}>
        <option value="">{t("allLanguages")}</option>
        {#each languages as l}<option value={l}>{i18n.language(l)}</option>{/each}
      </select>
    {/if}
  </div>

  {#if everywhere.asked.length}
    <div class="status soft small">
      {#if everywhere.busy}
        <span>{t("sourcesAnswered", { n: everywhere.answered, total: everywhere.asked.length })}</span>
        <div class="meter"><i style:width="{(everywhere.answered / everywhere.asked.length) * 100}%"></i></div>
      {:else}
        {#if nothing && everywhere.found.length}<span>{t("nothingIn", { n: nothing })}</span>{/if}
        {#if silent.length}
          <span title={silent.map((f) => `${f.source.name}: ${f.text}`).join("\n")}>{t("noAnswerFrom", { names: i18n.list(silent.map((f) => f.source.name)) })}</span>
          <button class="plain small" onclick={() => everywhere.retry()}>{t("tryAgain")}</button>
        {/if}
      {/if}
      {#each everywhere.failed.filter((f) => f.site) as { source, site } (source.id)}
        <span>{t("siteCheckNamed", { name: source.name })}</span>
        <button class="plain small" onclick={() => pass(source, site)} disabled={checking}>{t("siteCheckOpen")}</button>
      {/each}
    </div>
  {/if}

  <div bind:clientWidth={width}>
    {#if width}
      {#each everywhere.found as { source, items, more } (source.id)}
        <section>
          <div class="head">
            <img class="logo" src={remoteImageUrl(source.icon)} alt="" onerror={(e) => ((e.currentTarget as HTMLElement).style.visibility = "hidden")} />
            <h2 class="oneline" dir="auto">{source.name}</h2>
            <span class="soft small">{i18n.language(source.lang)}</span>
            {#if more || items.length > columns}<button class="plain" onclick={() => openSource(source)}>{t("seeAll")}<Icon name="forward" size={15} flips /></button>{/if}
          </div>
          <Shelf items={items.slice(0, columns)} key={(i) => i.key} size={COVER}>
            {#snippet item(i)}
              <ShelfItem
                title={i.title}
                subtitle={inLibrary(source, i) ? t("inLibrary") : ""}
                src={i.thumbnail ? remoteImageUrl(i.thumbnail) : null}
                dim={inLibrary(source, i)}
                onopen={() => openManga(source, i)}
              />
            {/snippet}
          </Shelf>
        </section>
      {/each}
    {/if}
  </div>

  {#if failed}
    <Empty title={t("engineProblem")}><button class="main" onclick={load}>{t("tryAgain")}</button></Empty>
  {:else if !sources && !everywhere.asked.length}
    <Empty title={t("startingEngine")} />
  {:else if sources && !shown.length}
    <Empty title={t("noSources")} text={t("noSourcesInstalled")} />
  {:else if !everywhere.busy && !everywhere.found.length && !everywhere.failed.length}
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
  input {
    width: 260px;
  }
  .status {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px 14px;
    min-height: 34px;
  }
  .status .meter {
    flex: 0 1 220px;
  }
  section {
    margin: 10px 0 30px;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 34px;
    margin-bottom: 8px;
  }
  .head button {
    margin-inline-start: auto;
  }
  .logo {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    object-fit: contain;
  }
</style>
