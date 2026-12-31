<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { api, pageUrl, type Chapter, type Manga, type ReadingMode } from "../lib/api";
  import { app, errorText, siteOf } from "../lib/app.svelte";
  import { t } from "../lib/i18n.svelte";
  import Empty from "../parts/Empty.svelte";
  import Icon from "../parts/Icon.svelte";
  import SiteCheck from "../parts/SiteCheck.svelte";
  import AutoScroll from "./AutoScroll.svelte";
  import { Magnifier } from "./magnifier.svelte";
  import ReaderFrame from "./ReaderFrame.svelte";
  import { spreads } from "./spreads";

  let { manga: mangaId, chapter: chapterId }: { manga: number; chapter: number } = $props();

  let frame: ReaderFrame;
  let stage = $state<HTMLElement>();
  let sheet = $state<HTMLElement>();
  let strip = $state<HTMLElement>();
  const magnifier = new Magnifier(
    () => sheet,
    () => strip,
  );
  let manga = $state<Manga | null>(null);
  let chapters = $state<Chapter[]>([]);
  let count = $state(0);
  let page = $state(0);
  /** Past the last page, where the next chapter is offered. */
  let ended = $state(false);
  let failed = $state("");
  let site = $state("");
  let bars = $state(true);
  const wide = new SvelteSet<number>();
  const broken = new SvelteSet<number>();
  const loaded = new SvelteSet<number>();
  let retries = $state<Record<number, number>>({});
  let saveTimer = 0;

  const mode = $derived<ReadingMode>(manga?.reading_mode ?? app.mangaView.mode);
  const pairs = $derived(spreads(count, app.mangaView.double, wide));
  const spread = $derived(Math.max(0, pairs.findIndex((s) => s.includes(page))));
  const index = $derived(chapters.findIndex((c) => c.id === chapterId));
  const chapter = $derived(chapters[index]);
  const nextChapter = $derived(chapters[index + 1]);
  const previousChapter = $derived(chapters[index - 1]);

  onMount(() => {
    load();
    return flush;
  });

  async function load() {
    failed = site = "";
    try {
      const data = await api.manga(mangaId);
      ({ manga, chapters } = data);
      const n = await api.pageCount(chapterId);
      const c = data.chapters.find((c) => c.id === chapterId);
      page = c && !c.read ? Math.min(c.last_page, n - 1) : 0;
      count = n;
      save();
      if (mode === "vertical") {
        await tick();
        magnifier.center();
        scrollToPage(page);
      }
    } catch (e) {
      site = siteOf(e);
      failed = errorText(e);
    }
  }

  $effect(() => {
    if (count && chapter) app.reading = { manga: mangaId, line: t("readingNow", { place: `${chapter.name} · ${t("pageOfPages", { n: page + 1, total: count })}` }) };
  });

  let unsaved: number | null = null;
  function save() {
    // The furthest page on screen, so a two-page spread at the end counts as finished.
    unsaved = mode === "vertical" ? page : Math.max(...(pairs[spread] ?? [page]));
    clearTimeout(saveTimer);
    saveTimer = window.setTimeout(flush, 400);
  }
  function flush() {
    clearTimeout(saveTimer);
    if (unsaved === null || !count) return;
    api.saveChapterProgress(chapterId, unsaved, count).catch((e) => app.fail(e));
    unsaved = null;
  }

  const openChapter = (c: Chapter | undefined) => c && app.replace({ page: "read-manga", manga: mangaId, chapter: c.id });

  function next() {
    if (mode === "vertical") return strip?.scrollBy({ top: strip.clientHeight * 0.85, behavior: "smooth" });
    if (ended) return openChapter(nextChapter);
    if (spread < pairs.length - 1) {
      page = pairs[spread + 1][0];
      save();
    } else if (count) ended = true;
  }
  /** The page a vertical strip is on its way to. Pages have no height until they load, so it moves each time one above it does. */
  let aim = $state<number | null>(null);
  /** Changes with every movement in a vertical strip, where a page can be many screens long. */
  let moves = $state(0);
  let atBottom = $state(false);
  const over = $derived(mode === "vertical" ? atBottom : ended);
  const onScreen = $derived(mode === "vertical" ? [page] : (pairs[spread] ?? []));
  // Someone who zoomed in on a page is still looking at it.
  const closeUp = $derived(mode !== "vertical" && magnifier.scale > 1);
  const autoReady = $derived(count > 0 && aim === null && !closeUp && (over ? !!nextChapter : onScreen.every((n) => loaded.has(n))));
  const autoTurn = () => (over ? openChapter(nextChapter) : next());

  const shown = $derived(`${mode} ${ended} ${onScreen}`);
  $effect(() => {
    void shown;
    untrack(() => magnifier.turned());
  });
  $effect(() => {
    const watch = new ResizeObserver(() => magnifier.refit());
    watch.observe(stage!);
    return () => watch.disconnect();
  });

  function previous() {
    if (mode === "vertical") return strip?.scrollBy({ top: -strip.clientHeight * 0.85, behavior: "smooth" });
    if (ended) ended = false;
    else if (spread > 0) {
      page = pairs[spread - 1][0];
      save();
    } else openChapter(previousChapter);
  }
  function jump(to: number) {
    ended = false;
    page = to;
    if (mode === "vertical") scrollToPage(to);
    save();
  }

  function scrollToPage(n: number) {
    aim = n;
    keepAim();
  }
  function keepAim() {
    if (aim === null || !strip) return;
    const slots = [...strip.querySelectorAll<HTMLElement>("[data-page]")].slice(0, aim + 1);
    slots.at(-1)?.scrollIntoView();
    if (slots.every((s) => s.querySelector("img")?.complete ?? true)) aim = null;
  }
  function scrolled() {
    if (!strip || aim !== null) return;
    moves++;
    atBottom = strip.scrollTop + strip.clientHeight >= strip.scrollHeight - 4;
    const middle = strip.scrollTop + strip.clientHeight / 2;
    const all = [...strip.querySelectorAll<HTMLElement>("[data-page]")];
    let now = all.findLastIndex((el) => el.offsetTop <= middle);
    // The last page may be too short to ever reach the middle.
    const last = all.at(-1);
    if (last && last.offsetTop + last.offsetHeight <= strip.scrollTop + strip.clientHeight + 4) now = all.length - 1;
    if (now >= 0 && now !== page) {
      page = now;
      save();
    }
  }

  function click(e: MouseEvent) {
    if (magnifier.click(e)) return;
    const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const x = (e.clientX - box.left) / box.width;
    if (mode === "vertical" || (x >= 0.33 && x <= 0.67)) bars = !bars;
    else if (x > 0.67 === (mode === "ltr")) next();
    else previous();
  }

  function key(e: KeyboardEvent) {
    if ((e.target as Element)?.closest?.("input, select")) return;
    if (magnifier.key(e)) {
      aim = null;
      return e.preventDefault();
    }
    if (e.ctrlKey || e.altKey || e.metaKey) return;
    aim = null;
    const forward = mode === "rtl" ? "ArrowLeft" : "ArrowRight";
    const backward = mode === "rtl" ? "ArrowRight" : "ArrowLeft";
    if (mode === "vertical" && (e.key === "ArrowDown" || e.key === "ArrowUp")) strip?.scrollBy({ top: e.key === "ArrowDown" ? 120 : -120 });
    else if ([forward, "PageDown", "ArrowDown"].includes(e.key) || (e.key === " " && !e.shiftKey)) next();
    else if ([backward, "PageUp", "ArrowUp"].includes(e.key) || (e.key === " " && e.shiftKey)) previous();
    else if (e.key === "f" || e.key === "F11") frame.toggleFull();
    else if (e.key === "Escape") {
      if (frame.isFull()) frame.toggleFull();
      else if (!bars) bars = true;
      else app.back();
    } else return;
    e.preventDefault();
  }

  let turned = 0;
  function wheel(e: WheelEvent) {
    aim = null;
    if (magnifier.wheel(e)) return;
    if (mode === "vertical" || e.timeStamp - turned < 220 || Math.abs(e.deltaY) < 8) return;
    turned = e.timeStamp;
    if (e.deltaY > 0) next();
    else previous();
  }

  async function setMode(value: ReadingMode) {
    if (!manga) return;
    manga.reading_mode = value;
    ended = false;
    await api.setReadingMode(mangaId, value).catch((e) => app.fail(e));
    if (value === "vertical") {
      await tick();
      magnifier.center();
      scrollToPage(page);
    }
  }

  const sized = (n: number) => (e: Event) => {
    const img = e.currentTarget as HTMLImageElement;
    broken.delete(n);
    loaded.add(n);
    keepAim();
    if (img.naturalWidth > img.naturalHeight) wide.add(n);
  };
  function failedToLoad(n: number) {
    broken.add(n);
    tick().then(keepAim);
  }
  function retry(n: number) {
    broken.delete(n);
    retries[n] = (retries[n] ?? 0) + 1;
  }
  // Fetch what comes next while the reader is still on this page.
  const ahead = $derived(pairs.slice(spread + 1, spread + 4).flat());
