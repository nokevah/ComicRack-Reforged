# Where Reforged is headed

The goal is simple. Bring in a week’s comics, sort out the awkward matches, prepare a clean folder for a reader such as Komga and pick up a story where you left off. You should be able to take your books, metadata and reading order with you if you ever change apps.

[Available today](#available-today) · [Next milestones](#next-milestones) · [Feature backlog](#feature-backlog) · [Version 1.0](#version-10)

## Available today

**Complete** means this particular workflow shipped in the Windows v0.7.0 preview. **Limited** marks a boundary worth knowing about before trying it. Use copies while testing.

| Area | Complete in the preview | Current limits |
| --- | --- | --- |
| Library | Cover and list views, search, favourites, filters, folder watching and publisher rules | Scanning is restricted to test locations. Watching runs while the app is open. |
| Reading | Built-in reader, separate window, thumbnail navigation, bookmarks, zoom, spreads, continuous scrolling and right-to-left mode | External reader selection is still on the wishlist. |
| Progress | Dashboard, Keep Reading, On Deck and automatic completion | On Deck needs another available issue in the same run. |
| Collection Intelligence | Volume checklists, missing issues, exclusions, optional faded covers and duplicate comparison with cleanup | Verified gaps need a linked Comic Vine volume. Extra covers alone cannot identify a printing. |
| Metadata | Comic Vine matching, manual review, remembered volumes, saved issues, review history and metadata writing | Online matching needs your own key. Saving a match and writing to a file are separate steps. |
| Smart Lists | Saved rules, live results and manually launched automations | One group of up to 32 rules. |
| File tools | Quick Organize, naming templates, verified CBR conversion and CBZ export | CBR needs 7-Zip. Review the original-file setting before conversion. |
| Recovery | Recycle Bin for comics and Smart Lists, restore and configurable retention | Permanent deletion and expired copies need an independent backup. |
| Appearance | Themes, custom accents, light, dark, system and hybrid modes, cover size and spacing | More work remains on accessibility and mixed display scaling. |
| ComicRack CE | Preview a backup and import matching records | Experimental. CE Smart List logic and plugins do not carry over. |

## Next milestones

### v0.7.1 · Library Foundations — in development

Keep a permanent collection separate from weekly imports. Start by making scans independent across locations and loading covers only as needed. Then add location management, offline handling, relinking and network storage validation. Until those checks pass, keep using test copies.

| Target | Focus | What has to work |
| --- | --- | --- |
| v0.7.1 | Library Foundations | Multiple persistent locations, incremental scanning, bounded cover loading, disconnected drives and safe relinking |
| v0.7.2 | Smart Lists & Advanced Filters | Nested and negated rules, custom fields, Virtual Tags, filter drawer, saved views and explanations |
| v0.7.3 | Metadata Management | Bulk edits, provider corrections, conflict review and pending write tracking |
| v0.7.4 | File Management | Independent moves, renaming, copying, cross-drive transfers and reusable organization profiles |
| v0.7.5 | Recovery & Background Jobs | Backups, granular restore, job queue, tray controls and safe resume |
| v0.7.6 | Reading Lists | Manual collections, ordered CBL round trips, missing entries and reading position |
| v0.7.7 | Automation | Visual workflows, reusable recipes and compatibility checks for existing tools |
| v0.7.8 | Scale & Performance | Repeatable 10,000 and 65,000 book tests, including slow and unavailable storage |
| v0.7.9 | ComicRack CE Migration | Reconcile a copied catalogue only after its destination features work. Verify totals, metadata, lists, reading state and rollback. |
| v0.8.0 | AI-assisted metadata | Evaluate optional suggestions against known matches after the library milestones |
| v0.9.0 | Feature freeze | Verify CE parity, accessibility, performance and recovery in real workflows |
| v1.0 | General release | After feature completion, deliver Windows installation, removal and updates. Explore macOS, then Linux. |

### What counts as complete?

**ComicRack CE sets the minimum for what you can accomplish.** We can combine steps, redesign menus and retire obsolete controls. If a control serves a useful purpose, we need a clear way to achieve the same result. The [CE parity checklist](parity.md) tracks what still needs evidence. A feature appearing in the preview does not establish parity. Dates and milestone boundaries can change as gaps surface.

Windows tests, version checks, portable builds, dependency sources and checksums are automated. Publication remains manual. Preview builds are unsigned.

### v0.8.0 target · AI-assisted metadata

When the ordinary scraper can’t settle a match, could a second opinion save time without adding more corrections?

- Start with an isolated comparison against hand-checked matches. Show suggestions without changing the catalogue or files. Verify candidates with Comic Vine.
- Evaluate local and cloud providers. Keep AI off by default. Preview the fields being shared, ask separately about cover images and exclude file paths and reading history.
- Set spending limits. Compare correct and false matches, review workload, response time, computer resources, Comic Vine requests and cost per 1,000 books.

This is a trial. Provider support depends on the results.

## Feature backlog

The table above assigns the main work to milestones. The details below include enhancements and investigations. A missing workflow stays open until we verify that you can achieve the same result and preserve your data.

### Follow a story across series

- Create manual reading lists and import or export ordered CBL files. Keep missing entries visible and preserve your place when you temporarily sort by title.
- Improve ordering for issue zero, negative and fractional numbers, annuals, renumbered runs, variants and collected editions. Separate missing data from confirmed gaps.
- Choose the built-in reader, Windows default, CDisplayEx, YACReader or a custom program by format. Offer a one-time **Open With** choice. Opening another reader should never mark a book finished.

### Build smarter lists and filters

- Make multi-filter selection easier with a searchable drawer, visible active filters, live counts and individual removal. Keep the final layout open for testing.
- Add nested groups, custom fields, examples and an explanation of why a particular book did or didn’t match. Remember sorting and layout per list.
- Import and export reusable rules. Preview CE list translations and flag unsupported conditions before applying anything.

### Fix metadata without losing your edits

- Clear selected fields in bulk, protect hand edits, unlink a provider, rematch and undo. Compare catalogue and embedded ComicInfo.xml values before writing. Track pending writes and preserve unfamiliar XML fields.
- Preview which remaining issues would use a confirmed volume, check each number individually and send exceptions back to review.
- Improve offline review of earlier candidates, keyboard navigation and explanations for skipped matches. Show provider budgets, wait reasons and retry times across jobs. Map legacy scraper preferences to readable settings.

### Prepare a batch for your library

- Extend fast, lossless CBZ export with restartable batches, bounded memory and verification of original page bytes, ordering and metadata. Measure the whole job, including verification, before claiming a speed advantage.
- Preview cross-drive moves and bulk relinking when a folder changes. Distinguish an unavailable drive from deleted books.
- Explore optional WebP copies with a quality preview, cover and page extraction, spread handling and PDF-to-CBZ conversion. PDF output and CB7 writing are lower priorities.

### Recover from interruptions

- Offer **Minimize to Tray**, **Pause and Exit** or **Cancel** when closing during a job. Resume at a safe point and preserve provider cooldowns.
- Extend recovery to folders, reading lists, profiles and rules. Add bulk restore, conflict handling, immediate undo, edit history and locks for important items.
- Preserve the original catalogue on load errors. Test with unavailable folders and synthetic libraries of 10,000 and 65,000 books. These are test targets, not measured capacity.

### Customize and extend Reforged

- Explore a guided visual editor for conditions and actions with previews, affected counts and per-book explanations. Share recipes as versioned JSON.
- Investigate Data Manager and Library Organizer profile migration. Inspect legacy scripts without executing them and explain what needs manual mapping. Full legacy plugin compatibility is not promised.
- Improve keyboard access, compact layouts and transitions between Library, Browse and Manage. Check dialogs at multiple display scales and across monitors.

## Version 1.0

**After the core features are complete**, build a Windows installer, uninstaller and update system. The goal is to move from the portable preview without losing comics, catalogue records, settings or reading progress. Keep library data by default on uninstall. Let readers decide when to update and recover from an interrupted upgrade.

### Desktop ports · macOS first, then Linux

During v1.0 planning, explore whether Reforged can offer the same library and reader on other desktops. **Windows x64 is the only downloadable build today.** These are feasibility studies. Neither port has a release date.

1. **macOS.** Start with a small working library on a Mac. Scan a folder, open a CBZ, read in a separate window and confirm the same page reopens after a restart. Check keyboard shortcuts, trackpad navigation, high-resolution screens and Trash recovery.
2. **Linux.** Use what we learn from the Mac prototype to repeat the same reading and recovery tests on Linux. Check desktop integration, file permissions, case-sensitive paths and packaging options.

Before either port ships, verify that the same collection keeps its metadata, reading order and progress when moved. Test CBR support and secure storage for optional Comic Vine credentials on each platform.

## Using the preview

Until then, [back up before changing builds](library-care.md#back-up-or-update). A hosted library, server automation and dedicated device apps remain outside the desktop milestone.
