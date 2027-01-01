<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { api, remoteImageUrl, type EngineStatus, type Extension, type Rating, type Source } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import { ask } from "../lib/ask.svelte";
  import { i18n, t } from "../lib/i18n.svelte";
  import { place } from "../lib/places.svelte";
  import { allowedSources, sourcesIn } from "../lib/sources";
  import Empty from "../parts/Empty.svelte";
  import Icon from "../parts/Icon.svelte";

  let { tab = "sources" }: { tab?: "sources" | "extensions" } = $props();

  let engine = $state<EngineStatus | null>(null);
  let sources = $state<Source[] | null>(null);
  let extensions = $state<Extension[] | null>(null);
  let repos = $state<{ url: string; name: string }[]>([]);
  let progress = $state<[number, number] | null>(null);
  let working = $state<string[]>([]);
  let adding = $state(false);
  let failed = $state(false);
  let query = $state("");
  let lang = $state("");
  let limit = $state(80);

  async function load(which: "sources" | "extensions") {
    failed = false;
    try {
      engine = await api.engineStatus();
      if (!engine.installed) return;
      if (which === "sources") sources = await api.sources();
      else [repos, extensions] = [await api.repos(), await api.extensions()];
    } catch (e) {
      failed = true;
      app.fail(e);
    }
  }
  $effect(() => {
    query = "";
    load(tab);
  });

  const megabytes = (bytes: number) => Math.round(bytes / 1_000_000);

  async function install() {
    const stop = await listen<[number, number]>("engine-progress", ({ payload }) => (progress = payload));
    try {
      progress = [0, engine?.download_bytes ?? 1];
      await api.installEngine();
      engine = await api.engineStatus();
      return true;
    } catch (e) {
      app.fail(e);
      return false;
    } finally {
      stop();
      progress = null;
    }
  }

  async function addRepo() {
    engine ??= await api.engineStatus();
    if (!engine.supported) return app.say(t("windowsOnly"), true);
    const answer = await ask({ title: t("addRepo"), text: t("addRepoWarning"), input: "", placeholder: "https://", yes: t("addRepoYes") });
    if (!answer) return;
    if (!engine.installed) {
      const yes = await ask({ title: t("engineTitle"), text: t("engineText", { n: megabytes(engine.download_bytes) }), yes: t("downloadNow") });
      if (!yes || !(await install())) return;
    }
    adding = true;
    const add = async (): Promise<void> => {
      try {
        await api.addRepo(answer.text);
        app.replace({ page: "browse", tab: "extensions" });
        await load("extensions");
      } catch (e) {
        if (await app.recover(e)) await add();
      }
    };
    await add();
    adding = false;
  }
  async function removeRepo(url: string, name: string) {
    const answer = await ask({ title: t("removeNamed", { name }), text: t("removeRepoText"), yes: t("remove"), danger: true });
    if (!answer) return;
    await api.removeRepo(url).catch((e) => app.fail(e));
    load("extensions");
  }
  async function change(ids: string[], action: "install" | "update" | "uninstall") {
    working = [...working, ...ids];
    try {
      await api.changeExtensions(ids, action);
      extensions = await api.extensions();
      if (action === "uninstall") app.sourcesLeft((await api.sources()).map((s) => s.id));
    } catch (e) {
      app.fail(e);
    } finally {
      working = working.filter((id) => !ids.includes(id));
    }
  }

  const byName = (codes: string[]) => codes.sort((a, b) => i18n.language(a).localeCompare(i18n.language(b), i18n.lang));
  const languages = $derived(byName([...new Set((extensions ?? []).map((e) => e.lang))]));
  const allowed = $derived((extensions ?? []).filter((e) => (app.hideAdult ? !e.all_adult : app.showAdult || e.rating !== "adult" || e.installed)));
  const hidden = $derived((extensions?.length ?? 0) - allowed.length);
  const matching = $derived(allowed.filter((e) => (!lang || e.lang === lang || e.lang === "all") && e.name.toLowerCase().includes(query.trim().toLowerCase())));
  const updates = $derived(allowed.filter((e) => e.has_update).map((e) => e.id));
  const visibleSources = $derived(allowedSources(sources ?? [], app.showAdult, app.hideAdult));
  const hiddenSources = $derived((sources?.length ?? 0) - visibleSources.length);
  const sourceLanguages = $derived(byName([...new Set(visibleSources.map((s) => s.lang))]));
  // A remembered language may have left with its extension.
  const sourceLang = $derived(sourceLanguages.includes(app.libraryView.sourceLang) ? app.libraryView.sourceLang : "");
  const shownSources = $derived(sourcesIn(visibleSources, sourceLang, i18n.lang).filter((s) => s.name.toLowerCase().includes(query.trim().toLowerCase())));
  const ready = $derived(!!(tab === "sources" ? sources : extensions));
  const badge = (rating: Rating) => (rating === "adult" ? "18+" : rating === "mixed" ? t("adultSome") : "");
</script>

