<script lang="ts">
  import { api } from "../lib/api";
  import { app, type Route } from "../lib/app.svelte";
  import { i18n, t } from "../lib/i18n.svelte";
  import Icon from "./Icon.svelte";

  const places = ["manga", "books", "browse", "updates", "history", "downloads", "settings"] as const;
  const active = $derived(app.trail[0].page);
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
    <button class={["plain", (active === p) && "on", (p === "settings") && "last"]} onclick={() => app.go({ page: p } as Route)} aria-current={active === p ? "page" : undefined} title={t(p)}>
      <Icon name={p} size={20} />
      <span class="label">{t(p)}</span>
      {#if p === "downloads" && queued}<span class="count">{i18n.number(queued)}</span>{/if}
    </button>
  {/each}
  {#if app.release}
    <button class="main update" onclick={() => api.openLink(app.release!.url).catch((e) => app.fail(e))} title={t("newVersion", { version: app.release.version })}>
      <Icon name="downloads" size={18} /><span class="label">{t("newVersion", { version: app.release.version })}</span>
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
  .last {
    margin-top: auto;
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
      justify-content: center;
      padding: 0;
    }
  }
</style>
