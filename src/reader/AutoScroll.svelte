<!-- Turns pages by itself while auto scroll is on. Any movement starts the wait again, so nobody is moved on just after turning a page. -->
<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { app } from "../lib/app.svelte";
  import { t } from "../lib/i18n.svelte";
  import Icon from "../parts/Icon.svelte";
  import AutoScrollTime from "./AutoScrollTime.svelte";

  let {
    at,
    ready,
    turn,
  }: {
    /** Changes whenever the reader is somewhere else. */
    at: unknown;
    /** Whether there is something on screen to read, and something after it. */
    ready: boolean;
    turn: () => void;
  } = $props();

  let minimized = $state(false);
  const wait = $derived(app.autoScroll.every * (app.autoScroll.unit === "minutes" ? 60_000 : 1000));
  const going = $derived(app.autoScroll.on && !app.autoScrollPaused && ready && !minimized);

  // The page isn't told when its window is minimized, so `document.hidden` stays false.
  $effect(() => {
    const shoka = getCurrentWindow();
    const look = () => shoka.isMinimized().then((m) => (minimized = m));
    look();
    const stop = shoka.onResized(look);
    return () => void stop.then((f) => f());
  });

  $effect(() => {
    void at;
    if (!going) return;
    const timer = setTimeout(turn, wait);
    return () => clearTimeout(timer);
  });

  // Nobody touches the mouse or keyboard meanwhile, so Windows would turn the screen off.
  $effect(() => {
    if (!going) return;
    let over = false;
    let lock: WakeLockSentinel | undefined;
    navigator.wakeLock
      ?.request("screen")
      .then((l) => {
        lock = l;
        if (over) return l.release();
      })
      .catch(() => {});
    return () => {
      over = true;
      lock?.release();
    };
  });

  const label = $derived(t(app.autoScrollPaused ? "autoScrollResume" : "autoScrollPause"));
</script>

{#if app.autoScroll.on}
  <button class="plain icon" onclick={() => (app.autoScrollPaused = !app.autoScrollPaused)} title={label} aria-label={label}><Icon name={app.autoScrollPaused ? "play" : "pause"} /></button>
  <AutoScrollTime />
{/if}
