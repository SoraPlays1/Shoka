<script lang="ts">
  import { api, coverUrl } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import { ask } from "../lib/ask.svelte";
  import { t } from "../lib/i18n.svelte";
  import AniListPicker from "../parts/AniListPicker.svelte";
  import Cover from "../parts/Cover.svelte";
  import Empty from "../parts/Empty.svelte";
  import Icon from "../parts/Icon.svelte";

  const status = $derived(app.anilist);
  const account = $derived(status?.account);
  let choosing = $state<{ manga_id: number; title: string } | null>(null);
  const run = (work: Promise<unknown>) => work.catch((e) => app.fail(e));

  // Reading and changes made on AniList itself count too.
  api.anilistRefresh().catch(() => {});

  async function unlink() {
    if (await ask({ title: t("anilistUnlinkTitle"), text: t("anilistUnlinkText"), yes: t("anilistUnlink"), danger: true })) run(api.anilistUnlink());
  }
</script>

<div class="page">
  {#if app.linking}
    <Empty title={t("anilistWaiting")} text={t("anilistWaitingText")}>
      <button onclick={() => run(api.anilistCancelLink())}>{t("cancel")}</button>
    </Empty>
  {:else if status && account}
    <header>
      {#if account.picture}<img src={coverUrl(account.picture)} alt="" />{/if}
      <div class="who">
        <h1 class="selectable" dir="auto">{account.name}</h1>
        <p class="soft">{t("anilistMangaCount", { n: account.manga })} · {t("anilistChaptersRead", { n: account.chapters })}</p>
      </div>
      <button onclick={() => run(api.openLink(account.url))}><Icon name="outside" />{t("anilistProfile")}</button>
      <button class="plain" onclick={unlink}>{t("anilistUnlink")}</button>
    </header>

    <div class="rows">
      {#if status.signed_out}
        <div class="row">
          <div class="grow">{t("anilistSignedOut")}<div class="soft small">{t("anilistSignedOutText")}</div></div>
          <button class="main" onclick={() => app.linkAniList()}>{t("anilistLinkAgain")}</button>
        </div>
      {:else if status.waiting}
        <div class="row">
          <div class="grow">{t("anilistSending", { n: status.waiting })}<div class="soft small">{t("anilistSendingText")}</div></div>
          <span class="spin soft"><Icon name="refresh" /></span>
        </div>
      {:else}
        <div class="row">
          <div class="grow">{t("anilistUpToDate")}<div class="soft small">{t("anilistUpToDateText")}</div></div>
          <span class="tick"><Icon name="check" /></span>
        </div>
      {/if}
      {#if status.off_manga || status.off_books}
        <div class="row">
          <div class="grow">{status.off_manga ? t("anilistOff", { n: status.off_manga }) : t("anilistOffBooks")}</div>
          <button onclick={() => run(api.anilistAddAll())} disabled={status.signed_out}>{t("anilistAddThem")}</button>
        </div>
      {/if}
    </div>

    {#if status.unmatched.length}
      <h2>{t("anilistUnmatched")}</h2>
      <p class="soft hint">{t("anilistUnmatchedText")}</p>
      <div class="rows">
        {#each status.unmatched as m (m.manga_id)}
          <div class="row">
            <span class="thumb"><Cover cover={m.cover} title={m.title} /></span>
            <span class="grow oneline" dir="auto">{m.title}</span>
            <button class="plain" onclick={() => run(api.anilistSetSending(m.manga_id, false))}>{t("anilistLeaveOut")}</button>
            <button onclick={() => (choosing = m)} disabled={status.signed_out}>{t("anilistChoose")}</button>
          </div>
        {/each}
      </div>
    {/if}
  {:else}
    <Empty title={t("anilistLinkTitle")} text={t("anilistLinkText")}>
      <button class="main" onclick={() => app.linkAniList()}>{t("anilistLink")}</button>
      <button onclick={() => run(api.openLink("https://anilist.co/signup"))}><Icon name="outside" />{t("anilistCreate")}</button>
    </Empty>
  {/if}
</div>
{#if choosing}
  <AniListPicker manga={choosing.manga_id} title={choosing.title} onclose={() => (choosing = null)} />
{/if}

<style>
  header {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px;
    max-width: 860px;
    margin-bottom: 18px;
  }
  header img {
    width: 84px;
    height: 84px;
    margin-inline-end: 10px;
    border-radius: 50%;
    object-fit: cover;
  }
  .who {
    flex: 1 1 220px;
    min-width: 0;
  }
  h2 {
    margin-top: 28px;
  }
  .hint {
    margin-bottom: 6px;
  }
  .thumb {
    width: 34px;
    flex: none;
  }
  .spin,
  .tick {
    display: inline-flex;
    margin-inline-end: 10px;
  }
  .tick {
    color: var(--accent);
  }
</style>
