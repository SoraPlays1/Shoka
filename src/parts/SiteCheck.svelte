<!-- Shown where a site's titles or pages would be, when it wants to see a person first. -->
<script lang="ts">
  import { app } from "../lib/app.svelte";
  import { t } from "../lib/i18n.svelte";
  import Empty from "./Empty.svelte";

  let { site, onpassed }: { site: string; onpassed: () => void } = $props();
  let open = $state(false);

  async function pass() {
    open = true;
    if (await app.passCheck(site)) onpassed();
    open = false;
  }
</script>

<Empty title={t("siteCheck")} text={t("siteCheckText", { site })}>
  <button class="main" onclick={pass} disabled={open}>{t("siteCheckOpen")}</button>
</Empty>
