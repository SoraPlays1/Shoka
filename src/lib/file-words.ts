import type { FileKind, GroupKind } from "./api";
import type { Key } from "./i18n.svelte";

type Text = "title" | "add" | "search" | "none" | "noneText" | "notFound" | "drop" | "added" | "known" | "emptyShelf" | "ownCover" | "removeText";

/** What the two libraries of files call things. */
export const fileWords: Record<FileKind, Record<Text, Key> & { shelf: GroupKind; picker: { name: string; extensions: string[] } }> = {
  book: {
    title: "books",
    shelf: "shelf",
    picker: { name: "EPUB", extensions: ["epub"] },
    add: "addBooks",
    search: "searchBooks",
    none: "noBooks",
    noneText: "noBooksText",
    notFound: "noBooksFound",
    drop: "dropBooks",
    added: "booksAdded",
    known: "booksKnown",
    emptyShelf: "emptyShelf",
    ownCover: "bookOwnCover",
    removeText: "removeBookText",
  },
  comic: {
    title: "comics",
    shelf: "comic_shelf",
    picker: { name: "CBZ", extensions: ["cbz", "zip"] },
    add: "addComics",
    search: "searchComics",
    none: "noComics",
    noneText: "noComicsText",
    notFound: "noComicsFound",
    drop: "dropComics",
    added: "comicsAdded",
    known: "comicsKnown",
    emptyShelf: "emptyComicShelf",
    ownCover: "comicOwnCover",
    removeText: "removeComicText",
  },
};
