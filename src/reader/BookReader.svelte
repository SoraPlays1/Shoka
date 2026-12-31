<script lang="ts">
  import { onMount } from "svelte";
  import { api, type OpenBook } from "../lib/api";
  import { app, errorText, type BookView as Look } from "../lib/app.svelte";
  import { i18n, t } from "../lib/i18n.svelte";
  import Empty from "../parts/Empty.svelte";
  import Icon from "../parts/Icon.svelte";
  import type { Match } from "./book-text";
  import { BookView, colorsFor, type Position } from "./book-view";
  import AutoScroll from "./AutoScroll.svelte";
  import ReaderFrame from "./ReaderFrame.svelte";

  let { id }: { id: number } = $props();

  let host: HTMLElement;
  let frame: ReaderFrame;
  let view: BookView | undefined;
  let book = $state<OpenBook | null>(null);
  let at = $state<Position | null>(null);
  let failed = $state("");
  let bars = $state(true);
  let panel = $state<"" | "contents" | "bookmarks" | "search" | "look">("");
  let query = $state("");
  let results = $state<{ spine: number; matches: Match[] }[]>([]);
  let searching = $state(false);
  let searched = $state(false);
  let saveTimer = 0;
  let dragging = $state<number | null>(null);
  let paper = $state("");
  const look = $derived(app.bookView);

  onMount(() => {
    let gone = false;
    (async () => {
      try {
        const opened = await api.openBook(id);
        if (gone) return;
        book = opened;
        view = new BookView(host, opened, $state.snapshot(app.bookView), { moved, tapped, key, web: (url) => api.openLink(url).catch((e) => app.fail(e)) });
        paint();
        await view.show(opened.at_spine, { place: opened.at_place });
      } catch (e) {
        failed = errorText(e);
      }
    })();
    return () => {
      gone = true;
      flush();
      view?.destroy();
      api.closeBook();
    };
  });

  let unsaved: Position | null = null;
  function moved(p: Position) {
    at = p;
    unsaved = p;
    clearTimeout(saveTimer);
    saveTimer = window.setTimeout(flush, 500);
  }
  function flush() {
    clearTimeout(saveTimer);
    if (!unsaved) return;
    api.saveBookProgress(id, unsaved.spine, unsaved.place, unsaved.percent, unsaved.finished).catch((e) => app.fail(e));
    unsaved = null;
  }

  const go = (work: Promise<unknown> | undefined) => work?.catch((e) => app.fail(e));
  const next = () => go(view?.next());
  const previous = () => go(view?.previous());

  function tapped(side: "left" | "right" | "middle") {
    if (panel) return void (panel = "");
    if (side === "middle") bars = !bars;
    else if ((side === "right") !== book!.rtl) next();
    else previous();
  }

  function key(e: KeyboardEvent) {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
      e.preventDefault();
      bars = true;
      panel = "search";
      return;
    }
    // The search box has the focus while its panel is open, and it would keep Escape to itself.
    if (e.key === "Escape" && panel) {
      e.preventDefault();
      panel = "";
      return;
    }
    if (e.ctrlKey || e.altKey || e.metaKey || (e.target as Element)?.closest?.("input, select, textarea")) return;
    const forward = book?.rtl ? "ArrowLeft" : "ArrowRight";
    const backward = book?.rtl ? "ArrowRight" : "ArrowLeft";
    const scrolls = app.bookView.layout === "scroll";
    if (e.key === forward || e.key === "PageDown" || (e.key === " " && !e.shiftKey) || (!scrolls && e.key === "ArrowDown")) next();
    else if (e.key === backward || e.key === "PageUp" || (e.key === " " && e.shiftKey) || (!scrolls && e.key === "ArrowUp")) previous();
    else if (e.key === "f" || e.key === "F11") frame.toggleFull();
    else if (e.key === "Escape") {
      if (frame.isFull()) frame.toggleFull();
      else if (!bars) bars = true;
      else app.back();
    } else return;
    e.preventDefault();
  }

  function changeLook(change: Partial<Look>) {
    Object.assign(app.bookView, change);
    app.saveView("book");
    view?.setLook($state.snapshot(app.bookView));
    paint();
  }
  const paint = () => (paper = colorsFor(app.bookView).bg);

  const here = $derived(at && book ? book.bookmarks.find((b) => b.spine === at!.spine && Math.abs(b.place - at!.place) < 2) : undefined);
  async function toggleBookmark() {
    if (!book || !at || !view) return;
    try {
      book.bookmarks = here ? await api.deleteBookmark(id, here.id) : await api.addBookmark(id, at.spine, at.place, at.percent, view.excerpt());
    } catch (e) {
      app.fail(e);
    }
  }

  let searchTicket = 0;
  async function search() {
    const ticket = ++searchTicket;
    results = [];
    searched = false;
    if (!view || !query.trim()) return;
    searching = true;
    try {
      for await (const found of view.search(query)) {
        if (ticket !== searchTicket) return;
        results.push(found);
      }
      searched = true;
    } catch (e) {
      app.fail(e);
    } finally {
      if (ticket === searchTicket) searching = false;
    }
  }
  async function openMatch(spine: number, m: Match) {
    await go(view?.show(spine, { place: m.place }));
    view?.mark(m.place, m.length);
  }

  const chapterAt = (spine: number) => {
    if (!book) return "";
    let label = "";
    const order = new Map(book.spine.map((s, i) => [s.path, i]));
    for (const e of book.toc) if ((order.get(e.path) ?? Infinity) <= spine) label = e.label;
    return label;
  };
  $effect(() => {
    if (!at) return;
    const [chapter, n] = [chapterAt(at.spine), Math.round(at.percent * 100)];
    app.reading = { book: id, line: chapter ? t("readingNow", { place: `${chapter} · ${n}%` }) : t("percentRead", { n }) };
  });
  const matchCount = $derived(results.reduce((n, r) => n + r.matches.length, 0));
  const percent = $derived(Math.round((dragging ?? at?.percent ?? 0) * 100));
