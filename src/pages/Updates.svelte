<script lang="ts">
  import { api, type Update } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import { i18n, t } from "../lib/i18n.svelte";
  import { place } from "../lib/places.svelte";
  import Cover from "../parts/Cover.svelte";
  import Empty from "../parts/Empty.svelte";
  import Icon from "../parts/Icon.svelte";

  let updates = $state<Update[] | null>(null);
  $effect(() => {
    app.libraryTick;
    app.downloadsTick;
    api.updates().then((u) => (updates = u)).catch((e) => app.fail(e));
  });
  const ready = $derived(!!updates?.length);
  const days = $derived(Object.entries(Object.groupBy(updates ?? [], (u) => i18n.day(u.chapter.found_at ?? 0))));
  const lastCheck = $derived(Number(app.settings.last_check ?? 0));

  async function check() {
    app.checking = { done: 0, total: 0 };
    try {
      await api.checkForChapters(false);
      app.settings.last_check = String(Math.floor(Date.now() / 1000));
    } catch (e) {
      app.checking = null;
      app.fail(e);
    }
  }
</script>

<div class="page" {@attach place(ready)}>
  <div class="bar">
    <h1>{t("updates")}</h1>
    {#if app.checking?.total}<span class="soft small">{t("checkingProgress", { n: app.checking.done, total: app.checking.total })}</span>
    {:else if lastCheck}<span class="soft small">{t("lastChecked", { day: i18n.day(lastCheck) })}</span>{/if}
    <button class="main" onclick={check} disabled={!!app.checking}><span class={[!!app.checking && "spin"]} style:display="inline-flex"><Icon name="refresh" /></span>{t("checkNow")}</button>
  </div>
  {#each days as [day, list] (day)}
    <h2 class="day">{day}</h2>
    <div class="rows">
      {#each list ?? [] as u (u.chapter.id)}
        <div class={["row", u.chapter.read && "soft"]}>
          <button class="plain thumb" onclick={() => app.go({ page: "manga-details", id: u.manga_id })} aria-label={u.title}><Cover cover={u.cover} title={u.title} /></button>
          <button class="plain grow name" onclick={() => app.go({ page: "read-manga", manga: u.manga_id, chapter: u.chapter.id })}>
            <span class="oneline" dir="auto">{u.title}</span><small class="soft oneline" dir="auto">{u.chapter.name}</small>
          </button>
          {#if u.chapter.downloaded}<span class="soft small">{t("downloaded")}</span>
          {:else if u.chapter.download_state && u.chapter.download_state !== "failed"}<span class="soft small">{t("queued")}</span>
          {:else}<button class="plain icon" onclick={() => api.queueDownloads([u.chapter.id]).catch((e) => app.fail(e))} title={t("download")} aria-label={t("download")}><Icon name="downloads" /></button>{/if}
        </div>
      {/each}
    </div>
  {:else}
    {#if updates}<Empty title={t("noUpdates")} text={t("noUpdatesText")} />{/if}
  {/each}
</div>

<style>
  .thumb {
    width: 38px;
    height: 54px;
    padding: 0;
  }
  .name {
    display: block;
    text-align: start;
  }
  .name > * {
    display: block;
  }
</style>
