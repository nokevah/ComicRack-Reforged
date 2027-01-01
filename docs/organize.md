[Home](../README.md)　/　[← Collection](collection.md)　/　**04　Metadata & files**

# From a weekly download to a tidy shelf

## Match a comic

Open **Manage → Scrape Metadata**. Try the offline samples to learn the controls. For live searches, enter your own [Comic Vine API key](https://comicvine.gamespot.com/api/).

**What leaves your computer?** Live matching sends search terms and provider identifiers to Comic Vine. Cover requests contact its image service. Windows Credential Manager stores your key. Responses and thumbnails can remain in your local catalogue. You can read local comics without a provider account.

- **Wrong series?** Open **Manual Matching → See More Options**. Sort by series, year or publisher. Compare the covers and issue numbers before accepting a match.
- **Right series, issue missing?** Choose **Save Series for Later**. Return to **Manage → Saved for Later → Check Saved Issues** when the provider has had time to add it.
- **Wrong match already saved?** Use **Fix Match** from Issue Details to review alternatives.
- **Interrupted?** Resume pending work. If the provider requests a cooldown, wait before retrying. Recent results can come from the cache.

**Automatic metadata writing is on by default.** New metadata edits and accepted live matches can update writable Inbox CBZs. Turn it off in Settings before editing if you prefer catalogue-only changes. Custom Fields and Virtual Tags stay in the catalogue.

## Organize a batch

Start with two copied CBZs. Select them in Library and open **More**.

| Action | What happens to your files |
| --- | --- |
| Write Metadata | Rewrites the CBZ with ComicInfo.xml. The previous archive is not retained after success. |
| Quick Organize | Previews your naming pattern. **Run Now** moves and renames eligible files under the import folder. |
| Convert to CBZ | Creates and checks a CBZ beside each CBR. Review the original-file policy first. |
| Export CBZ | Creates copies for use elsewhere. |

> [!CAUTION]
> **Delete Original** can permanently delete a CBR after successful conversion. For a first test, choose **Keep Alongside CBZ** or **Move to Recycle Bin**. Make an independent backup before writing metadata or moving files.

Change the Quick Organize pattern in **Manage → Organize**. Choose **Folders** or **Filename**, add fields and separators, inspect the example path and save your default. To avoid organizing the same files twice, try a Smart List with **Organized Is No**.

## Make a reusable workflow

Right-click a Smart List and choose **Automation**. Choose the steps you need, save them and use **Run Automation** to preview the current members. The workflow starts when you choose **Run Now**. Saving it does not schedule background runs.

Conversion in automation sends verified originals to the Recycle Bin. An unresolved match keeps that comic out of later file changes. If a batch stops, already completed changes remain. Check **Activity** before retrying.

[Back to the project →](../README.md)
