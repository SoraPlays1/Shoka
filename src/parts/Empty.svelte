<script lang="ts">
  import type { Snippet } from "svelte";
  let { title, text = "", children }: { title: string; text?: string; children?: Snippet } = $props();
</script>

<div>
  <h2>{title}</h2>
  {#if text}<p class="soft">{text}</p>{/if}
  {#if children}<span>{@render children()}</span>{/if}
</div>

<style>
  div {
    max-width: 440px;
    padding: 9vh 0;
    margin: 0 auto;
    text-align: center;
  }
  p {
    margin-top: 6px;
  }
  span {
    display: flex;
    justify-content: center;
    flex-wrap: wrap;
    gap: 10px;
    margin-top: 18px;
  }
</style>