</script>

<!-- A quick hand can leave the page with its first movement. -->
<svelte:window onkeydown={key} onpointermove={(e) => magnifier.drag(e, stage!)} />

{#snippet picture(n: number)}
  {#if broken.has(n)}
    <button
      class="broken"
      onclick={(e) => {
        e.stopPropagation();
        retry(n);
      }}><Icon name="refresh" />{t("pageFailed", { n: n + 1 })}</button
    >
  {:else}
    <img src={pageUrl(chapterId, n, retries[n])} alt={t("pageNumber", { n: n + 1 })} onload={sized(n)} onerror={() => failedToLoad(n)} draggable="false" />
  {/if}
{/snippet}

{#snippet end()}
  <div class="end">
    <p class="soft">{t("chapterDone")}</p>
    <h2 dir="auto">{chapter?.name}</h2>
    {#if nextChapter}
      <button
        class="main"
        onclick={(e) => {
          e.stopPropagation();
          openChapter(nextChapter);
        }}>{t("nextChapterNamed", { name: nextChapter.name })}</button
      >
    {:else}
      <p>{t("lastChapter")}</p>
      <button
        onclick={(e) => {
          e.stopPropagation();
          app.back();
        }}>{t("back")}</button
      >
    {/if}
  </div>
{/snippet}

<ReaderFrame bind:this={frame} title={manga?.title ?? ""} subtitle={chapter?.name ?? ""} {bars} onback={() => app.back()}>
  {#snippet tools()}
    <AutoScroll at={`${spread} ${ended} ${moves}`} ready={autoReady} turn={autoTurn} />
    <button class={["plain icon", app.magnifier.on && "on"]} onclick={() => magnifier.toggle()} disabled={!magnifier.usable} title={t("magnifierText")} aria-label={t("magnifier")} aria-pressed={app.magnifier.on}><Icon name="zoom" /></button>
    <select value={mode} onchange={(e) => setMode(e.currentTarget.value as ReadingMode)} aria-label={t("readingDirection")}>
      <option value="rtl">{t("mode_rtl")}</option>
      <option value="ltr">{t("mode_ltr")}</option>
      <option value="vertical">{t("mode_vertical")}</option>
    </select>
    {#if mode !== "vertical"}
      <label class="two"><input type="checkbox" bind:checked={app.mangaView.double} onchange={() => app.saveView("manga")} />{t("twoPages")}</label>
    {/if}
  {/snippet}

  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div
    class={["stage", app.magnifier.on && magnifier.usable && (magnifier.scale > 1 ? "zoomed" : "aiming"), magnifier.dragging && "dragging"]}
    bind:this={stage}
    onclick={click}
    onwheel={wheel}
    onpointerdown={(e) => {
      aim = null;
      magnifier.press(e);
    }}
  >
    {#if site}
      <SiteCheck {site} onpassed={load} />
    {:else if failed}
      <Empty title={t("cannotOpenChapter")} text={failed}>
        <button class="main" onclick={load}>{t("tryAgain")}</button>
        <button onclick={() => app.back()}>{t("back")}</button>
      </Empty>
    {:else if !count}
      <div class="wait"><span class="spin"><Icon name="refresh" size={26} /></span></div>
    {:else if mode === "vertical"}
      <div class="strip" bind:this={strip} onscroll={scrolled} style:--zoom={app.magnifier.strip}>
        {#each { length: count } as _, n (n)}
          <div class="slot" data-page={n}>{@render picture(n)}</div>
        {/each}
        {@render end()}
      </div>
    {:else if ended}
      {@render end()}
    {:else}
      <div
        class={["spread", magnifier.glides && "glides"]}
        dir={mode}
        bind:this={sheet}
        style:transform={magnifier.view.scale > 1 ? `translate(${magnifier.view.x}px, ${magnifier.view.y}px) scale(${magnifier.view.scale})` : undefined}
      >
        {#each pairs[spread] ?? [] as n (n)}{@render picture(n)}{/each}
      </div>
      <div class="ahead" aria-hidden="true">
        {#each ahead as n (n)}<img src={pageUrl(chapterId, n, retries[n])} alt="" onload={sized(n)} />{/each}
      </div>
    {/if}
  </div>

  {#snippet foot()}
    <button class="plain" onclick={() => openChapter(previousChapter)} disabled={!previousChapter}><Icon name="back" size={16} flips /><span class="wide">{t("previousChapter")}</span></button>
    {#if count}
      <input type="range" min="0" max={count - 1} dir={mode === "rtl" ? "rtl" : "ltr"} value={page} oninput={(e) => jump(e.currentTarget.valueAsNumber)} aria-label={t("page")} />
      <span class="soft small">{t("pageOf", { n: page + 1, total: count })}</span>
    {:else}<span class="fill"></span>{/if}
    <button class="plain" onclick={() => openChapter(nextChapter)} disabled={!nextChapter}><span class="wide">{t("nextChapter")}</span><Icon name="forward" size={16} flips /></button>
  {/snippet}
</ReaderFrame>

<style>
  .stage {
    height: 100%;
    background: #0c1110;
    color: #e8eeeb;
    --soft: #9aaba6;
  }
  .on {
    background: var(--hover);
    color: var(--accent);
  }
  .aiming {
    cursor: zoom-in;
  }
  .zoomed {
    cursor: grab;
    touch-action: none;
    user-select: none;
  }
  .dragging {
    cursor: grabbing;
  }
  .spread {
    position: relative;
    transform-origin: 0 0;
    display: flex;
    align-items: center;
    justify-content: center;
    height: 100%;
  }
  .spread img {
    min-width: 0;
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
  }
  .spread img:not(:only-child) {
    max-width: 50%;
  }
  @media (prefers-reduced-motion: no-preference) {
    .glides {
      transition: transform 0.18s ease-out;
    }
  }
  .ahead {
    position: absolute;
    width: 0;
    height: 0;
    overflow: hidden;
  }
  .strip {
    position: relative;
    height: 100%;
    overflow: auto;
  }
  .slot {
    width: calc(min(100%, 860px) * var(--zoom));
    min-height: 240px;
    margin: 0 auto;
  }
  .slot img {
    display: block;
    width: 100%;
  }
  .slot:has(img) {
    min-height: 0;
  }
  .wait {
    display: grid;
    place-items: center;
    height: 100%;
  }
  .end {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    min-height: 60%;
    height: 100%;
    padding: 40px 20px;
    text-align: center;
  }
  .strip .end {
    position: sticky;
    inset-inline-start: 0;
    height: 70vh;
  }
  .end button:not(.main),
  .broken {
    border-color: #3f524d;
    background: #1b2523;
  }
  .broken {
    margin: 80px auto;
    display: flex;
  }
  .two {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 0 8px;
    white-space: nowrap;
  }
  input[type="range"],
  .fill {
    flex: 1;
    min-width: 0;
  }
  @media (max-width: 900px) {
    .wide {
      display: none;
    }
  }
</style>
