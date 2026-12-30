use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Paragraph, Row, Table, TableState},
};
use std::collections::VecDeque;
use std::{
    io,
    time::{Duration, Instant},
};
use sysinfo::{Pid, Process, ProcessRefreshKind, ProcessesToUpdate, System};

const HISTORY: usize = 61;
type Sample = [Option<f64>; 5];

// Each Braille cell has two columns and four rows of independently addressable dots.
fn dotted_trace(
    history: &VecDeque<Sample>,
    metric: usize,
    scale: f64,
    width: usize,
    height: usize,
) -> Vec<String> {
    const DOTS: [[u8; 4]; 2] = [[1, 2, 4, 64], [8, 16, 32, 128]];
    let mut cells = vec![vec![0u8; width]; height];
    let mut previous: Option<(i32, i32)> = None;
    let max_y = (height * 4 - 1) as f64;
    for (index, sample) in history.iter().enumerate() {
        let Some(value) = sample[metric] else {
            previous = None;
            continue;
        };
        let slot = HISTORY - history.len() + index;
        let x = (slot * (width * 2 - 1) / (HISTORY - 1)) as i32;
        let y = ((1.0 - (value / scale).clamp(0.0, 1.0)) * max_y).round() as i32;
        let (from_x, from_y) = previous.unwrap_or((x, y));
        let steps = (x - from_x).max((y - from_y).abs()).max(1);
        for step in 0..=steps {
            let fraction = f64::from(step) / f64::from(steps);
            let col = (f64::from(from_x) + f64::from(x - from_x) * fraction).round() as usize;
            let row = (f64::from(from_y) + f64::from(y - from_y) * fraction).round() as usize;
            cells[row / 4][col / 2] |= DOTS[col % 2][row % 4];
        }
        previous = Some((x, y));
    }
    cells
        .into_iter()
        .map(|row| {
            row.into_iter()
                .map(|mask| {
                    if mask == 0 {
                        ' '
                    } else {
                        char::from_u32(0x2800 + u32::from(mask)).unwrap()
                    }
                })
                .collect()
        })
        .collect()
}

fn draw_history(frame: &mut Frame, area: Rect, history: &VecDeque<Sample>, focused: bool) {
    let labels = if focused {
        ["CPU", "RAM", "GPU", "IN", "OUT"]
    } else {
        ["CPU", "RAM", "DISK", "GPU", "NET"]
    };
    let colors = [
        Color::LightGreen,
        Color::Cyan,
        Color::Yellow,
        Color::Magenta,
        Color::LightBlue,
    ];
    let margin = if focused { 16 } else { 11 };
    let width = usize::from(area.width).saturating_sub(margin);
    if width == 0 {
        return;
    }
    let axis = area.height >= 11 && width >= 12;
    let rows = usize::from(area.height) - usize::from(axis);
    let mut lines = Vec::new();
    for (metric, label) in labels.iter().enumerate() {
        let height = rows / 5 + usize::from(metric < rows % 5);
        if height == 0 {
            break;
        }
        let traffic = focused && metric >= 3;
        let scale = if traffic {
            let peak = history
                .iter()
                .filter_map(|sample| sample[metric])
                .fold(1.0, f64::max);
            let unit = 10f64.powf(peak.log10().floor());
            (peak / unit).ceil() * unit
        } else {
            100.0
        };
        let trace = dotted_trace(history, metric, scale, width, height);
        for (row, dots) in trace.into_iter().enumerate() {
            let name = if row == 0 { *label } else { "" };
            let tick = if row == 0 {
                if traffic { rate(scale) } else { "100%".into() }
            } else if row == height - 1 {
                "0".into()
            } else if height >= 3 && row == height / 2 && height % 2 == 1 {
                if traffic {
                    rate(scale / 2.0)
                } else {
                    "50%".into()
                }
            } else {
                String::new()
            };
            let edge = if row == 0 {
                "┌"
            } else if row == height - 1 {
                "└"
            } else {
                "│"
            };
            lines.push(Line::from(vec![
                Span::styled(format!("{name:<5}"), colors[metric]),
                Span::styled(
                    format!("{tick:>size$} {edge}", size = margin - 7),
                    Color::Gray,
                ),
                Span::styled(dots, colors[metric]),
            ]));
        }
    }
    if axis {
        let mut ticks = vec![b' '; width];
        ticks[..4].copy_from_slice(b"-60s");
        ticks[width - 3..].copy_from_slice(b"now");
        if width >= 16 {
            ticks[width / 2 - 2..width / 2 + 2].copy_from_slice(b"-30s");
        }
        if width >= 32 {
            for (pos, text) in [(width / 4, b"-45s"), (width * 3 / 4, b"-15s")] {
                ticks[pos - 2..pos + 2].copy_from_slice(text);
            }
        }
        lines.push(Line::styled(
            format!(
                "{}{}",
                " ".repeat(margin),
                String::from_utf8(ticks).unwrap()
            ),
            Color::Gray,
        ));
    }
    frame.render_widget(Paragraph::new(lines), area);
}
fn rate(bytes: f64) -> String {
    match bytes {
        b if b >= 1e9 => format!("{:.1}GB/s", b / 1e9),
        b if b >= 1e6 => format!("{:.1}MB/s", b / 1e6),
        b if b >= 1e3 => format!("{:.1}KB/s", b / 1e3),
        b => format!("{b:.0}B/s"),
    }
}

