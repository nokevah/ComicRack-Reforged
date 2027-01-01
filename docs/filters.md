# Filters and Smart Lists

Open **All Comics → Filters**. Pick values under **Quick filters**. Close the drawer to browse the results. The chips above the covers show which filters are active. Remove a chip to broaden the results.

## Combine conditions

Under **Advanced rules**, choose **Any groups** and add two groups. Set each to **All groups**. In the first, select DC Comics and In progress. In the second, select Image and Not started. The results include comics that satisfy either pair. Choose **Edit group** to change a pair. Excluding a field removes matches for any of its selected values.

Choose **Save as Smart List**, enter a name and save. The list appears in the sidebar and updates as your library changes. Edit the list and choose **Save changes** to update it in place.

## Virtual Tags

Choose the **Virtual Tags** tab beside **Advanced rules** in **All Comics → Filters**. Each card shows its template, actions and computed values. Select **+ New tag**. Name the tag **Publisher Year**, keep the template `{Publisher} · {Year}` and choose **Save tag**. The preview samples the selected comic and up to the first 64 catalogue entries. Each comic with both fields now has a computed label under **Issue Details → Metadata**. Pick a value in the drawer to filter by it, or save that filter as a Smart List.

- Use literal text and metadata names in braces, for example `{Series} #{Issue}`, `{Writer}`, `{Volume}`, `{Pages}`, `{Reading}` or `{Read Percentage}%`.
- Use `Box {Custom:Storage Box}` for an exact custom field name. Use `{Tag:1}` to reuse the output of tag #1. References use the number displayed beside the tag name.
- A missing input or a result over 1,024 bytes leaves that comic without the label. Templates accept up to 512 bytes. No scripts run.
- Renaming keeps the tag ID. Filters compare that ID and the exact computed text. Changing a template can change which comics match. Disabling a tag removes its values until it is enabled again. Disable dependent tags first.
- Definitions live in the catalogue. Computed labels are never embedded in comic archives. This editor does not import CE caption formats.

## Custom Fields

Open **Issue Details → Edit Metadata → + Add field**. Enter a name and text value, such as **Storage Box** and **12**, then choose **Save to Library**. Edit or remove entries in the same place. Each issue can have up to 32 fields. Names must be unique on that issue and cannot contain an equals sign.

In **Filters → Custom Fields**, select **Storage Box = 12**. Each option is an exact name and value pair. Use consistent spelling and capitalization across issues. Changing a name on one issue leaves existing Smart List rules unchanged. To require two different pairs, put each in its own group under **All groups**.

These fields stay in the Reforged catalogue. Editing only personal fields leaves the archive alone. The standard CBZ writer does not export them.

## Read Percentage

Open **Filters → Read Percentage**. Choose **Under 10%** for CE’s Never Read rule or **At least 95%** for near-complete and finished issues. For a custom rule, choose a comparison, enter a whole number from 0 to 100 and click **Apply**. Save the result as a Smart List to reuse it.

The first page and unknown page counts give 0%. Later pages use the current page divided by the page count, rounded down with a minimum of 1%. Explicitly finished books count as 100%. These filters leave bookmarks and the Finished flag alone.
