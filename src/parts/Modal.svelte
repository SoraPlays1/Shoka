<script lang="ts">
  import type { Snippet } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import Icon from "./Icon.svelte";

  let { title, onclose, children, footer, width = 460 }: { title: string; onclose: () => void; children: Snippet; footer?: Snippet; width?: number } = $props();
  let dialog: HTMLDialogElement;
  $effect(() => dialog.showModal());
</script>

<dialog
  bind:this={dialog}
  style:width="min({width}px, 92vw)"
  oncancel={(e) => {
    e.preventDefault();
    onclose();
  }}
  onclick={(e) => e.target === dialog && onclose()}
>
  <div class="inside">
    <header>
      <h2 dir="auto">{title}</h2>
      <button class="plain icon" onclick={onclose} aria-label={t("close")}><Icon name="close" /></button>
    </header>
    <div class="body">{@render children()}</div>
    {#if footer}<footer>{@render footer()}</footer>{/if}
  </div>
</dialog>

<style>
  dialog {
    max-height: 88vh;
    padding: 0;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--panel);
    color: var(--ink);
    box-shadow: 0 24px 60px -12px #0008;
  }
  dialog::backdrop {
    background: #0a12108c;
  }
  .inside {
    display: flex;
    flex-direction: column;
    max-height: 88vh;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 14px 12px 10px 20px;
  }
  :global([dir="rtl"]) header {
    padding: 14px 20px 10px 12px;
  }
  .body {
    padding: 4px 20px 20px;
    overflow-y: auto;
  }
  footer {
    display: flex;
    justify-content: flex-end;
    flex-wrap: wrap;
    gap: 10px;
    padding: 12px 20px;
    border-top: 1px solid var(--line);
  }
</style>
