<!-- How long auto scroll stays on each page. -->
<script lang="ts">
  import { app, type AutoScroll } from "../lib/app.svelte";
  import { t } from "../lib/i18n.svelte";

  function setTime(input: HTMLInputElement) {
    const n = Math.round(input.valueAsNumber);
    if (n >= 1 && n <= 999) app.setAutoScroll({ every: n });
    input.value = String(app.autoScroll.every);
  }
</script>

<span>
  <input type="number" min="1" max="999" value={app.autoScroll.every} onchange={(e) => setTime(e.currentTarget)} title={t("autoScrollTime")} aria-label={t("autoScrollTime")} />
  <select value={app.autoScroll.unit} onchange={(e) => app.setAutoScroll({ unit: e.currentTarget.value as AutoScroll["unit"] })} aria-label={t("autoScrollTime")}>
    <option value="seconds">{t("seconds")}</option>
    <option value="minutes">{t("minutes")}</option>
  </select>
</span>

<style>
  span {
    display: flex;
    flex: none;
    gap: 6px;
  }
  input {
    width: 72px;
  }
</style>
