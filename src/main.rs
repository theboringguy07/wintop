#[cfg(not(windows))]
compile_error!("wintop requires Windows.");

#[cfg(windows)]
mod activity;
#[cfg(windows)]
mod monitor;
#[cfg(windows)]
mod trace;

#[cfg(windows)]
fn main() -> std::io::Result<()> {
    use std::io::{Error, ErrorKind, IsTerminal};
    let mut args = std::env::args().skip(1);
    let target = args.next();
    if args.next().is_some() {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "quote app names containing spaces",
        ));
    }
    match target.as_deref() {
        Some("--version" | "-V") => println!("wintop {}", env!("CARGO_PKG_VERSION")),
        Some("--help" | "-h") => println!(
            "wintop [app]\nExamples: wintop chrome, wintop \"Microsoft Edge\", wintop pwsh.exe\nRun as administrator for per-CPU and network tracing. Omit app for the system view."
        ),
        Some(name) if name.starts_with('-') || name.trim().is_empty() => {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "expected an app name (see --help)",
            ));
        }
        _ => {
            if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
                return Err(Error::other(
                    "open wintop in an interactive Windows terminal",
                ));
            }
            let mut terminal = ratatui::init();
            let result = monitor::run(&mut terminal, target);
            ratatui::restore();
            result?;
        }
    }
    Ok(())
}
