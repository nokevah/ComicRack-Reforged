# Open your first comic

Pick a comic you’ve been meaning to read. If you have the next issue, grab that one too. By the end of this guide you’ll have a small shelf, a saved place in the story and a way to find the next book.

You can do all of this offline. Start with **copies** of your comics so you can try the library tools without touching your originals.

## Give Reforged a home

[Download ComicRack Reforged for Windows x64](https://github.com/nokevah/ComicRack-Reforged/releases/download/v0.7.2/ComicRack-Reforged-0.7.2-windows-x64.zip)

The v0.7.2 preview is unsigned and runs straight from a folder. [Verify the ZIP](signing.md) before opening it. In **Downloads**, right-click the Windows ZIP, choose **Extract All…** and pick somewhere you’ll keep it, such as **Documents → ComicRack Reforged**. Open the extracted folder and double-click **reforged.exe**.

For an upgrade, close Reforged, back up the **ReforgedData** folder and replace the packaged files in the same application folder. Keep ReforgedData in place. To roll back, close Reforged and restore both the previous application files and their matching data backup.

**Automatic metadata writing is on by default.** New metadata edits and accepted live matches can update writable Inbox CBZs. Turn it off in Settings before editing if you prefer catalogue-only changes. Custom Fields and Virtual Tags stay in the catalogue.

On the welcome screen, leave **Import Folder** pointing to **Inbox**. Choose **Keep Alongside CBZ**, then **Save Preferences**. That’s all you need for now.

> **Why change that one setting?** If you later convert a CBR to CBZ, you’ll keep both copies. The v0.7.2 default permanently deletes the CBR after a successful conversion. Scanning and reading never require conversion.

## Add your first comics

In File Explorer, open **ReforgedData** beside the app. Paste copies of your comics into **Inbox**. For example, here’s what the first two issues of our fictional series *Apogee* would look like.

```text
ComicRack Reforged
├── reforged.exe
├── reforged-cli.exe
└── ReforgedData
    └── Inbox
        ├── Apogee 001.cbz
        └── Apogee 002.cbz
```

Back in Reforged, click **Scan Import Folder** in the left sidebar. Open **All Comics**. You should see a cover for each issue you added.

<details>
<summary>My shelf is empty after scanning</summary>

Open **Manage → Locations** and compare the displayed path with the folder you just used. Choose **Inbox** if needed and scan again. **Refresh** reloads the catalogue. **Scan Import Folder** looks for new files.

</details>

<details>
<summary>Can I read CBR files without converting them?</summary>

Yes. Install [7-Zip](https://www.7-zip.org/) in its usual Windows location, `C:\Program Files\7-Zip\7z.exe`. Once it’s there, you can read CBRs directly.

</details>

## Pick up where you left off

Double-click a cover to see **Issue Details**, then choose **Read**. Stay in the same window or give the comic a window of its own. You can remember that choice for next time.

Open **Pages** and pick a thumbnail halfway through the story. Press **Esc** to return to the library, then open **Keep Reading**. Your comic should be waiting there. Open it again and you’ll land on the page you picked.

Reach the last page and the book leaves Keep Reading. If you added the next numbered issue of the same volume, look under **On Deck**. It’s an easy way to carry on without hunting through the library.

## Where next?

- **I want to read a two-page spread.** Press **D** in the reader. [See the other shortcuts](reading.md#reader-shortcuts).
- **I think I’m missing an issue.** Open the **Series** tab beside Overview. [Check a run](collection.md).
- **I’m moving over from ComicRack CE.** [Bring in a backup](library-care.md#bring-a-backup-from-comicrack-ce) after your first scan.
- **I want to try a new build.** [Back up, update or remove the portable app](library-care.md#back-up-or-update).
