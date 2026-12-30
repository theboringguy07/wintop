# wintop

A Windows-only, keyboard-driven process monitor written in Rust. The dashboard refreshes each second. CPU percentages use total machine capacity, and the memory column shows working set in MiB.

## Run locally

In a Windows terminal with Rust and the MSVC build tools installed, run `cargo run --release --locked`. The portable binary is `target/release/wintop.exe`.

Use the arrow keys to select a process. C, M and N sort by CPU, memory and name. Press / to filter by name or PID, Enter to keep the filter, or Esc in the search field to clear it. F9 opens an end-process confirmation. Press Q or Ctrl+C to quit.

## Release through crates.io and WinGet

Set the GitHub Actions repository secrets `CARGO_REGISTRY_TOKEN` for crates.io and `WINGET_TOKEN` for WinGet Create. Use a [classic GitHub token with the `public_repo` scope](https://github.com/microsoft/winget-create/blob/main/doc/token.md). The GitHub release asset must be publicly downloadable.

Push a version tag such as `v0.1.0` on a commit from `main` matching the version in `Cargo.toml`. After Windows tests pass, separate jobs publish the crate and attach the portable x64 `wintop.exe` to a GitHub Release. WinGet Create submits a manifest for `theboringguy07.wintop` to Microsoft for review. If one job fails, retry only failed jobs to avoid repeating a successful submission.
