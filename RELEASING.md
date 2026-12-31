# Preparing a Windows preview

Only a maintainer should tag a reviewed commit on main. Keep signing disabled until the Foundation approves the project and configures the GitHub connector. Ordinary pushes and pull requests can build unsigned executables without signing credentials.

## Configure once after approval

1. Restrict signing to the official repository, reviewed version tags and the Windows workflow. Require manual approval. Configure an archive containing only reforged.exe and reforged-cli.exe, require the ComicRack Reforged product name, equal product versions and Authenticode timestamps. Confirm the issued publisher identity against tools/verify.ps1.
2. Store the scoped submission credential as the Actions secret SIGNPATH_API_TOKEN. Set repository variables SIGNPATH_ORGANIZATION_ID, SIGNPATH_PROJECT_SLUG, SIGNPATH_POLICY_SLUG and SIGNPATH_ARTIFACT_SLUG from SignPath. Never commit the token.
3. Test the connector with the Foundation. Set SIGNPATH_ENABLED to true only when ready. Disable it and revoke the token if compromise is suspected.

## Each release

- Update Cargo.toml, Cargo.lock, licence notices, the guide, download links and roadmap. Check the intended release diff, including workflows and scripts. Run the Windows workflow from main.
- Tag the reviewed commit with v followed by its exact package version. Check the tag, commit and Actions build before approving in SignPath. Reject unexpected requests.
- The draft job requires successful signing. It verifies the publisher, timestamp and metadata on each file and packages only the two verified programs, notices and documentation. The separate dependency archive contains lockfile-checked registry packages.
- Inspect the draft, test extraction and launch in a clean Windows test folder, verify SHA256SUMS.txt and both file signatures, and finish the release notes. Retain the code signing and privacy links. Publish manually after review. Never replace an existing public version with new binaries.

See the [code signing policy](docs/signing.md).
