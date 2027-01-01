# Verify your download

Windows builds are unsigned. Windows may display an unknown publisher warning. Use the official release page and stop if you are unsure about a file.

## Compare SHA-256 checksums

Download the Windows archive and SHA256SUMS.txt from the [same release](https://github.com/nokevah/ComicRack-Reforged/releases). Open PowerShell in the download folder and run the following command with the actual ZIP filename.

```powershell
Get-FileHash .\ComicRack-Reforged-0.7.2-windows-x64.zip -Algorithm SHA256
```

Compare every character with the matching filename in the checksum list. A checksum detects changes against that list. It cannot establish who published the file. If anything differs, stop and download again from the official release.

[Privacy policy](privacy.md) · [Report a security concern](https://github.com/nokevah/ComicRack-Reforged/security/advisories/new)
