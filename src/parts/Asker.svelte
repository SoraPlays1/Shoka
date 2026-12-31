<script lang="ts">
  import { asking } from "../lib/ask.svelte";
  import { t } from "../lib/i18n.svelte";
  import Modal from "./Modal.svelte";

  let text = $state("");
  let checked = $state(false);
  $effect(() => {
    text = asking.question?.input ?? "";
    checked = false;
  });
  const q = $derived(asking.question);
  const wantsText = $derived(asking.question?.input !== undefined);
  const focus = (el: HTMLElement) => el.focus();
</script>

{#if q}
  <Modal title={q.title} onclose={() => asking.answer(null)} width={420}>
    <form
      id="asker"
      onsubmit={(e) => {
        e.preventDefault();
        asking.answer({ text: text.trim(), checked });
      }}
    >
      {#if q.text}<p>{q.text}</p>{/if}
      {#if wantsText}<input bind:value={text} placeholder={q.placeholder} dir="auto" {@attach focus} />{/if}
      {#if q.option}<label><input type="checkbox" bind:checked /> {q.option}</label>{/if}
    </form>
    {#snippet footer()}
      <button onclick={() => asking.answer(null)}>{q.no ?? t("cancel")}</button>
      <button class={q.danger ? "bad" : "main"} type="submit" form="asker" disabled={wantsText && !text.trim()}>{q.yes}</button>
    {/snippet}
  </Modal>
{/if}

<style>
  form {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  label {
    display: flex;
    align-items: center;
    gap: 8px;
  }
</style>
