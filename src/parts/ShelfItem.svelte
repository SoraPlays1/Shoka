<script lang="ts">
  import Cover from "./Cover.svelte";

  let {
    title,
    subtitle = "",
    cover = null,
    src = null,
    badge = "",
    percent = 0,
    dim = false,
    onopen,
    onmore,
  }: {
    title: string;
    subtitle?: string;
    cover?: string | null;
    src?: string | null;
    badge?: string;
    percent?: number;
    dim?: boolean;
    onopen: () => void;
    onmore?: () => void;
  } = $props();
</script>

<button
  class="item"
  onclick={onopen}
  oncontextmenu={(e) => {
    if (!onmore) return;
    e.preventDefault();
    onmore();
  }}
  title={title}
>
  <span class={["stand", dim && "dim"]}>
    <span class="holder">
      <Cover {cover} {src} {title} author={subtitle} />
      {#if badge}<span class="badge">{badge}</span>{/if}
      {#if percent > 0 && percent < 1}<span class="meter"><i style:width="{percent * 100}%"></i></span>{/if}
    </span>
  </span>
  <span class="title" dir="auto">{title}</span>
  <span class="sub soft small oneline" dir="auto">{subtitle}</span>
</button>

<style>
  .item {
    display: block;
    min-width: 0;
    padding: 0;
    border: 0;
    border-radius: 0;
    background: none;
    text-align: start;
  }
  .item:hover:not(:disabled) {
    background: none;
  }
  .stand {
    display: flex;
    align-items: flex-end;
    height: calc(var(--size) * 1.4);
    padding: 0 9px;
    border-bottom: 5px solid var(--plank);
  }
  .holder {
    position: relative;
    display: flex;
    align-items: flex-end;
    max-width: 100%;
    height: 100%;
    transition: transform 0.14s ease-out;
  }
  .holder:has(:global(.made)) {
    aspect-ratio: 2 / 3;
  }
  .item:hover .holder,
  .item:focus-visible .holder {
    transform: translateY(-5px);
  }
  @media (prefers-reduced-motion: reduce) {
    .holder {
      transition: none;
    }
  }
  .dim {
    opacity: 0.45;
  }
  .badge {
    position: absolute;
    bottom: 8px;
    inset-inline-end: -4px;
    min-width: 22px;
    padding: 0 7px;
    border-radius: 11px;
    background: var(--accent);
    color: var(--accent-ink);
    font-size: 12px;
    font-weight: 600;
    line-height: 22px;
    text-align: center;
  }
  .meter {
    position: absolute;
    inset: auto 0 0;
    border-radius: 0 0 3px 3px;
    background: #0008;
  }
  .title {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    margin: 8px 9px 0;
    overflow: hidden;
    font-weight: 600;
    line-height: 1.35;
    text-align: -webkit-match-parent;
    text-align: match-parent;
  }
  .sub {
    display: block;
    margin: 1px 9px 0;
  }
</style>
