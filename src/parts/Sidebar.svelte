<script lang="ts">
  import { api, coverUrl } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import { i18n, t } from "../lib/i18n.svelte";
  import type { Route } from "../lib/trail";
  import Icon from "./Icon.svelte";

  const places = $derived((["manga", "comics", "books", "browse", "updates", "history", "downloads", "anilist", "settings"] as const).filter((p) => p !== "anilist" || app.anilist?.available));
  const account = $derived(app.anilist?.account);
  const active = $derived(app.trail[0].page);
  const downloading = $derived(app.update === "ready" ? null : app.update);
  const updateLabel = $derived(
    downloading
      ? t("updateDownloading", { n: Math.round((downloading.done / downloading.total) * 100) })
      : app.update === "ready"
        ? t("updateRestart")
        : t("newVersion", { version: app.release?.version ?? "" }),
  );
  let queued = $state(0);
  $effect(() => {
    app.downloadsTick;
    api
      .downloads()
      .then((d) => (queued = d.filter((x) => x.state !== "failed").length))
      .catch(() => {});
  });
</script>

<nav>
  {#each places as p}
    <button class={["plain", (active === p) && "on", (p === "settings") && "last", (p === "anilist") && "account"]} onclick={() => app.go({ page: p } as Route)} aria-current={active === p ? "page" : undefined} title={t(p)}>
      {#if p === "anilist" && account?.picture}<img src={coverUrl(account.picture)} alt="" />{:else}<Icon name={p} size={20} />{/if}
      <span class="label oneline" dir="auto">{p === "anilist" && account ? account.name : t(p)}</span>
      {#if p === "anilist" && app.anilist?.signed_out}<span class="alert" aria-label={t("anilistSignedOut")}>!</span>{/if}
      {#if p === "downloads" && queued}<span class="count">{i18n.number(queued)}</span>{/if}
    </button>
  {/each}
  {#if app.release}
    <button class="main update" onclick={() => app.getUpdate()} disabled={!!downloading} title={updateLabel}>
      <Icon name={app.update === "ready" ? "refresh" : "downloads"} size={18} /><span class="label">{updateLabel}</span>
    </button>
  {/if}
</nav>

<style>
  nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 20px 10px 14px;
    background: var(--side);
  }
  button {
    justify-content: flex-start;
    gap: 12px;
    min-height: 40px;
    padding: 5px 12px;
  }
  .on {
    background: var(--panel);
    font-weight: 600;
  }
  .on :global(svg) {
    color: var(--accent);
  }
  .count {
    margin-inline-start: auto;
    color: var(--soft);
    font-weight: 400;
  }
  .last:not(.account + .last),
  .account {
    margin-top: auto;
  }
  img {
    width: 26px;
    height: 26px;
    margin: -3px;
    border-radius: 50%;
    object-fit: cover;
  }
  .alert {
    flex: none;
    width: 18px;
    margin-inline-start: auto;
    border-radius: 9px;
    background: var(--accent);
    color: var(--accent-ink);
    font-size: 12px;
    font-weight: 600;
    line-height: 18px;
    text-align: center;
  }
  .update {
    margin-top: 8px;
    text-align: start;
  }
  @media (max-width: 900px) {
    .label,
    .count {
      display: none;
    }
    button {
      position: relative;
      justify-content: center;
      padding: 0;
    }
    .alert {
      position: absolute;
      top: 0;
      inset-inline-end: 0;
    }
  }
</style>
