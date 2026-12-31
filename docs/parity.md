# Can Reforged replace ComicRack CE?

**Not yet.** v0.7.0 is a test-library preview. ComicRack CE sets the minimum for what you can accomplish. Keep your original catalogue and files until the workflows you rely on have been verified.

Our starting reference is [ComicRack CE at 09f529a](https://github.com/maforget/ComicRackCE/tree/09f529a). Record differences against newer CE versions as we encounter them. This is a first inventory, not an exhaustive comparison. A missing row is an open question.

## What counts as a match?

Suppose you use a Smart List to find unread issues from two publishers. Reforged can replace several dialogs with a few clicks. The list still needs to find the same issues, update as you read and survive a restart.

We can retire a redundant button if another route covers its job. For a redesigned workflow, link the new steps and record any trade-offs. If a useful capability disappears, the gap stays open.

## How we check

Run the same task in both applications on separate copies of a controlled collection. Record versions, inputs, expected and observed results, discrepancies and a repeatable test. Check the result after restarting. Compare book identities, metadata, progress, ordering and archive contents where relevant. A passing Reforged unit test alone cannot establish equivalence.

**Partial** means some tools exist in the public preview. **Open** means the comparison or the capability is outstanding. **Verified** requires linked comparison evidence. No area has been signed off yet.

| Area | Preview | Evidence needed for sign-off |
| --- | --- | --- |
| Library locations | Partial | Scan two roots, switch Inbox, disconnect one drive, reconnect and relink it. Preserve identities, edits, covers, list membership and reading state. |
| Browsing | Partial | Compare search, filtering, stacks, grouping, column layouts, saved views and keyboard selection. |
| Smart Lists | Partial | Compare result sets for every supported CE field, operator, nested group, custom field and Virtual Tag. Start with the seven cases below. |
| Metadata | Partial | Compare filename parsing, edits, ratings, tags, custom values and read/write behavior. Preserve unfamiliar XML and identify conflicting edits. |
| File support | Partial | Inventory CE readers, image codecs and writers. Check archive types, PDF, page handling, spread order and export presets using shared fixtures. |
| Reader | Partial | Compare navigation, zoom, layouts, bookmarks, progress, page editing and external reader choices. |
| Reading lists | Open | Round-trip ordered CBL lists with missing entries and restore manual order after sorting. |
| Automation and extensions | Partial | Compare common scripts, reusable profiles, plugin capabilities and batch outcomes. Document unsupported operations explicitly. |
| Backup and recovery | Partial | Restore a full catalogue and an individual list. Interrupt a batch, restart and verify completed files and remaining work. |
| Sharing and synchronization | Open | Inventory CE library sharing, device sync, reading order and progress round trips before declaring parity. |
| Scale and accessibility | Open | Compare cold and warm scans, memory, first usable screen and responsiveness on 10,000 and 65,000 synthetic books. Test keyboard use and multiple display scales. |
| Migration | Partial | Reconcile all records and exceptions on a copied backup after the underlying features work. Prove rollback. |

## First seven Smart List checks

Use synthetic data with known matches and near misses. Compare membership by book identity, including after a restart.

- **Convert to CBZ** — distinguish a CBR extension from a folder containing the same letters.
- **Files to update** — combine pending metadata writes, provider IDs and path exclusions.
- **Never Read** — compare progress below, at and above 10%.
- **Organized** — combine excluded paths, archive type and provider ID.
- **Recently Added** — check the rolling 14-day boundary.
- **To Be Imported** — combine the import folder, archive type, provider ID and metadata state.
- **Unscraped** — distinguish missing provider IDs from populated ones and respect path exclusions.

[Return to the roadmap](roadmap.md)
