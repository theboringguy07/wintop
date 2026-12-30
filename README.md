# wintop

A Windows-only, keyboard-driven process monitor written in Rust. The dashboard refreshes each second. CPU percentages use total machine capacity, and the memory column shows working set in MiB.

## Run locally

In a Windows terminal with Rust and the MSVC build tools installed, run `cargo run --release --locked`. The portable binary is `target/release/wintop.exe`.

Use the arrow keys to select a process. C, M and N sort by CPU, memory and name. Press / to filter by name or PID, Enter to keep the filter, or Esc in the search field to clear it. F9 opens an end-process confirmation. Press Q or Ctrl+C to quit.

## Publish to crates.io

Set the GitHub Actions secret `CARGO_REGISTRY_TOKEN`. Push a tag such as `v0.1.0` on a commit from `main` matching the version in `Cargo.toml`. The workflow tests on Windows and publishes to crates.io.

## Submit to WinGet locally

For each release, build the tagged source with `cargo build --locked --release --target x86_64-pc-windows-msvc` and attach `target/x86_64-pc-windows-msvc/release/wintop.exe` to a public GitHub Release. Version 0.1.0 already has a published executable.

Clone your fork of Microsoft’s winget-pkgs repository once. These PowerShell commands use a sparse checkout to keep the working tree small.

```powershell
cd D:\Projects
git clone --filter=blob:none --sparse https://github.com/theboringguy07/winget-pkgs.git
cd winget-pkgs
git remote add upstream https://github.com/microsoft/winget-pkgs.git
git sparse-checkout set manifests/t/theboringguy07/wintop
```

For each version, start from a clean checkout. Download the published asset so the manifest hashes exactly what users will install.

```powershell
cd D:\Projects\winget-pkgs
$version = '0.1.0'
$tag = "v$version"
$repo = 'theboringguy07/wintop'
$dir = "manifests/t/theboringguy07/wintop/$version"
$exe = Join-Path $env:TEMP "wintop-$version.exe"
git fetch upstream master
git switch -c "wintop-$version" upstream/master
Invoke-WebRequest "https://github.com/$repo/releases/download/$tag/wintop.exe" -OutFile $exe -ErrorAction Stop
..\wintop\scripts\New-WinGetManifest.ps1 -Version $version -Tag $tag -Repository $repo -Executable $exe -OutputDirectory $dir
winget validate --manifest $dir
```

After validation succeeds, review the YAML, then push the branch to your fork.

```powershell
git add -- $dir
git diff --cached
git commit -m "New version: theboringguy07.wintop $version"
git push -u origin "wintop-$version"
```

Open a pull request from the pushed branch into `microsoft/winget-pkgs:master`. Follow the [WinGet submission guide](https://learn.microsoft.com/en-us/windows/package-manager/package/repository) and check the validation results on the pull request.
