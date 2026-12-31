# Portable Windows releases

Run **Actions → Windows preview → Run workflow** to test a build without publishing. The windows-preview artifact contains the unsigned app ZIP, dependency sources and checksums. Download the artifact and extract the inner Windows ZIP to a fresh test folder.

## Optional public preview

1. Review the changes on main. Update Cargo.toml, Cargo.lock, dependency notices, roadmap, version-specific links and the guide together. Confirm tests and packaging pass.
2. Push a tag matching the package version exactly, for example v0.7.1 for version 0.7.1. The tag job verifies product metadata, packages the app and matching registry sources, checks hashes and creates a draft prerelease.
3. Review the draft. Test extraction and launch in a clean folder, compare SHA256SUMS.txt, finish the notes and preserve the unsigned warning. Only publish manually when ready. Leave previously published archives intact.

[Verify downloads](docs/signing.md)
