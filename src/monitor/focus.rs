use super::{rate, usage_bar};
use crate::{
    activity::Activity,
    trace::{Reading, Trace},
};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    text::Line,
    widgets::Paragraph,
};
use std::{collections::HashSet, time::Instant};
use sysinfo::{Process, System};

pub struct Focus {
    name: String,
    trace: Option<Result<Trace, u32>>,
    reading: Option<Reading>,
    last: Option<Instant>,
    count: usize,
    cores: usize,
    cpu: f64,
    ram: u64,
    memory_percent: f64,
    gpu: Option<f64>,
    read: f64,
    write: f64,
    page: usize,
}

impl Focus {
    pub fn new(name: String) -> Self {
        Self {
            name: name.to_lowercase(),
            trace: None,
            reading: None,
            last: None,
            count: 0,
            cores: 0,
            cpu: 0.0,
            ram: 0,
            memory_percent: 0.0,
            gpu: None,
            read: 0.0,
            write: 0.0,
            page: 0,
        }
    }

    pub fn matches(&self, p: &Process) -> bool {
        p.name().to_string_lossy().to_lowercase() == self.name
    }

    pub fn refresh(&mut self, sys: &System, activity: &mut Activity) {
        let now = Instant::now();
        let seconds = self
            .last
            .replace(now)
            .map(|last| (now - last).as_secs_f64())
            .unwrap_or(f64::INFINITY);
        let mut pids = HashSet::new();
        self.cores = sys.cpus().len().max(1);
        self.cpu = 0.0;
        self.ram = 0;
        self.read = 0.0;
        self.write = 0.0;
        for p in sys.processes().values() {
            if !self.matches(p) {
                continue;
            }
            pids.insert(p.pid().as_u32());
            self.cpu += f64::from(p.cpu_usage()) / self.cores as f64;
            self.ram += p.memory();
            let io = p.disk_usage();
            self.read += io.read_bytes as f64 / seconds;
            self.write += io.written_bytes as f64 / seconds;
        }
        self.count = pids.len();
        self.memory_percent = self.ram as f64 * 100.0 / sys.total_memory().max(1) as f64;
        activity.refresh(Some(&pids));
        self.gpu = activity.gpu;
        self.reading = None;
        if pids.is_empty() {
            self.trace = None;
        } else if let Some(Ok(trace)) = &self.trace {
            match trace.update(pids) {
                Ok(reading) => self.reading = reading,
                Err(code) => self.trace = Some(Err(code)),
            }
        } else if self.trace.is_none() {
            self.trace = Some(Trace::start(self.cores, pids));
        }
    }

    pub fn page(&mut self, forward: bool) {
        self.page = if forward {
            self.page.saturating_add(1)
        } else {
            self.page.saturating_sub(1)
        };
    }

    pub fn sample(&self) -> super::Sample {
        [
            Some(self.cpu),
            Some(self.memory_percent),
            self.gpu,
            self.reading.as_ref().map(|r| r.incoming),
            self.reading.as_ref().map(|r| r.outgoing),
        ]
    }

    pub fn height(&self, area: Rect, cores: usize) -> u16 {
        if self.count == 0 {
            return 2;
        }
        if self.reading.is_none() {
            return 7;
        }
        let columns = (area.width / 21).max(1);
        let rows = (cores as u16).div_ceil(columns);
        (7 + rows).min((area.height / 2).max(8))
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect) {
        let width = usize::from(area.width);
        let title = format!("wintop   {}   {} processes", self.name, self.count);
        let mut lines = vec![Line::styled(title, Style::default().fg(Color::Cyan))];
        if self.count == 0 {
            lines.push(Line::raw("Waiting for the app to start...   Q quit"));
            frame.render_widget(Paragraph::new(lines), area);
            return;
        }
        let meter_width = width.saturating_sub(17).max(18).min(width);
        lines.push(usage_bar("CPU", self.cpu, meter_width));
        let mut ram = usage_bar("RAM", self.memory_percent, meter_width);
        ram.push_span(format!("  {:.1} MiB", self.ram as f64 / 1048576.0));
        lines.push(ram);
        lines.push(self.gpu.map_or_else(
            || Line::raw("GPU   N/A"),
            |gpu| usage_bar("GPU", gpu, meter_width),
        ));
        let net = self.reading.as_ref().map_or_else(
            || "NET IN   N/A          NET OUT  N/A".to_owned(),
            |r| {
                format!(
                    "NET IN   {:<13}NET OUT  {}",
                    rate(r.incoming),
                    rate(r.outgoing)
                )
            },
        );
        lines.push(Line::styled(net, Color::LightBlue));
        lines.push(Line::raw(format!(
            "IO READ  {:<13}IO WRITE {}",
            rate(self.read),
            rate(self.write)
        )));
        let columns = (width / 21).max(1);
        let capacity = columns * usize::from(area.height.saturating_sub(7)).max(1);
        let start = self.page.min((self.cores - 1) / capacity) * capacity;
        let end = (start + capacity).min(self.cores);
        let status = match &self.trace {
            Some(Err(5 | 1314)) => "CPU grid + network need Administrator access".to_owned(),
            Some(Err(code)) => format!("CPU grid + network unavailable (Windows error {code})"),
            _ if self.reading.is_none() => "Sampling logical CPUs and network...".to_owned(),
            _ => format!(
                "Logical CPUs  {}-{} of {}   |   % of each CPU used by {}",
                start,
                end - 1,
                self.cores,
                self.name
            ),
        };
        lines.push(Line::styled(status, Color::Yellow));
        if self.reading.is_none() {
            frame.render_widget(Paragraph::new(lines), area);
            return;
        }
        for row in (start..end).step_by(columns) {
            let mut line = Line::default();
            for i in row..(row + columns).min(end) {
                let percent = self.reading.as_ref().and_then(|r| r.cores.get(i));
                line.push_span(format!("{i:>3} "));
                if let Some(value) = percent {
                    let filled = (value * 7.0 / 100.0).ceil() as usize;
                    let color = if *value >= 85.0 {
                        Color::LightRed
                    } else if *value >= 60.0 {
                        Color::Yellow
                    } else {
                        Color::LightGreen
                    };
                    line.push_span(ratatui::text::Span::styled("|".repeat(filled), color));
                    line.push_span(ratatui::text::Span::styled(
                        "·".repeat(7usize.saturating_sub(filled)),
                        Color::DarkGray,
                    ));
                    line.push_span(format!(" {value:5.1}%   "));
                } else {
                    line.push_span("-------    N/A   ");
                }
            }
            lines.push(line);
        }
        frame.render_widget(Paragraph::new(lines), area);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn renders_app_cpu_and_network() {
        let mut focus = Focus::new("test".into());
        focus.cores = 2;
        focus.count = 1;
        focus.reading = Some(Reading {
            cores: vec![25.0, 100.0],
            incoming: 12000.0,
            outgoing: 500.0,
        });
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 12)).unwrap();
        terminal.draw(|f| focus.draw(f, f.area())).unwrap();
        let screen = terminal.backend().to_string();
        assert!(screen.contains("12.0KB/s"));
        assert!(screen.contains("500B/s"));
        assert!(screen.contains("||||||| 100.0%"));
        assert!(screen.contains("25.0%"));
    }
}