fn usage_bar(label: &'static str, percent: f64, width: usize) -> Line<'static> {
    let percent = percent.clamp(0.0, 100.0);
    let mut line = Line::from(Span::styled(
        label,
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    ));
    let value = format!(" {percent:5.1}%");
    let cells = width.saturating_sub(label.len() + value.len() + 3);
    if cells > 0 {
        line.push_span(" [");
        let filled = (percent * cells as f64 / 100.0).round() as usize;
        let mut start = 0;
        for (limit, color) in [
            (60, Color::LightGreen),
            (85, Color::Yellow),
            (100, Color::LightRed),
        ] {
            let end = filled.min(cells * limit / 100);
            line.push_span(Span::styled("|".repeat(end - start), color));
            start = end;
        }
        line.push_span(Span::styled("·".repeat(cells - filled), Color::DarkGray));
        line.push_span("]");
    }
    line.push_span(value);
    line
}

#[derive(Clone, Copy)]
enum Sort {
    Cpu,
    Memory,
    Name,
}
mod focus;
mod search;
struct App {
    search: Option<search::Search>,
    focus: Option<focus::Focus>,
    history: VecDeque<Sample>,
    sys: System,
    activity: crate::activity::Activity,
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
            search: None,
            focus: None,
            history: VecDeque::with_capacity(HISTORY),
            sys: System::new(),
            activity: crate::activity::Activity::new(),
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
                ProcessRefreshKind::nothing()
                    .with_cpu()
                    .with_memory()
                    .with_exe(sysinfo::UpdateKind::OnlyIfNotSet)
                    .with_disk_usage(),
            );
            if let Some(name) = self.search.as_mut().and_then(|s| s.resolve(&self.sys)) {
                self.history.clear();
                self.focus = Some(focus::Focus::new(name));
                self.search = None;
            }
            if self.history.len() == HISTORY {
                self.history.pop_front();
            }
            if let Some(focus) = &mut self.focus {
                focus.refresh(&self.sys, &mut self.activity);
                self.history.push_back(focus.sample());
            } else {
                self.activity.refresh(None);

                self.history.push_back([
                    Some(self.sys.global_cpu_usage().into()),
                    Some(
                        100.0 * self.sys.used_memory() as f64
                            / self.sys.total_memory().max(1) as f64,
                    ),
                    self.activity.disk,
                    self.activity.gpu,
                    self.activity.network.as_ref().map(|n| n.percent()),
                ]);
            }
        }
        let query = self.query.to_lowercase();
        let mut rows: Vec<_> = self
            .sys
            .processes()
            .values()
            .filter(|p| {
                p.pid().as_u32() != 0
                    && self.focus.as_ref().is_none_or(|f| f.matches(p))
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
        if let Some(search) = &self.search {
            return search.draw(frame);
        }
        let [content, footer] =
            Layout::vertical([Constraint::Min(1), Constraint::Length(2)]).areas(frame.area());
        let [left, body] =
            Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)])
                .areas(content);
        let height = self
            .focus
            .as_ref()
            .map_or(6, |f| f.height(left, self.sys.cpus().len()));
        let [summary, charts] = Layout::vertical([
            Constraint::Length(height.min(left.height.saturating_sub(5))),
            Constraint::Fill(1),
        ])
        .areas(left);
        draw_history(frame, charts, &self.history, self.focus.is_some());
        if let Some(focus) = &self.focus {
            focus.draw(frame, summary);
        } else {
            let used = self.sys.used_memory() as f64;
            let total = self.sys.total_memory() as f64;
            let ram = 100.0 * used / total.max(1.0);
            let gib = 1_073_741_824.0;
            let minutes = System::uptime() / 60;
            let count = self.sys.processes().len()
                - usize::from(self.sys.process(Pid::from_u32(0)).is_some());
            let memory = format!("  {:.1} / {:.1} GiB", used / gib, total / gib);
            let [metrics, status] =
                Layout::vertical([Constraint::Length(5), Constraint::Length(1)]).areas(summary);
            let meters = metrics;
            let width = usize::from(meters.width);
            let bar_width = if width >= memory.len() + 18 {
                width - memory.len()
            } else {
                width
            };
            let cpu_bar = usage_bar("CPU ", self.sys.global_cpu_usage().into(), bar_width);
            let mut ram_bar = usage_bar("RAM ", ram, bar_width);
            if bar_width < width {
                ram_bar.push_span(memory);
            }
            let meter = |label: &'static str, value: Option<f64>| match value {
                Some(percent) => usage_bar(label, percent, bar_width),
                None => Line::from(format!("{label}   N/A")),
            };
            let mut network = meter("NET ", self.activity.network.as_ref().map(|n| n.percent()));
            if let Some(n) = &self.activity.network {
                let rates = format!("  ↓{} ↑{}", rate(n.down), rate(n.up.unwrap_or_default()));
                if width >= rates.chars().count() + 18 {
                    network = usage_bar(
                        "NET ",
                        n.percent(),
                        bar_width.min(width - rates.chars().count()),
                    );
                    network.push_span(rates);
                }
            }
            let details = format!(
                "wintop   {count} processes   Uptime {}d {:02}h {:02}m   {} logical CPUs",
                minutes / 1440,
                minutes / 60 % 24,
                minutes % 60,
                self.sys.cpus().len()
            );
            frame.render_widget(
                Paragraph::new(vec![
                    cpu_bar,
                    ram_bar,
                    meter("DISK", self.activity.disk),
                    meter("GPU ", self.activity.gpu),
                    network,
                ]),
                meters,
            );
            let details = if details.len() > width {
                format!(
                    "wintop  {count} procs  {} CPUs  up {}h {}m",
                    self.sys.cpus().len(),
                    minutes / 60,
                    minutes % 60
                )
            } else {
                details
            };
            frame.render_widget(Paragraph::new(details), status);
        }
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
                Constraint::Length(7),
                Constraint::Length(7),
                Constraint::Length(8),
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
                "↑↓ select  {}  C CPU  M memory  N name  / search  F9 end  Q quit\n{}{}",
                if self.focus.is_some() {
                    "Esc all  PgUp/Dn cores"
                } else {
                    "Enter app"
                },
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
    fn open_app(&mut self, name: String) {
        self.search = None;
        self.query.clear();
        let mut focus = focus::Focus::new(name);
        focus.refresh(&self.sys, &mut self.activity);
        self.history.clear();
        self.history.push_back(focus.sample());
        self.focus = Some(focus);
        self.rebuild(false);
    }
    fn key(&mut self, code: KeyCode) -> bool {
        if let Some(search) = &mut self.search {
            match code {
                KeyCode::Up => search.index = search.index.saturating_sub(1),
                KeyCode::Down => search.down(),
                KeyCode::Enter => {
                    if let Some(name) = search.selected() {
                        self.open_app(name);
                    }
                }
                KeyCode::Esc => self.search = None,
                KeyCode::Char('q' | 'Q') => return false,
                _ => {}
            }
            return true;
        }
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
                KeyCode::Enter if self.focus.is_none() => {
                    if let Some(p) = self.selected() {
                        self.open_app(p.name().to_string_lossy().into_owned());
                    }
                }
                KeyCode::Esc if self.focus.is_some() => {
                    self.history.clear();
                    self.focus = None;
                    self.query.clear();
                    self.activity.refresh(None);
                    self.rebuild(false);
                }
                KeyCode::PageDown | KeyCode::PageUp if self.focus.is_some() => {
                    if let Some(f) = &mut self.focus {
                        f.page(code == KeyCode::PageDown);
                    }
                }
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
pub fn run(terminal: &mut DefaultTerminal, target: Option<String>) -> io::Result<()> {
    let mut app = App::new();
    app.search = target.map(search::Search::new);
    let mut deadline = Instant::now();
    loop {
        if Instant::now() >= deadline {
            deadline = Instant::now() + Duration::from_secs(1);
            app.rebuild(true);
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
    fn resolves_running_executable_and_returns_to_system_view() {
        let mut app = App::new();
        app.rebuild(true);
        let pid = Pid::from_u32(std::process::id());
        let exe = app
            .sys
            .process(pid)
            .unwrap()
            .name()
            .to_string_lossy()
            .to_lowercase();
        let stem = exe.trim_end_matches(".exe");
        for input in [exe.clone(), stem.to_uppercase(), format!("“{stem}”")] {
            let mut search = search::Search::new(input);
            assert_eq!(search.resolve(&app.sys).as_ref(), Some(&exe));
        }
        app.table
            .select(app.visible.iter().position(|id| *id == pid));
        app.key(KeyCode::Enter);
        assert!(app.focus.is_some());
        assert!(app.visible.contains(&pid));
        app.key(KeyCode::Esc);
        assert!(app.focus.is_none());
    }

    #[test]
    fn dots_preserve_gaps_and_distinguish_small_changes() {
        let samples = VecDeque::from([[Some(0.0); 5], [None; 5], [Some(5.0); 5]]);
        let lines = dotted_trace(&samples, 0, 100.0, 61, 5);
        assert!(lines[4].ends_with("⡀ ⠠"));
    }

    #[test]
    fn charts_stay_left_and_processes_start_at_midpoint() {
        let mut app = App::new();
        app.history.push_back([Some(100.0); 5]);
        for width in [64, 90, 160] {
            let mut terminal = Terminal::new(TestBackend::new(width, 28)).unwrap();
            terminal.draw(|frame| app.draw(frame)).unwrap();
            let buffer = terminal.backend().buffer();
            assert_eq!(buffer[(width / 2, 0)].symbol(), "┌");
            assert_eq!(buffer[(width / 2 - 1, 6)].symbol(), "⠈");
            assert_eq!(buffer[(width / 2 - 1, 25)].symbol(), "w");
        }
    }

    #[test]
    fn meters_fit_and_show_usage_bands() {
        for width in [13, 28, 80, 120] {
            for percent in [0.0, 42.5, 100.0] {
                let bar = usage_bar("RAM", percent, width);
                assert!(bar.width() <= width);
                assert!(bar.to_string().ends_with(&format!("{percent:.1}%")));
            }
        }
        let bar = usage_bar("CPU", 95.0, 33);
        let bands: Vec<_> = bar
            .spans
            .iter()
            .filter(|s| s.content.starts_with('|'))
            .map(|s| (s.content.len(), s.style.fg))
            .collect();
        assert_eq!(
            bands,
            [
                (12, Some(Color::LightGreen)),
                (5, Some(Color::Yellow)),
                (2, Some(Color::LightRed))
            ]
        );
    }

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
        let screen = terminal.backend().to_string();
        assert!(screen.contains("wintop"));
        assert!(screen.contains("procs"));
        assert!(screen.contains("GiB"));
        assert!(screen.contains("DISK"));
        assert!(screen.contains("GPU"));
        assert!(screen.contains("NET "));
        assert_eq!(
            screen
                .lines()
                .take(2)
                .filter(|line| line.contains('%'))
                .count(),
            2
        );
        assert_eq!(app.history.len(), 1);
        assert!(screen.contains("CPU  100% ┌"));
        assert!(screen.contains("-30s"));
        assert!(!app.key(KeyCode::Char('q')));
    }
}
