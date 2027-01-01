<!-- The row of shelves or categories above a library. -->
<script lang="ts">
  import { api, type Group, type GroupKind } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import { ask } from "../lib/ask.svelte";
  import { i18n, t } from "../lib/i18n.svelte";
  import Icon from "./Icon.svelte";

  let { of, groups, total, selected = $bindable(), onchange }: { of: GroupKind; groups: Group[]; total: number; selected: number | null; onchange: () => void } = $props();
  const shelf = $derived(of !== "category");

  const texts = { shelf: "deleteShelfText", comic_shelf: "deleteComicShelfText", category: "deleteCategoryText" } as const;

  async function run(work: () => Promise<unknown>) {
    try {
      await work();
      onchange();
    } catch (e) {
      app.fail(e);
    }
  }
  async function create() {
    const answer = await ask({ title: t(shelf ? "newShelf" : "newCategory"), input: "", placeholder: t(shelf ? "shelfExample" : "categoryExample"), yes: t("create") });
    if (answer) run(async () => (selected = await api.createGroup(of, answer.text)));
  }
  async function rename(g: Group) {
    const answer = await ask({ title: t("rename"), input: g.name, yes: t("save") });
    if (answer) run(() => api.renameGroup(of, g.id, answer.text));
  }
  async function remove(g: Group) {
    const answer = await ask({ title: t("deleteNamed", { name: g.name }), text: t(texts[of]), yes: t("delete"), danger: true });
    if (answer) {
      selected = null;
      run(() => api.deleteGroup(of, g.id));
    }
  }
</script>

<nav>
  <button class={["plain tab", (selected === null) && "on"]} onclick={() => (selected = null)}>{t("all")} <span class="soft">{i18n.number(total)}</span></button>
  {#each groups as g (g.id)}
    <button class={["plain tab", (selected === g.id) && "on"]} onclick={() => (selected = g.id)}><span dir="auto">{g.name}</span> <span class="soft">{i18n.number(g.count)}</span></button>
    {#if selected === g.id}
      <button class="plain icon" onclick={() => rename(g)} title={t("rename")} aria-label={t("rename")}><Icon name="edit" size={16} /></button>
      <button class="plain icon" onclick={() => remove(g)} title={t("delete")} aria-label={t("delete")}><Icon name="trash" size={16} /></button>
    {/if}
  {/each}
  <button class="plain soft" onclick={create}><Icon name="plus" size={16} />{t(shelf ? "newShelf" : "newCategory")}</button>
</nav>

<style>
  nav {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 2px;
    margin: 0 0 22px -14px;
  }
  :global([dir="rtl"]) nav {
    margin: 0 -14px 22px 0;
  }
  .on .soft {
    font-weight: 400;
  }
</style>
