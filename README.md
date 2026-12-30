# wintop

**wintop** is a keyboard-driven system and process monitor for Windows, written in Rust. Watch CPU, memory, disk, GPU, and network activity alongside a live process list, all in one terminal window.

The dashboard refreshes every second. The left pane shows current usage and a minute of history. The right pane lists running processes by name, process ID (PID), CPU usage, and memory.

## Installation

### Cargo

With [Rust and Cargo](https://rustup.rs/) installed on Windows, install the [wintop crate](https://crates.io/crates/wintop) and launch it from your terminal.

```powershell
cargo install wintop --locked
wintop
```

### Portable executable

Download [wintop.exe for Windows x64](https://github.com/theboringguy07/wintop/releases/latest/download/wintop.exe). Open PowerShell in the download folder and run the executable.

```powershell
.\wintop.exe
```

## Usage

Run `wintop` in an interactive terminal. The process list starts with the highest CPU usage first.

To find the Chrome process using the most memory, press `/`, type `chrome`, press `Enter`, then press `M`. Use the arrow keys to follow a process as the table updates. To show all processes again, press `/` and then `Esc`.

### Keyboard shortcuts

| Key | Action |
| --- | --- |
| `↑` / `↓` | Select a process |
| `C` | Sort by CPU usage, highest first |
| `M` | Sort by memory usage, highest first |
| `N` | Sort by executable name |
| `/` | Filter by name or PID as you type |
| `Enter` | Keep the filter and return to the process list |
| `Esc` | Clear the filter while editing it |
| `F9` | Ask to end the selected process |
| `Y` / `N` | Confirm or cancel the end-process prompt |
| `Q` / `Ctrl+C` | Quit from the process list |

Ending a process can discard unsaved work. Check the selected PID before confirming, especially when several processes share a name.

### Reading the dashboard

The dotted charts show the newest sample on the right. Each chart uses a 0–100% scale. Filtering the process list keeps the charts system-wide.

| Meter | What it measures |
| --- | --- |
| CPU | Total processor usage across all logical CPUs |
| RAM | Physical memory in use as a share of installed memory |
| DISK | Average active time across physical disks |
| GPU | Utilization of the busiest GPU engine |
| NET | The busiest adapter’s higher download or upload rate as a percentage of its link speed |

In the process list, **CPU %** is the process’s share of total CPU capacity. On a machine with eight logical CPUs, one fully occupied logical CPU accounts for about 12.5%. **MiB** shows the process’s working set in mebibytes.

`N/A` means Windows has yet to provide a usable sample for that meter. Widen the terminal to see additional details such as download and upload speeds.

### Command-line options

| Command | Action |
| --- | --- |
| `wintop` | Open the dashboard |
| `wintop --help` or `wintop -h` | Show command-line help |
| `wintop --version` or `wintop -V` | Print the installed version |

## License

[MIT](https://github.com/theboringguy07/wintop/blob/main/LICENSE)
