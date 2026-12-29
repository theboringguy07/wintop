use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    style::{Color, Modifier, Style},
    widgets::{Block, Paragraph, Row, Table, TableState},
};
use std::{
    io,
    time::{Duration, Instant},
};
use sysinfo::{Pid, Process, ProcessRefreshKind, ProcessesToUpdate, System};

#[derive(Clone, Copy)]
enum Sort {
    Cpu,
    Memory,
    Name,
}
struct App {
    sys: System,
    sort: Sort,
    query: String,
    editing: bool,
    table: TableState,
    visible: Vec<Pid>,
    confirm: Option<(Pid, u64, String)>,
    message: String,
}
impl App {
    fn new() -> Self {
        Self {
            sys: System::new(),
            sort: Sort::Cpu,
            query: String::new(),
            editing: false,
            table: TableState::default(),
            visible: Vec::new(),
            confirm: None,
            message: String::new(),
        }
    }
    fn selected(&self) -> Option<&Process> {
        self.sys.process(*self.visible.get(self.table.selected()?)?)
    }
    fn rebuild(&mut self, refresh: bool) {
        let selected = self.selected().map(|p| (p.pid(), p.start_time()));
        if refresh {
            self.sys.refresh_cpu_usage();
            self.sys.refresh_memory();
            self.sys.refresh_processes_specifics(
                ProcessesToUpdate::All,
                true,
                ProcessRefreshKind::nothing().with_cpu().with_memory(),
            );
        }
        let query = self.query.to_lowercase();
        let mut rows: Vec<_> = self
            .sys
            .processes()
            .values()
            .filter(|p| {
                p.pid().as_u32() != 0
                    && (p.name().to_string_lossy().to_lowercase().contains(&query)
                        || p.pid().to_string().contains(&query))
            })
            .collect();
        rows.sort_unstable_by(|a, b| {
            let order = match self.sort {
                Sort::Cpu => b.cpu_usage().total_cmp(&a.cpu_usage()),
                Sort::Memory => b.memory().cmp(&a.memory()),
                Sort::Name => a.name().cmp(b.name()),
            };
            order.then_with(|| a.pid().cmp(&b.pid()))
        });
        let index = rows
            .iter()
            .position(|p| Some((p.pid(), p.start_time())) == selected);
        self.visible = rows.iter().map(|p| p.pid()).collect();
        self.table.select(if self.visible.is_empty() {
            None
        } else {
            Some(index.unwrap_or(0))
        });
    }
    fn draw(&mut self, frame: &mut Frame) {
        let [summary, body, footer] = Layout::vertical([
            Constraint::Length(2),
            Constraint::Min(1),
            Constraint::Length(2),
        ])
        .areas(frame.area());
        let gib = 1073741824.0;
        frame.render_widget(
            Paragraph::new(format!(
                "wintop   CPU {:.1}%   RAM {:.1} / {:.1} GiB",
                self.sys.global_cpu_usage(),
                self.sys.used_memory() as f64 / gib,
                self.sys.total_memory() as f64 / gib
            ))
            .style(
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            summary,
        );
        let cores = self.sys.cpus().len().max(1) as f32;
        let rows = self
            .visible
            .iter()
            .filter_map(|id| self.sys.process(*id))
            .map(|p| {
                Row::new([
                    p.name().to_string_lossy().into_owned(),
                    p.pid().to_string(),
                    format!("{:.1}", p.cpu_usage() / cores),
                    format!("{:.1}", p.memory() as f64 / 1048576.0),
                ])
            });
        let sort = match self.sort {
            Sort::Cpu => "CPU",
            Sort::Memory => "memory",
            Sort::Name => "name",
        };
        let table = Table::new(
            rows,
            [
                Constraint::Fill(1),
                Constraint::Length(8),
                Constraint::Length(7),
                Constraint::Length(10),
            ],
        )
        .block(Block::bordered().title(format!(
            " Processes ({}) | sort: {} ",
            self.visible.len(),
            sort
        )))
        .header(Row::new(["Name", "PID", "CPU %", "MiB"]).style(Style::default().fg(Color::Cyan)))
        .row_highlight_style(Style::default().fg(Color::Black).bg(Color::Cyan))
        .highlight_symbol("> ");
        frame.render_stateful_widget(table, body, &mut self.table);
        let footer_text = if let Some((pid, _, name)) = &self.confirm {
            format!("End {name} (PID {pid})? Unsaved work may be lost.\nY confirm   Esc cancel")
        } else if self.editing {
            format!(
                "Search name or PID: {}_\nEnter apply   Esc clear",
                self.query
            )
        } else {
            format!(
                "↑↓ select   C CPU   M memory   N name   / search   F9 end   Q quit\n{}{}",
                if self.query.is_empty() {
                    String::new()
                } else {
                    format!("Filter: {}   ", self.query)
                },
                self.message
            )
        };
        frame.render_widget(Paragraph::new(footer_text), footer);
    }
    fn key(&mut self, code: KeyCode) -> bool {
        if let Some((pid, started, _)) = &self.confirm {
            if matches!(code, KeyCode::Char('y' | 'Y')) {
                let killed = self
                    .sys
                    .process(*pid)
                    .is_some_and(|p| p.start_time() == *started && p.kill());
                self.message = if killed {
                    "End requested."
                } else {
                    "Could not end process (exited or access denied)."
                }
                .into();
                self.confirm = None;
            } else if matches!(code, KeyCode::Esc | KeyCode::Char('n' | 'N')) {
                self.confirm = None;
            }
        } else if self.editing {
            match code {
                KeyCode::Enter => self.editing = false,
                KeyCode::Esc => {
                    self.query.clear();
                    self.editing = false;
                }
                KeyCode::Backspace => {
                    self.query.pop();
                }
                KeyCode::Char(c) => self.query.push(c),
                _ => {}
            }
            self.rebuild(false);
        } else {
            match code {
                KeyCode::Char('q' | 'Q') => return false,
                KeyCode::Up => self.table.select_previous(),
                KeyCode::Down if !self.visible.is_empty() => self.table.select(Some(
                    (self.table.selected().unwrap_or(0) + 1).min(self.visible.len() - 1),
                )),
                KeyCode::Char('/') => self.editing = true,
                KeyCode::F(9) => {
                    self.confirm = self.selected().map(|p| {
                        (
                            p.pid(),
                            p.start_time(),
                            p.name().to_string_lossy().into_owned(),
                        )
                    })
                }
                KeyCode::Char(c @ ('c' | 'm' | 'n' | 'C' | 'M' | 'N')) => {
                    self.sort = match c.to_ascii_lowercase() {
                        'm' => Sort::Memory,
                        'n' => Sort::Name,
                        _ => Sort::Cpu,
                    };
                    self.rebuild(false);
                }
                _ => {}
            }
        }
        true
    }
}
pub fn run(terminal: &mut DefaultTerminal) -> io::Result<()> {
    let mut app = App::new();
    let mut deadline = Instant::now();
    loop {
        if Instant::now() >= deadline {
            app.rebuild(true);
            deadline = Instant::now() + Duration::from_secs(1);
        }
        terminal.draw(|f| app.draw(f))?;
        if event::poll(deadline.saturating_duration_since(Instant::now()))?
            && let Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
        {
            if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                break;
            }
            if !app.key(key.code) {
                break;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn process_selection_survives_sort_and_confirmation_can_be_cancelled() {
        let mut app = App::new();
        app.rebuild(true);
        let pid = Pid::from_u32(std::process::id());
        app.table
            .select(app.visible.iter().position(|id| *id == pid));
        app.key(KeyCode::Char('m'));
        assert_eq!(app.selected().unwrap().pid(), pid);
        app.key(KeyCode::F(9));
        assert_eq!(app.confirm.as_ref().unwrap().0, pid);
        app.key(KeyCode::Esc);
        assert!(app.confirm.is_none());
        app.key(KeyCode::Char('/'));
        for ch in pid.to_string().chars() {
            app.key(KeyCode::Char(ch));
        }
        app.key(KeyCode::Enter);
        assert!(app.visible.contains(&pid));
        let mut terminal = Terminal::new(TestBackend::new(90, 20)).unwrap();
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert!(format!("{}", terminal.backend()).contains("wintop"));
        assert!(!app.key(KeyCode::Char('q')));
    }
}
