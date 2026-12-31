<!-- Where a manga or book stands with AniList. Shows nothing without a linked account, or for books AniList doesn't have. -->
<script lang="ts">
  import { api, type AniListListing } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import { t } from "../lib/i18n.svelte";
  import AniListPicker from "./AniListPicker.svelte";
  import Icon from "./Icon.svelte";

  let { manga, book, title }: { manga?: number; book?: number; title: string } = $props();
  let listing = $state<AniListListing | null>(null);
  let choosing = $state(false);
  const run = (work: Promise<unknown>) => work.catch((e) => app.fail(e));

  $effect(() => {
    if (!app.anilist?.account) return void (listing = null);
    run(api.anilistListing(manga !== undefined ? { manga } : { book: book! }).then((l) => (listing = l)));
  });
  const shown = $derived(listing && (manga !== undefined || listing.state === "on") ? listing : null);
</script>

{#if shown}
  <div>
    <span class="soft">AniList</span>
    {#if shown.state === "on"}
      <button class="plain" onclick={() => run(api.openLink(shown.url!))}><span class="oneline" dir="auto">{shown.title}</span><Icon name="outside" size={15} /></button>
      {#if manga !== undefined}<button class="plain soft" onclick={() => (choosing = true)}>{t("change")}</button>{/if}
    {:else if shown.state === "new"}
      <span class="state">{t("anilistNew")}</span>
    {:else if shown.state === "unmatched"}
      <span class="state">{t("anilistUnmatched")}</span>
      <button class="plain" onclick={() => (choosing = true)}>{t("anilistChoose")}</button>
    {:else}
      <span class="state">{t("anilistNotOnList")}</span>
      <button class="plain" onclick={() => run(api.anilistSetSending(manga!, true))}><Icon name="plus" size={16} />{t("add")}</button>
    {/if}
  </div>
{/if}
{#if choosing && manga !== undefined}
  <AniListPicker {manga} {title} change={shown?.state === "on"} onclose={() => (choosing = false)} />
{/if}

<style>
  div {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0 4px;
    min-height: 34px;
  }
  div > .soft:first-child {
    margin-inline-end: 12px;
  }
  .state {
    margin-inline-end: 4px;
  }
  button {
    max-width: 100%;
    padding: 5px 10px;
  }
  div > .soft:first-child + button {
    margin-inline-start: -10px;
  }
</style>
