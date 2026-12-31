# Moving and protecting your library

## Bring a backup from ComicRack CE

Already have ratings, notes or reading progress in ComicRack CE? Start by [scanning copies of your comics](first-run.md#2-add-your-first-comics). Reforged needs those books in its own catalogue before it can match records from a backup. Close Reforged and back up the entire **ReforgedData** folder before continuing. The importer is experimental and has only been tested with synthetic backups.

- Reopen Reforged and choose **Settings → Re-run Setup → Import from CE**. Use the folder link to locate **ReforgedData → Migration**.
- Put one **copy** of ComicDb.xml there, or a ComicDb.zip with ComicDb.xml at its root. Use UTF-8 XML up to 256 MiB.
- Choose **Check backup**. Review the unmatched examples before selecting **Import records**. Cancel if the matches look wrong.

The importer looks for unique filenames and compatible issue details. It fills gaps in the catalogue and can bring over completed reading status. It does not open the comic paths inside the backup or reproduce CE Smart List rules.

## Back up or update

Close Reforged first. Copy the whole **ReforgedData** folder, including the catalogue, Inbox and RecycleBin. Keep this backup separate from the installation. When updating, preserve the folder and original paths. A second installation in a different folder gets a separate test library.

## Remove the portable app

1. Close Reforged and its reader. Back up **ReforgedData** outside the app folder. Check the Inbox, organized files and Recycle Bin for comics you still need.
2. Remove the extracted app files and any shortcut you created. A matching desktop shortcut can use a themed icon from the **DesktopIcons** folder. Only remove the whole app folder after checking its contents and backup.
3. If you saved a key and no other Reforged copy needs it, open **Credential Manager → Windows Credentials → Generic Credentials** and remove **ComicRackReforged/ComicVine**. Separately installed 7-Zip can stay.

[Return to Getting started](first-run.md)
