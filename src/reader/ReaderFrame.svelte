<!-- The bars around whatever is being read. A tap in the middle of the page hides them. -->
<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import type { Snippet } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import Icon from "../parts/Icon.svelte";

  let {
    title,
    subtitle = "",
    bars,
    onback,
    tools,
    children,
    foot,
    panel,
  }: { title: string; subtitle?: string; bars: boolean; onback: () => void; tools: Snippet; children: Snippet; foot: Snippet; panel?: Snippet } = $props();

  let full = $state(false);
  export async function toggleFull() {
    full = !full;
    await getCurrentWindow().setFullscreen(full);
  }
  export const isFull = () => full;
  $effect(() => () => {
    if (full) getCurrentWindow().setFullscreen(false);
  });
</script>

<div class={["reader", bars && "bars"]}>
  <header inert={!bars}>
    <button class="plain icon" onclick={onback} title={t("back")} aria-label={t("back")}><Icon name="back" flips /></button>
    <div class="name"><b class="oneline" dir="auto">{title}</b>{#if subtitle}<span class="soft oneline" dir="auto">{subtitle}</span>{/if}</div>
    {@render tools()}
    <button class="plain icon" onclick={toggleFull} title={t("fullScreen")} aria-label={t("fullScreen")}><Icon name="full" /></button>
  </header>
  <main>
    {@render children()}
    {#if panel}<aside>{@render panel()}</aside>{/if}
  </main>
  <footer inert={!bars}>{@render foot()}</footer>
</div>

<style>
  .reader {
    display: grid;
    grid-template-rows: 0 1fr 0;
    height: 100vh;
    background: var(--panel);
  }
  .reader.bars {
    grid-template-rows: 48px 1fr 44px;
  }
  header,
  footer {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 10px;
    overflow: hidden;
    background: var(--side);
  }
  .name {
    display: flex;
    flex: 1;
    gap: 10px;
    min-width: 0;
  }
  main {
    position: relative;
    min-height: 0;
    overflow: hidden;
  }
  aside {
    position: absolute;
    inset-block: 0;
    inset-inline-end: 0;
    display: flex;
    flex-direction: column;
    width: min(360px, 90%);
    border-inline-start: 1px solid var(--line);
    background: var(--panel);
    box-shadow: 0 0 40px -10px #0007;
  }
  footer {
    gap: 14px;
    padding: 0 18px;
  }
</style>
