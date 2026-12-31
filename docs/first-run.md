[Home](../README.md)　/　**01　Getting started**　/　[Reading →](reading.md)

# Your first five minutes

Use a few copies of comics you know well. Two consecutive issues and an extra copy of one make a useful first collection.

## Get the preview

[Download the Windows x64 ZIP](https://github.com/nokevah/ComicRack-Reforged/releases/download/v0.7.0/ComicRack-Reforged-0.7.0-windows-x64.zip) from the [v0.7.0 preview](https://github.com/nokevah/ComicRack-Reforged/releases/tag/v0.7.0). The preview is unsigned. The separate dependency archive is for developers.

1. Extract the complete Windows x64 preview to a writable local folder. Keep that folder in place so the catalogue can find your books.
2. Open **reforged.exe**. Reforged creates **ReforgedData** beside the app.
3. Customize setup. For CBR conversion choose **Keep Alongside CBZ**. The recommended v0.7.0 setting, **Delete Original**, permanently deletes the original after successful conversion. You can revisit these choices in **Settings → Re-run Setup**.

CBZ support is built in. To read or convert CBR files, install [7-Zip](https://www.7-zip.org/) at `C:\Program Files\7-Zip\7z.exe`. Start with CBZ if you want to try the reader first.

## Add your first comics

1. Copy a few comics into **ReforgedData → Inbox**. Leave your originals in their existing location.
2. Select **Manage → Import Folder** and choose this Inbox or one of its subfolders.
3. Choose **Scan Import Folder**, then open **Library → All Comics**.
4. Double-click a cover. Choose **Read** to open the reader or **Series** to explore the run.

> [!TIP]
> **Nothing appeared?** Check the active import folder and publisher rules. Try a local CBZ directly inside Inbox. The preview restricts scanning to its test folders and skips linked folders. Avoid network shares and shortcuts.

## Bring a backup from ComicRack CE

This optional importer is experimental. It has been tested with synthetic backups. Scan the test comics first, close Reforged and back up the complete ReforgedData folder.

- Open **Settings → Re-run Setup → Import from CE**. Use the folder link to locate **ReforgedData → Migration**.
- Put one **copy** of ComicDb.xml there, or a ComicDb.zip with ComicDb.xml at its root. Use UTF-8 XML up to 256 MiB.
- Choose **Check backup**. Review the unmatched examples before selecting **Import records**. Cancel if the matches look wrong.

The importer looks for unique filenames and compatible issue details. It fills gaps in the catalogue and can bring over completed reading status. It does not open the comic paths inside the backup or reproduce CE Smart List rules.

## Back up or update

Close Reforged first. Copy the whole **ReforgedData** folder, including the catalogue, Inbox and RecycleBin. Keep this backup separate from the installation. When updating, preserve the folder and original paths. A second installation in a different folder gets a separate test library.

## Remove the portable app

1. Close Reforged and its reader. Back up **ReforgedData** outside the app folder. Check the Inbox, organized files and Recycle Bin for comics you still need.
2. Remove the extracted app files and any shortcut you created. A matching desktop shortcut can use a themed icon from the **DesktopIcons** folder. Only remove the whole app folder after checking its contents and backup.
3. If you saved a key and no other Reforged copy needs it, open **Credential Manager → Windows Credentials → Generic Credentials** and remove **ComicRackReforged/ComicVine**. Separately installed 7-Zip can stay.

[Next · Read a comic →](reading.md)
