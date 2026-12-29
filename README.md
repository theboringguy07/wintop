# wintop

A Windows-only, keyboard-driven process monitor written in Rust. The dashboard refreshes each second. CPU percentages use total machine capacity, and the memory column shows working set in MiB.

## Run locally

In a Windows terminal with Rust and the MSVC build tools installed, run `cargo run --release --locked`. The portable binary is `target/release/wintop.exe`.

Use the arrow keys to select a process. C, M and N sort by CPU, memory and name. Press / to filter by name or PID, Enter to keep the filter, or Esc in the search field to clear it. F9 opens an end-process confirmation. Press Q or Ctrl+C to quit.

## Release through WinGet

Build on Windows with `cargo build --release --locked --target x86_64-pc-windows-msvc`. Attach `target/x86_64-pc-windows-msvc/release/wintop.exe` to a versioned public release. Use its permanent, version-specific URL and compute the SHA-256 of that exact file with `Get-FileHash .\wintop.exe -Algorithm SHA256`.

Create the manifest with your chosen publisher, package identifier, license, release URL and checksum. Set the architecture to `x64`, installer type to `portable`, and command to `wintop`. Validate the manifest with `winget validate --manifest <manifest-directory>`, test a local installation, then submit it to the WinGet community repository.

[Microsoft's manifest guide](https://learn.microsoft.com/en-us/windows/package-manager/package/manifest)
