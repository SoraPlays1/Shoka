<script lang="ts">
  import { api, type Download } from "../lib/api";
  import { app, codeText } from "../lib/app.svelte";
  import { t } from "../lib/i18n.svelte";
  import Empty from "../parts/Empty.svelte";
  import Icon from "../parts/Icon.svelte";

  let downloads = $state<Download[] | null>(null);
  $effect(() => {
    app.downloadsTick;
    api.downloads().then((d) => (downloads = d)).catch((e) => app.fail(e));
  });
  const failed = $derived((downloads ?? []).filter((d) => d.state === "failed").map((d) => d.chapter_id));
  const all = $derived((downloads ?? []).map((d) => d.chapter_id));
  const retry = (ids: number[]) => api.queueDownloads(ids).catch((e) => app.fail(e));
  const cancel = (ids: number[]) => api.cancelDownloads(ids).catch((e) => app.fail(e));
</script>

<div class="page">
  <div class="bar">
    <h1>{t("downloads")}</h1>
    {#if failed.length}<button onclick={() => retry(failed)}><Icon name="refresh" />{t("retryAll")}</button>{/if}
    {#if all.length}<button onclick={() => cancel(all)}>{t("cancelAll")}</button>{/if}
    <button onclick={() => api.openFolder("files").catch((e) => app.fail(e))}><Icon name="folder" />{t("openFolder")}</button>
  </div>
  {#if downloads?.length}
    <div class="rows">
      {#each downloads as d (d.chapter_id)}
        <div class="row">
          <div class="grow">
            <div class="oneline" dir="auto">{d.title}</div>
            <div class="soft small oneline" dir="auto">{d.chapter}</div>
            {#if d.state === "running"}<div class="meter"><i style:width="{d.total ? (d.done / d.total) * 100 : 0}%"></i></div>{/if}
          </div>
          {#if d.state === "failed"}
            <span class="badtext small">{codeText(d.error ?? "other")}</span>
            <button class="plain icon" onclick={() => retry([d.chapter_id])} title={t("tryAgain")} aria-label={t("tryAgain")}><Icon name="refresh" /></button>
          {:else}
            <span class="soft small">{d.state === "running" ? t("pageOf", { n: d.done, total: d.total }) : t("queued")}</span>
          {/if}
          <button class="plain icon" onclick={() => cancel([d.chapter_id])} title={t("cancelDownload")} aria-label={t("cancelDownload")}><Icon name="close" size={16} /></button>
        </div>
      {/each}
    </div>
  {:else if downloads}
    <Empty title={t("noDownloads")} text={t("noDownloadsText")} />
  {/if}
</div>

<style>
  .meter {
    margin-top: 6px;
  }
</style>
