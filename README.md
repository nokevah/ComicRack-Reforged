![ComicRack Reforged — Find the gaps. Pick up where you left off.](docs/art/banner.svg)

# ComicRack Reforged

A Windows desktop app for people who collect and read comics. Browse local CBZ and CBR files, pick up a story on the page you left, and see which issues are missing from a run.

**[Download Windows x64 ZIP](https://github.com/nokevah/ComicRack-Reforged/releases/download/v0.7.2/ComicRack-Reforged-0.7.2-windows-x64.zip)**　·　**[Start here](docs/first-run.md)**　·　[Reader controls](docs/reading.md)　·　[Series & duplicates](docs/collection.md)　·　[Metadata & organization](docs/organize.md)　·　[Credits](ACKNOWLEDGEMENTS.md)

> [!IMPORTANT]
> **v0.7.2 is a test library preview for Windows x64.** Start with copies of a few comics. Conversion, metadata writing and cleanup can change files. Keep your originals and backups elsewhere.
>
> **Automatic metadata writing is on by default.** New metadata edits and accepted live matches can update writable Inbox CBZs. Turn it off in Settings before editing if you prefer catalogue-only changes. Custom Fields and Virtual Tags stay in the catalogue.

**[Browse the illustrated guide](https://nokevah.github.io/ComicRack-Reforged/)**　·　[Feature status & roadmap](docs/roadmap.md)　·　[Verify downloads](docs/signing.md)　·　[Privacy](docs/privacy.md)

## Built for the time between issues

You finished #3 last week. Now you have two copies of #4, a folder of new arrivals and no idea whether you ever picked up #5. Reforged keeps the reader, your collection and the tools to sort it out together.

**Designed for speed.** Reforged is a native Rust desktop app with a local SQLite catalogue. It can scan files in parallel, reuse cached cover art and browse your indexed collection without waiting for a metadata service. The first scan does more work than a return visit. Archive size, disk speed and online requests all affect timings.

- **Read your way.** Open a separate reader window or stay in the library. Jump by thumbnail, bookmark a page, read right to left or switch between spreads and continuous scrolling.
- **Follow a run.** Keep Reading remembers partial issues. Finish one and On Deck suggests the next available number. A series checklist helps you find the gaps.
- **Tame a weekly haul.** Compare duplicates, review Comic Vine matches, write metadata, convert CBR files with 7-Zip and preview folder and filename patterns. Save recurring selections as [Smart Lists with nested filters, Custom Fields and Virtual Tags](docs/filters.md).

## Getting started

Have two consecutive issues handy? Copy them into Reforged and you can try the reader, **Keep Reading** and **On Deck** in one sitting. Two CBZ files are ideal. No account or API key required.

**1 · Choose a home for your comics**

[Download the Windows ZIP](https://github.com/nokevah/ComicRack-Reforged/releases/download/v0.7.2/ComicRack-Reforged-0.7.2-windows-x64.zip) and [verify the unsigned download](docs/signing.md). Right-click the ZIP, choose **Extract All…** and pick a folder you’ll keep. Open **reforged.exe**. This portable preview keeps your library beside the app.

**2 · Make your first shelf**

On the welcome screen choose **Keep Alongside CBZ**, then **Save Preferences**. Open the new **ReforgedData → Inbox** folder in File Explorer and paste copies of your books. Back in Reforged, click **Scan Import Folder** in the sidebar, then **All Comics**.

**3 · Start reading**

Double-click the first cover and choose **Read**. Jump a few pages ahead, then press **Esc**. Your book is now in **Keep Reading**. Finish the issue and look for the next one under **On Deck**.

> [!IMPORTANT]
> **Reading a CBR?** You can open it directly with [7-Zip installed](docs/first-run.md). If you choose to convert it, the v0.7.2 default deletes the original after verification. **Keep Alongside CBZ** preserves both files.

[Walk through your first read](docs/first-run.md)　·　[Bring over a ComicRack CE backup](docs/library-care.md#bring-a-backup-from-comicrack-ce)　·　[Back up or update](docs/library-care.md#back-up-or-update)

## What's ready?

| Stage | Features |
| --- | --- |
| **Complete in v0.7.2** | Local browsing, reader, progress tracking, series checklists, duplicate review, matching and organization |
| **Limited preview** | Test folders and partial CE migration. Keep independent backups. |
| **Included since the last public preview** | Library Foundations — persistent locations, incremental scans and cover loading |
| **v0.7.3–0.7.9 planned** | Saved Views, advanced search, metadata and file tools, backups, reading orders, automation and scale testing before CE migration |
| **v0.8.0 target** | Optional AI-assisted metadata suggestions with a review step |
| **v1.0 · After feature completion** | Windows installer, uninstaller and update system |
| **v1.0 feasibility study** | Explore a macOS port first, followed by Linux. Windows x64 is the only current build. |


**Our goal is to support the work you do in ComicRack CE, with room to make it easier.** [Track parity](docs/parity.md) · [Full roadmap and current limits →](docs/roadmap.md)

## Which issue am I missing?

![Illustration of an example Apogee run with four owned issues and a faded fifth cover](docs/art/series.svg)

*Illustration using a fictional series. Missing artwork is optional.*

Open any comic and choose **Series** beside **Overview**. Check its Comic Vine volume to see the issues you own, possible matches and confirmed gaps. Two files for the same linked issue count once. [Learn how the checklist works →](docs/collection.md)

## What would you like to do?

| I want to… | Start with |
| --- | --- |
| Read without setting up an online account | [Add a few books](docs/first-run.md#add-your-first-comics) |
| Resume yesterday’s comic or find the next one | [Keep Reading and On Deck](docs/reading.md) |
| Compare two copies and keep the right one | [Review duplicates](docs/collection.md#review-duplicates) |
| Fix a match or wait for a new issue | [Manual matching](docs/organize.md#match-a-comic) |
| Give a weekly batch consistent filenames | [Quick Organize](docs/organize.md#organize-a-batch) |
| Bring over a ComicRack CE backup | [Preview a CE import](docs/library-care.md#bring-a-backup-from-comicrack-ce) |
| Recover a removed comic | [Restore from the Recycle Bin](docs/collection.md#restore-a-comic) |

## Help shape the preview

[Report a bug](https://github.com/nokevah/ComicRack-Reforged/issues/new?template=bug.yml) or [suggest an improvement](https://github.com/nokevah/ComicRack-Reforged/issues/new?template=idea.yml). Please leave out API keys, personal paths, database files and comic scans. A short example with invented titles is ideal.

## Where it started

Thank you to **cYo**, the original ComicRack community, **maforget** and the [ComicRack Community Edition contributors](https://github.com/maforget/ComicRackCE). Their work inspired the way Reforged brings collecting, organizing and reading together. This is an independent project. [Meet the projects behind the inspiration →](ACKNOWLEDGEMENTS.md)

## Source and licence

[Build the app](docs/building.md)　·　[Third-party notices](THIRD-PARTY-NOTICES.txt)

The original ComicRack Reforged code is free software under the **[GNU General Public License, version 3 only](LICENSE)** (GPL-3.0-only). It comes without warranty. Dependencies, [Inter](assets/Inter-LICENSE.txt) and [Lucide](assets/LICENSE-LUCIDE) retain their own licences.
