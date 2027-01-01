<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { api, type FileKind, type LibraryFile } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import { ask } from "../lib/ask.svelte";
  import { fileWords } from "../lib/file-words";
  import { i18n, t } from "../lib/i18n.svelte";
  import AniListRow from "../parts/AniListRow.svelte";
  import Cover from "../parts/Cover.svelte";
  import GroupPicker from "../parts/GroupPicker.svelte";
  import Modal from "../parts/Modal.svelte";

  let { of, file, onclose, onchange }: { of: FileKind; file: LibraryFile; onclose: () => void; onchange: () => void } = $props();
  const words = $derived(fileWords[of]);
  let editing = $state(false);
  let form = $state({ title: "", author: "", series: "", index: "" });

  function edit() {
    form = { title: file.title, author: file.author, series: file.series, index: file.series_index?.toString() ?? "" };
    editing = true;
  }
  async function run(work: () => Promise<unknown>) {
    try {
      await work();
      onchange();
      return true;
    } catch (e) {
      app.fail(e);
      return false;
    }
  }
  async function save() {
    const index = Number.parseFloat(String(form.index).replace(",", "."));
    const saved = await run(() => api.editFile(of, file.id, { title: form.title, author: form.author, series: form.series, series_index: Number.isFinite(index) ? index : null }));
    if (saved) editing = false;
  }
  async function changeCover() {
    const image = await open({ filters: [{ name: t("images"), extensions: ["jpg", "jpeg", "png", "webp", "gif", "bmp"] }] });
    if (image) run(() => api.setFileCover(of, file.id, image));
  }
  async function remove() {
    const answer = await ask({ title: t("removeNamed", { name: file.title }), text: t(words.removeText), yes: t("remove"), danger: true });
    if (answer && (await run(() => api.removeFile(of, file.id)))) onclose();
  }
  async function read() {
    if (of === "comic") return app.go({ page: "read-comic", id: file.id });
    // A finished book is saved at its last page.
    if (file.finished && !(await run(() => api.saveBookProgress(file.id, 0, 0, 0, false)))) return;
    app.go({ page: "read-book", id: file.id });
  }
  const action = $derived(file.finished ? "readAgain" : file.percent > 0 ? "continueReading" : "read");
</script>

<Modal title={editing ? t("editDetails") : file.title} {onclose} width={620}>
  <div class="columns">
    <div class="cover">
      <Cover cover={file.cover} title={file.title} author={file.author} />
      {#if editing}
        <button onclick={changeCover}>{t("changeCover")}</button>
        <button class="plain" onclick={() => run(() => api.setFileCover(of, file.id, null))}>{t(words.ownCover)}</button>
      {/if}
    </div>
    <div class="info">
      {#if editing}
        <form
          id="edit-file"
          onsubmit={(e) => {
            e.preventDefault();
            save();
          }}
        >
          <label>{t("title")}<input bind:value={form.title} dir="auto" required /></label>
          <label>{t("author")}<input bind:value={form.author} dir="auto" /></label>
          <div class="pair">
            <label>{t("series")}<input bind:value={form.series} dir="auto" /></label>
            <label>{t("number")}<input bind:value={form.index} inputmode="decimal" /></label>
          </div>
        </form>
      {:else}
        {#if file.author || of === "book"}<p dir="auto">{file.author || t("unknownAuthor")}</p>{/if}
        {#if file.series}<p class="soft" dir="auto">{file.series}{file.series_index !== null ? ` · ${i18n.number(file.series_index)}` : ""}</p>{/if}
        {#if file.language}<p class="soft">{i18n.language(file.language)}</p>{/if}
        <p class="soft">{t("addedOn", { day: i18n.day(file.added_at) })}</p>
        {#if file.finished}
          <p>{t("finished")}</p>
        {:else if file.percent > 0}
          <div class="meter"><i style:width="{file.percent * 100}%"></i></div>
          <p class="soft small">{t("percentRead", { n: Math.max(1, Math.round(file.percent * 100)) })}</p>
        {/if}
        {#if of === "book"}<AniListRow book={file.id} title={file.title} />{/if}
        <h3>{t("shelves")}</h3>
        <GroupPicker of={words.shelf} item={file.id} chosen={file.shelves} {onchange} />
      {/if}
    </div>
  </div>
  {#snippet footer()}
    {#if editing}
      <button onclick={() => (editing = false)}>{t("cancel")}</button>
      <button class="main" type="submit" form="edit-file">{t("save")}</button>
    {:else}
      <button class="plain bad" onclick={remove}>{t("remove")}</button>
      <button onclick={edit}>{t("editDetails")}</button>
      <!-- svelte-ignore a11y_autofocus -->
      <button class="main" onclick={read} autofocus>{t(action)}</button>
    {/if}
  {/snippet}
</Modal>

<style>
  .columns {
    display: grid;
    grid-template-columns: 170px 1fr;
    gap: 22px;
  }
  .cover {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .info,
  form {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
  }
  h3 {
    margin-top: 10px;
    font-size: 14px;
  }
  label {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .pair {
    display: grid;
    grid-template-columns: 1fr 84px;
    gap: 10px;
  }
  .pair input {
    min-width: 0;
  }
</style>
