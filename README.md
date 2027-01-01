# Shoka

A desktop reader for manga, comics and EPUB books, in English and Arabic.

- **Books** stand on shelves with their own covers. Add EPUB files or whole folders, or drag them onto the window. Shoka keeps its own copy.
- **Comics** have shelves of their own. Add CBZ files or whole folders, or drag them onto the window. Shoka keeps its own copy, and offers the next one in a series when you finish one.
- **Manga** is read from a folder on your computer: CBZ and ZIP files, or folders of images. Your files are never changed.
- **Reading** remembers your place. Books have contents, bookmarks, search, and your choice of font, size and page color. Manga and comics read right to left, left to right or as one long strip, with one or two pages at a time.
- **The magnifier** zooms in on a panel. Click the panel, then drag to move around the page.
- **Auto scroll** goes to the next page by itself. Turn it on in Settings and choose how many seconds or minutes each page gets.
- **AniList**, if you want it. Link your account, and the manga and light novels you add go on your list there. Your progress follows as you read.
- **Discord**, if you want it. Turn it on in Settings, and your profile shows what you're reading, with its cover and the chapter. Titles marked 18+ are left out.
- **Private.** No tracking, and no account needed. Your library stays on your computer, and AniList is told about it only if you link your account or show what you're reading on Discord.

## Install

Shoka runs on Windows 10 and 11. Download the installer from the [Releases page](https://github.com/SoraPlays1/Shoka/releases/latest) and open it.

The installer isn't signed, so Windows may say it "protected your PC". Choose **More info**, then **Run anyway**, but only if you downloaded it from this project's Releases page.

When there's a new version, a button appears in the sidebar. It downloads the update, checks that the file is the one published here, and restarts Shoka into it. Nothing is downloaded or installed until you press it.

## Where things are kept

Books and comics are in `Shoka Library` in your user folder. You can move it in Settings. If you remove one, its copy goes to the Recycle Bin.

## Build it yourself

You need [Rust](https://rustup.rs), [Node.js](https://nodejs.org) and [Tauri's requirements for Windows](https://tauri.app/start/prerequisites/).

```
npm install
npx tauri dev
```

`npx tauri build` makes the installer. To try things without touching your own library, set `SHOKA_DATA_DIR` to an empty folder first.

Tests:

```
cargo test -p shoka-core
npm test
npm run check
```

## License

[Apache 2.0](LICENSE)
