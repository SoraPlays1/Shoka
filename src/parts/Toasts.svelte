<script lang="ts">
  import { app } from "../lib/app.svelte";
  import { t } from "../lib/i18n.svelte";
  import Icon from "./Icon.svelte";
</script>

<div class="toasts" role="status">
  {#each app.toasts as toast (toast.id)}
    <div class={[toast.bad && "bad"]}>
      <span dir="auto" class="selectable">{toast.text}</span>
      <button class="plain icon" onclick={() => app.dismiss(toast.id)} aria-label={t("close")}><Icon name="close" size={15} /></button>
    </div>
  {/each}
</div>

<style>
  .toasts {
    position: fixed;
    bottom: 18px;
    inset-inline-end: 18px;
    z-index: 5;
    display: flex;
    flex-direction: column;
    gap: 8px;
    width: min(380px, 90vw);
  }
  .toasts > div {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 7px 6px 7px 14px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--panel);
    box-shadow: var(--shade);
  }
  :global([dir="rtl"]) .toasts > div {
    padding: 7px 14px 7px 6px;
  }
  .toasts > .bad {
    border-color: var(--bad);
  }
  span {
    overflow-wrap: anywhere;
  }
</style>