</script>

<svelte:window onkeydown={key} />

<ReaderFrame bind:this={frame} title={book?.title ?? ""} subtitle={at ? chapterAt(at.spine) : ""} {bars} onback={() => app.back()} panel={panel ? side : undefined}>
  {#snippet tools()}
    <AutoScroll {at} ready={!!at && !at.finished && !panel && dragging === null} turn={next} />
    <button class={["plain icon", (panel === "contents") && "on"]} onclick={() => (panel = panel === "contents" ? "" : "contents")} title={t("contents")} aria-label={t("contents")}><Icon name="list" /></button>
    <button class={["plain icon", (panel === "search") && "on"]} onclick={() => (panel = panel === "search" ? "" : "search")} title={t("searchInBook")} aria-label={t("searchInBook")}><Icon name="search" /></button>
    <button class="plain icon" onclick={toggleBookmark} disabled={!at} title={t(here ? "removeBookmark" : "addBookmark")} aria-label={t(here ? "removeBookmark" : "addBookmark")}><Icon name="bookmark" fill={!!here} /></button>
    <button class={["plain icon", (panel === "look") && "on"]} onclick={() => (panel = panel === "look" ? "" : "look")} title={t("textSettings")} aria-label={t("textSettings")}><Icon name="text" /></button>
  {/snippet}

  <div class="paper" bind:this={host} style:background={paper}></div>
  {#if failed}<div class="failed"><Empty title={t("cannotOpenBook")} text={failed}><button onclick={() => app.back()}>{t("back")}</button></Empty></div>{/if}

  {#snippet foot()}
    {#if at && book}
      <button class="plain icon" onclick={book.rtl ? next : previous} aria-label={t(book.rtl ? "nextPage" : "previousPage")}><Icon name="back" /></button>
      <input
        type="range"
        min="0"
        max="1"
        step="0.001"
        dir={book.rtl ? "rtl" : "ltr"}
        value={dragging ?? at.percent}
        oninput={(e) => (dragging = e.currentTarget.valueAsNumber)}
        onchange={(e) => {
          dragging = null;
          go(view?.goToPercent(e.currentTarget.valueAsNumber));
        }}
        aria-label={t("placeInBook")}
      />
      <span class="soft small where">{t("percentRead", { n: percent })}{at.pages > 1 ? ` · ${t("pageOf", { n: at.page + 1, total: at.pages })}` : ""}</span>
      <button class="plain icon" onclick={book.rtl ? previous : next} aria-label={t(book.rtl ? "previousPage" : "nextPage")}><Icon name="forward" /></button>
    {/if}
  {/snippet}
</ReaderFrame>

{#snippet side()}
  {#if panel === "contents" || panel === "bookmarks"}
    <div class="tabs">
      <button class={["plain", (panel === "contents") && "on"]} onclick={() => (panel = "contents")}>{t("contents")}</button>
      <button class={["plain", (panel === "bookmarks") && "on"]} onclick={() => (panel = "bookmarks")}>{t("bookmarks")}</button>
    </div>
    <div class="list">
      {#if panel === "contents"}
        {#each book?.toc ?? [] as entry}
          <button class="plain entry" style:padding-inline-start="{14 + entry.depth * 18}px" onclick={() => go(view?.follow(entry.path, entry.fragment))} dir="auto">{entry.label}</button>
        {:else}
          <p class="soft note">{t("noContents")}</p>
        {/each}
      {:else}
        {#each book?.bookmarks ?? [] as b (b.id)}
          <div class="mark">
            <button class="plain entry" onclick={() => go(view?.show(b.spine, { place: b.place }))}><span dir="auto">{b.excerpt || chapterAt(b.spine)}</span><small class="soft">{t("percentRead", { n: Math.round(b.percent * 100) })}</small></button>
            <button class="plain icon" onclick={async () => (book!.bookmarks = await api.deleteBookmark(id, b.id))} aria-label={t("removeBookmark")}><Icon name="close" size={15} /></button>
          </div>
        {:else}
          <p class="soft note">{t("noBookmarks")}</p>
        {/each}
      {/if}
    </div>
  {:else if panel === "search"}
    <form
      class="find"
      onsubmit={(e) => {
        e.preventDefault();
        search();
      }}
    >
      <!-- svelte-ignore a11y_autofocus -->
      <input type="search" bind:value={query} placeholder={t("searchInBook")} dir="auto" autofocus />
      <button class="icon" aria-label={t("search")}><Icon name={searching ? "refresh" : "search"} /></button>
    </form>
    {#if matchCount || searched}<p class="soft small note">{t("matches", { n: matchCount })}</p>{/if}
    <div class="list">
      {#each results as r (r.spine)}
        {#if chapterAt(r.spine)}<h3 class="soft small" dir="auto">{chapterAt(r.spine)}</h3>{/if}
        {#each r.matches as m}
          <button class="plain entry" onclick={() => openMatch(r.spine, m)}><span dir="auto">…{m.before}<mark>{m.hit}</mark>{m.after}…</span></button>
        {/each}
      {/each}
    </div>
  {:else if panel === "look"}
    <div class="look">
      <label>{t("layout")}
        <select value={look.layout} onchange={(e) => changeLook({ layout: e.currentTarget.value as Look["layout"] })}>
          <option value="pages">{t("layoutPages")}</option>
          <option value="scroll">{t("layoutScroll")}</option>
        </select>
      </label>
      <label>{t("font")}
        <select value={look.font} onchange={(e) => changeLook({ font: e.currentTarget.value as Look["font"] })}>
          <option value="book">{t("fontBook")}</option>
          <option value="serif">{t("fontSerif")}</option>
          <option value="sans">{t("fontSans")}</option>
        </select>
      </label>
      <label>{t("textSize")} <span class="soft">{i18n.number(look.size)}%</span>
        <input type="range" min="70" max="220" step="5" value={look.size} onchange={(e) => changeLook({ size: e.currentTarget.valueAsNumber })} />
      </label>
      <label>{t("lineSpacing")} <span class="soft">{i18n.number(look.spacing)}</span>
        <input type="range" min="1.2" max="2.4" step="0.1" value={look.spacing} onchange={(e) => changeLook({ spacing: e.currentTarget.valueAsNumber })} />
      </label>
      <label>{t("margins")}
        <input type="range" min="16" max="140" step="4" value={look.margin} onchange={(e) => changeLook({ margin: e.currentTarget.valueAsNumber })} />
      </label>
      <fieldset>
        <legend>{t("pageColor")}</legend>
        {#each ["app", "white", "sepia", "black"] as const as c}
          <label class="swatch"><input type="radio" name="color" checked={look.colors === c} onchange={() => changeLook({ colors: c })} />{t(`color_${c}`)}</label>
        {/each}
      </fieldset>
    </div>
  {/if}
{/snippet}

<style>
  .paper {
    height: 100%;
  }
  .failed {
    position: absolute;
    inset: 0;
    background: var(--bg);
  }
  .on {
    background: var(--hover);
    color: var(--accent);
  }
  input[type="range"] {
    flex: 1;
    min-width: 0;
  }
  .where {
    min-width: 170px;
    text-align: center;
  }
  .tabs {
    display: flex;
    gap: 4px;
    padding: 10px;
  }
  .list {
    flex: 1;
    overflow-y: auto;
    padding: 0 6px 20px;
  }
  .entry {
    display: block;
    width: 100%;
    padding: 8px 14px;
    line-height: 1.45;
    text-align: start;
  }
  .entry small {
    display: block;
  }
  .mark {
    display: flex;
    align-items: center;
  }
  .mark .entry {
    flex: 1;
    min-width: 0;
  }
  .note {
    padding: 6px 16px;
  }
  .find {
    display: flex;
    gap: 8px;
    padding: 12px;
  }
  .find input {
    flex: 1;
    min-width: 0;
  }
  .list h3 {
    padding: 12px 14px 2px;
    font-weight: 600;
  }
  mark {
    background: #f5c542;
    color: #111;
  }
  .look {
    display: flex;
    flex-direction: column;
    gap: 18px;
    padding: 20px;
    overflow-y: auto;
  }
  .look > label {
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 5px;
  }
  .look select,
  .look input[type="range"] {
    grid-column: 1 / -1;
  }
  fieldset {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
    margin: 0;
    padding: 0;
    border: 0;
  }
  legend {
    margin-bottom: 6px;
  }
  .swatch {
    display: flex;
    align-items: center;
    gap: 8px;
  }
</style>
