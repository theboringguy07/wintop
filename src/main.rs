#[cfg(not(windows))]
compile_error!("wintop requires Windows.");

#[cfg(windows)]
mod activity;
#[cfg(windows)]
mod monitor;

#[cfg(windows)]
fn main() -> std::io::Result<()> {
    use std::io::{Error, ErrorKind, IsTerminal};
    match std::env::args_os()
        .nth(1)
        .as_deref()
        .and_then(|arg| arg.to_str())
    {
        Some("--version" | "-V") => println!("wintop {}", env!("CARGO_PKG_VERSION")),
        Some("--help" | "-h") => println!(
            "wintop [--help | --version]\nStart without arguments to open the interactive Windows process monitor."
        ),
        Some(_) => {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "unknown option (see --help)",
            ));
        }
        None => {
            if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
                return Err(Error::other(
                    "open wintop in an interactive Windows terminal",
                ));
            }
            let mut terminal = ratatui::init();
            let result = monitor::run(&mut terminal);
            ratatui::restore();
            result?;
        }
    }
    Ok(())
}
