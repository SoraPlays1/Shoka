<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { api, type ReadingMode } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import { ask } from "../lib/ask.svelte";
  import { t } from "../lib/i18n.svelte";
  import AutoScrollTime from "../reader/AutoScrollTime.svelte";

  let busy = $state(false);
  const set = (key: string, value: string | null) => app.set(key, value).catch((e) => app.fail(e));

  async function run(work: () => Promise<unknown>) {
    busy = true;
    try {
      await work();
    } catch (e) {
      app.fail(e);
    } finally {
      busy = false;
    }
  }
  async function moveFiles() {
    const parent = await open({ directory: true });
    if (!parent) return;
    const answer = await ask({ title: t("moveLibrary"), text: t("moveLibraryText", { folder: parent }), yes: t("move") });
    if (answer)
      run(async () => {
        app.settings.files_dir = await api.moveFilesDir(parent);
        app.say(t("moved"));
      });
  }
  async function pickLocal() {
    const dir = await open({ directory: true });
    if (dir)
      run(async () => {
        const n = await api.setLocalMangaDir(dir);
        app.settings.local_manga_dir = dir;
        app.say(t("mangaFound", { n }), n === 0);
      });
  }
  const forgetLocal = () =>
    run(async () => {
      await api.setLocalMangaDir(null);
      delete app.settings.local_manga_dir;
    });
  const restore = () => run(async () => app.say(t("restored", { n: await api.restoreHiddenLocalManga() })));
</script>

<div class="page">
  <div class="bar"><h1>{t("settings")}</h1></div>
  <div class="rows">
    <div class="row">
      <label class="grow" for="language">{t("language")}</label>
      <select id="language" value={app.settings.language ?? "en"} onchange={(e) => set("language", e.currentTarget.value)}>
        <option value="en">English</option>
        <option value="ar">العربية</option>
      </select>
    </div>
    <div class="row">
      <label class="grow" for="theme">{t("theme")}</label>
      <select id="theme" value={app.settings.theme ?? "system"} onchange={(e) => set("theme", e.currentTarget.value)}>
        <option value="system">{t("themeSystem")}</option>
        <option value="light">{t("themeLight")}</option>
        <option value="dark">{t("themeDark")}</option>
      </select>
    </div>
    <div class="row">
      <label class="grow" for="mode">{t("readingDirection")}<br /><span class="soft small">{t("readingDirectionText")}</span></label>
      <select
        id="mode"
        value={app.mangaView.mode}
        onchange={(e) => {
          app.mangaView.mode = e.currentTarget.value as ReadingMode;
          app.saveView("manga");
        }}
      >
        <option value="rtl">{t("mode_rtl")}</option>
        <option value="ltr">{t("mode_ltr")}</option>
        <option value="vertical">{t("mode_vertical")}</option>
      </select>
    </div>
    <label class="row">
      <span class="grow">{t("autoScroll")}<br /><span class="soft small">{t("autoScrollText")}</span></span>
      <input type="checkbox" checked={app.autoScroll.on} onchange={(e) => app.setAutoScroll({ on: e.currentTarget.checked })} />
    </label>
    {#if app.autoScroll.on}
      <div class="row">
        <span class="grow">{t("autoScrollTime")}</span>
        <AutoScrollTime />
      </div>
    {/if}

    <label class="row">
      <span class="grow">{t("discord")}<br /><span class="soft small">{t("discordText")}</span></span>
      <input type="checkbox" checked={app.settings.discord === "yes"} onchange={(e) => set("discord", e.currentTarget.checked ? "yes" : null)} />
    </label>

    <h2>{t("files")}</h2>
    <div class="row">
      <div class="grow">{t("libraryFolder")}<div class="soft small oneline selectable path">{app.settings.files_dir}</div></div>
      <button class="plain" onclick={() => api.openFolder("files").catch((e) => app.fail(e))}>{t("openFolder")}</button>
      <button onclick={moveFiles} disabled={busy}>{t("move")}</button>
    </div>
    <div class="row">
      <div class="grow">
        {t("localFolder")}<div class="soft small oneline selectable path">{app.settings.local_manga_dir ?? ""}</div>
        <div class="soft small">{t("localFolderText")}</div>
      </div>
      {#if app.settings.local_manga_dir}
        <button class="plain" onclick={restore} disabled={busy}>{t("restoreHidden")}</button>
        <button class="plain" onclick={forgetLocal} disabled={busy}>{t("stopUsing")}</button>
      {/if}
      <button onclick={pickLocal} disabled={busy}>{t(app.settings.local_manga_dir ? "change" : "chooseFolder")}</button>
    </div>

    <h2>{t("sources")}</h2>
    <label class="row">
      <span class="grow">{t("hideAdult")}<br /><span class="soft small">{t("hideAdultText")}</span></span>
      <input type="checkbox" checked={app.hideAdult} onchange={(e) => set("hide_adult", e.currentTarget.checked ? "yes" : null)} />
    </label>
    <label class="row">
      <span class={["grow", app.hideAdult && "soft"]}>{t("showAdult")}</span>
      <input type="checkbox" disabled={app.hideAdult} checked={app.showAdult} onchange={(e) => set("show_adult", e.currentTarget.checked ? "yes" : null)} />
    </label>

    <h2>{t("about")}</h2>
    <div class="row">
      <div class="grow">Shoka {app.settings.version}<div class="soft small">{t("privacy")}</div></div>
      <button class="plain" onclick={() => api.openFolder("logs").catch((e) => app.fail(e))}>{t("openLogs")}</button>
    </div>
  </div>
</div>

<style>
  h2 {
    margin: 28px 10px 2px;
  }
  .row {
    padding-block: 10px;
  }
  .path {
    direction: ltr;
    text-align: start;
  }
  :global([dir="rtl"]) .path {
    text-align: end;
  }
  input[type="checkbox"] {
    width: 18px;
    height: 18px;
  }
</style>
