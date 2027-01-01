<!-- Tick boxes for the shelves a book or comic is on, or the categories a manga is in. -->
<script lang="ts">
  import { api, type Group, type GroupKind } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import { ask } from "../lib/ask.svelte";
  import { t } from "../lib/i18n.svelte";
  import Icon from "./Icon.svelte";

  let { of, item, chosen, onchange }: { of: GroupKind; item: number; chosen: number[]; onchange: () => void } = $props();
  let groups = $state<Group[]>([]);
  const load = async () => (groups = await api.groups(of));
  load().catch((e) => app.fail(e));

  async function save(next: number[]) {
    try {
      await api.setGroups(of, item, next);
      onchange();
    } catch (e) {
      app.fail(e);
    }
  }
  async function create() {
    const shelf = of !== "category";
    const answer = await ask({ title: t(shelf ? "newShelf" : "newCategory"), input: "", placeholder: t(shelf ? "shelfExample" : "categoryExample"), yes: t("create") });
    if (!answer) return;
    try {
      const id = await api.createGroup(of, answer.text);
      await load();
      await save([...chosen, id]);
    } catch (e) {
      app.fail(e);
    }
  }
</script>

<div>
  {#each groups as g (g.id)}
    <label>
      <input type="checkbox" checked={chosen.includes(g.id)} onchange={(e) => save(e.currentTarget.checked ? [...chosen, g.id] : chosen.filter((c) => c !== g.id))} />
      <span dir="auto">{g.name}</span>
    </label>
  {/each}
  <button class="plain soft" onclick={create}><Icon name="plus" size={16} />{t(of !== "category" ? "newShelf" : "newCategory")}</button>
</div>

<style>
  div {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 16px;
  }
  button:first-child {
    margin-inline-start: -14px;
  }
  label {
    display: flex;
    align-items: center;
    gap: 7px;
    min-height: 34px;
  }
</style>