{#snippet logo(icon: string)}
  <img class="logo" src={remoteImageUrl(icon)} alt="" loading="lazy" onerror={(e) => ((e.currentTarget as HTMLElement).style.visibility = "hidden")} />
{/snippet}
{#snippet adultNote(n: number)}
  <p class="soft small note">{t("adultHidden", { n })} <button class="plain small" onclick={() => app.go({ page: "settings" })}>{t("settings")}</button></p>
{/snippet}

<div class="page" {@attach place(ready)}>
  <div class="bar">
    <h1>{t("browse")}</h1>
    {#if engine?.installed}
      <button class={["plain tab", (tab === "sources") && "on"]} onclick={() => app.replace({ page: "browse", tab: "sources" })}>{t("sources")}</button>
      <button class={["plain tab", (tab === "extensions") && "on"]} onclick={() => app.replace({ page: "browse", tab: "extensions" })}>{t("extensions")}</button>
      <button class="main" onclick={() => app.go({ page: "search-all" })}><Icon name="search" />{t("searchAll")}</button>
    {/if}
  </div>

  {#if progress}
    <Empty title={t("downloadingEngine")} text={t("downloadedOf", { n: megabytes(progress[0]), total: megabytes(progress[1]) })}>
      <div class="meter wide"><i style:width="{(progress[0] / progress[1]) * 100}%"></i></div>
    </Empty>
  {:else if engine && !engine.installed}
    <Empty title={t("noSources")} text={t("noSourcesText")}>
      <button class="main" onclick={addRepo} disabled={adding}><Icon name="plus" />{t("addRepo")}</button>
    </Empty>
  {:else if failed}
    <Empty title={t("engineProblem")}><button class="main" onclick={() => load(tab)}>{t("tryAgain")}</button></Empty>
  {:else if tab === "sources"}
    {#if !sources}
      <Empty title={t("startingEngine")} />
    {:else if visibleSources.length}
      {#if visibleSources.length > 8}
        <div class="bar">
          <input type="search" bind:value={query} placeholder={t("searchSources")} dir="auto" />
          <select
            value={sourceLang}
            onchange={(e) => {
              app.libraryView.sourceLang = e.currentTarget.value;
              app.saveView("library");
            }}
            aria-label={t("language")}
          >
            <option value="">{t("allLanguages")}</option>
            {#each sourceLanguages.filter((l) => l !== "all") as l}<option value={l}>{i18n.language(l)}</option>{/each}
          </select>
        </div>
      {/if}
      <div class="rows">
        {#each shownSources as s (s.id)}
          <button class="plain row link" onclick={() => app.go({ page: "source", id: s.id, name: s.name, hasLatest: s.has_latest })}>
            {@render logo(s.icon)}
            <span class="grow oneline" dir="auto">{s.name}</span>
            {#if s.rating !== "everyone"}<span class="soft small">{badge(s.rating)}</span>{/if}
            <span class="soft small">{i18n.language(s.lang)}</span>
          </button>
        {:else}
          <Empty title={t("nothingHere")} text={t("tryAnotherSearch")} />
        {/each}
      </div>
      {#if hiddenSources}{@render adultNote(hiddenSources)}{/if}
    {:else}
      <Empty title={t("noSources")} text={t("noSourcesInstalled")}>
        <button class="main" onclick={() => app.replace({ page: "browse", tab: "extensions" })}><Icon name="puzzle" />{t("extensions")}</button>
      </Empty>
      {#if hiddenSources}{@render adultNote(hiddenSources)}{/if}
    {/if}
  {:else if !extensions}
    <Empty title={t("startingEngine")} />
  {:else}
    <div class="repos">
      {#each repos as r (r.url)}
        <div class="row">
          <div class="grow"><div class="oneline" dir="auto">{r.name || r.url}</div><div class="soft small oneline" dir="ltr">{r.url}</div></div>
          <button class="plain" onclick={() => removeRepo(r.url, r.name || r.url)}>{t("remove")}</button>
        </div>
      {/each}
      <button onclick={addRepo} disabled={adding}><Icon name={adding ? "refresh" : "plus"} />{t("addRepo")}</button>
    </div>
    {#if extensions.length}
      <div class="bar">
        <input type="search" bind:value={query} placeholder={t("searchExtensions")} dir="auto" />
        <select bind:value={lang} aria-label={t("language")}>
          <option value="">{t("allLanguages")}</option>
          {#each languages.filter((l) => l !== "all") as l}<option value={l}>{i18n.language(l)}</option>{/each}
        </select>
        {#if updates.length}<button class="main" onclick={() => change(updates, "update")} disabled={working.length > 0}>{t("updateAll", { n: updates.length })}</button>{/if}
      </div>
      <div class="rows">
        {#each matching.slice(0, limit) as e (e.id)}
          <div class="row">
            {@render logo(e.icon)}
            <div class="grow"><div class="oneline" dir="auto">{e.name}</div><div class="soft small">{[i18n.language(e.lang), e.version, badge(e.rating)].filter(Boolean).join(" · ")}</div></div>
            {#if e.has_update}<button class="main" disabled={working.includes(e.id)} onclick={() => change([e.id], "update")}>{t("update")}</button>{/if}
            {#if e.installed}
              <button class="plain" disabled={working.includes(e.id)} onclick={() => change([e.id], "uninstall")}>{t("remove")}</button>
            {:else}
              <button disabled={working.includes(e.id)} onclick={() => change([e.id], "install")}>{t(working.includes(e.id) ? "installing" : "install")}</button>
            {/if}
          </div>
        {:else}
          <Empty title={t("nothingHere")} text={t("tryAnotherSearch")} />
        {/each}
      </div>
      {#if matching.length > limit}<button class="more" onclick={() => (limit += 80)}>{t("showMore")}</button>{/if}
      {#if hidden}{@render adultNote(hidden)}{/if}
    {:else}
      <Empty title={t(repos.length ? "emptyRepo" : "noRepos")} />
    {/if}
  {/if}
</div>

<style>
  .logo {
    width: 38px;
    height: 38px;
    border-radius: 8px;
    object-fit: contain;
  }
  button.row {
    width: 100%;
    border-radius: 0;
    border-bottom: 1px solid var(--line);
    text-align: start;
  }
  .repos {
    max-width: 860px;
    margin-bottom: 24px;
  }
  .repos > button {
    margin-top: 12px;
  }
  .note {
    margin-top: 16px;
  }
  .more {
    margin-top: 16px;
  }
  .wide {
    width: 320px;
    height: 6px;
  }
</style>
