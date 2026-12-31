[Home](../README.md)　/　**Build from source**

# Build the Windows preview

For a ready-to-run copy, follow [Getting started](first-run.md). To compile the preview yourself, use the **v0.7.0** tag.

1. Install stable Rust for **x86_64-pc-windows-msvc** (tested with Rust 1.101.0), Visual Studio Build Tools with Desktop development with C++, and the Windows SDK.
2. Open an x64 Developer PowerShell in the checkout. Check that both Windows SDK tools below resolve to executable paths.
3. Run the tests and build both programs.

```powershell
Get-Command rc.exe, fxc.exe
$env:GPUI_FXC_PATH = (Get-Command fxc.exe).Source
cargo test --locked
cargo build --release --locked --bins
```

Copy `target/release/reforged.exe` and `target/release/reforged-cli.exe` into a new writable folder before testing. Keep your usual catalogue separate.

## Source and licences

The [release](https://github.com/nokevah/ComicRack-Reforged/releases/tag/v0.7.0) includes this project's source at the tagged commit. Cargo normally downloads dependencies automatically using the versions and checksums in Cargo.lock. The separate dependency ZIP contains the Windows build's registry packages in their original .crate format (gzip-compressed tar archives), including option-ext under MPL 2.0. You can inspect them with `tar -xf` followed by the package filename.

The distributed Windows build remaps local compiler paths and uses the MSVC linker option `/PDBALTPATH:%_PDB%` for privacy. Local builds can differ in their binary hashes.
