# Code signing policy

**The v0.7.0 Windows preview is unsigned.** We are seeking SignPath Foundation support. The following attribution applies only to releases signed through that program after approval.

> Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

## Who reviews releases?

- Committer and reviewer — [nokevah](https://github.com/nokevah)
- Signing approver — [nokevah](https://github.com/nokevah)

The maintainer reviews external contributions before merging. The Windows workflow builds both executables from the public repository with locked dependencies. Only version tags can enter the signing job. The approver must check the tag, source changes, build and artifacts, then manually approve each request in SignPath. A signed release must pass publisher, timestamp and version checks before packaging. The maintainer reviews the draft before publication.

## Check a download

Download the Windows archive and SHA256SUMS.txt from the [same release](https://github.com/nokevah/ComicRack-Reforged/releases). Open PowerShell in the download folder and run the following command with the actual ZIP filename.

```powershell
Get-FileHash .\ComicRack-Reforged-0.7.0-windows-x64.zip -Algorithm SHA256
```

Compare every character with the matching filename in the checksum list. A checksum detects changes against that list. It cannot establish who published the file. If anything differs, stop and download again from the official release.

For a release labelled signed, open **Properties → Digital Signatures** on each extracted executable. Check that Windows reports a valid signature from SignPath Foundation before running it.

[Privacy policy](privacy.md) · [Report a security concern](https://github.com/nokevah/ComicRack-Reforged/security/advisories/new)
