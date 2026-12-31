# What can I use today?

**v0.7.0 · Windows x64 preview**

Complete means the described workflow shipped in the preview. Use a test library with copies while we validate larger collections and file operations.

| Status | Area | What to expect |
| --- | --- | --- |
| Complete | Library | Scan the local Inbox, browse covers or a list, search, favourite, filter and save Smart Lists. |
| Complete | Reader | Read inside the app or in a separate window. Jump by thumbnail, bookmark, zoom and switch viewing modes. |
| Complete | Reading progress | Keep Reading resumes partial reads. On Deck suggests the next available issue in the run. |
| Complete | Collection Intelligence | Check a linked volume, display optional missing covers, exclude gaps and compare duplicate copies. |
| Complete | Metadata | Match with Comic Vine, correct a match, save for later and write metadata to supported files. |
| Complete | Organization | Preview naming rules, organize batches, convert CBR with 7-Zip, export CBZ and run Smart List automations manually. |
| Limited | ComicRack CE migration | Import matching records from a backup. CE Smart List rules stay behind. |
| Limited | File management | The preview uses test folders. Check original-file policies before converting. |
| In development | Release engineering | Automated Windows builds, version checks and draft packaging. The current download remains unsigned. |

## Next up

**Before v0.8.0** — validate automated builds, portable ZIPs and checksums. Publishing a release stays a manual choice.

**v0.8.0 target · AI-assisted metadata** — explore optional suggestions for difficult matches. The proposed design lets you see what would be shared, opt in and review suggestions before catalogue edits. Compare accuracy, time and cost against ordinary matching first. No provider is selected.

**v1.0 · Installation and updates** — begin this work only after the core feature set is complete.

- Install and uninstall through Windows. Keep comics, the catalogue, settings and reading progress by default.
- Offer a path from the portable preview that preserves existing data.
- Let readers review available updates and choose when to install. Check downloads before applying them and plan for recovery if an upgrade fails.

The update mechanism is still open. Until then, use the portable ZIP and [back up before upgrading](first-run.md#back-up-or-update).

**Under consideration** — simpler multi-filter selection.

[Suggest an improvement](https://github.com/nokevah/ComicRack-Reforged/issues/new?template=idea.yml)
