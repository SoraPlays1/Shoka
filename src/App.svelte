<script lang="ts">
  import { api } from "./lib/api";
  import { app } from "./lib/app.svelte";
  import Asker from "./parts/Asker.svelte";
  import Sidebar from "./parts/Sidebar.svelte";
  import Toasts from "./parts/Toasts.svelte";
  import AniList from "./pages/AniList.svelte";
  import Browse from "./pages/Browse.svelte";
  import Downloads from "./pages/Downloads.svelte";
  import FileLibrary from "./pages/FileLibrary.svelte";
  import History from "./pages/History.svelte";
  import MangaDetails from "./pages/MangaDetails.svelte";
  import MangaLibrary from "./pages/MangaLibrary.svelte";
  import SearchAll from "./pages/SearchAll.svelte";
  import Settings from "./pages/Settings.svelte";
  import SourcePage from "./pages/SourcePage.svelte";
  import Updates from "./pages/Updates.svelte";
  import BookReader from "./reader/BookReader.svelte";
  import PageReader from "./reader/PageReader.svelte";

  app.start().catch((e) => {
    app.ready = true;
    app.fail(e);
  });
  const route = $derived(app.route);
  $effect(() => void api.showReading(app.reading).catch(() => {}));
</script>

{#if !app.ready}
  <div></div>
{:else if route.page === "read-book"}
  {#key route.id}<BookReader id={route.id} />{/key}
{:else if route.page === "read-manga" || route.page === "read-comic"}
  {#key route}<PageReader {route} />{/key}
{:else}
  <div class="shell">
    <Sidebar />
    <main>
      {#if route.page === "manga"}<MangaLibrary />
      {:else if route.page === "comics"}<FileLibrary of="comic" />
      {:else if route.page === "books"}<FileLibrary of="book" />
      {:else if route.page === "browse"}<Browse tab={route.tab} />
      {:else if route.page === "updates"}<Updates />
      {:else if route.page === "history"}<History />
      {:else if route.page === "downloads"}<Downloads />
      {:else if route.page === "anilist"}<AniList />
      {:else if route.page === "settings"}<Settings />
      {:else if route.page === "manga-details"}{#key route.id}<MangaDetails id={route.id} />{/key}
      {:else if route.page === "search-all"}<SearchAll />
      {:else if route.page === "source"}{#key route}<SourcePage {route} />{/key}
      {:else}<MangaLibrary />{/if}
    </main>
  </div>
{/if}
<Toasts />
<Asker />

<style>
  .shell {
    display: grid;
    grid-template-columns: 196px 1fr;
    height: 100%;
  }
  main {
    min-width: 0;
    height: 100%;
    overflow: hidden;
  }
  @media (max-width: 900px) {
    .shell {
      grid-template-columns: 60px 1fr;
    }
  }
</style>
