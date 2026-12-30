use std::collections::HashMap;
use windows::{
    Win32::System::Performance::*,
    core::{PCWSTR, w},
};

#[derive(Default)]
pub struct Activity {
    received: Option<isize>,
    sent: Option<isize>,
    bandwidth: Option<isize>,
    pub network: Option<Network>,
    query: isize,
    idle: Option<isize>,
    engines: Option<isize>,
    pub disk: Option<f64>,
    pub gpu: Option<f64>,
}

#[derive(Default, Debug, Clone, Copy)]
pub struct Network {
    pub down: f64,
    pub up: Option<f64>,
    link_bps: f64,
}

impl Network {
    pub fn percent(&self) -> f64 {
        // Compare the busier direction to the adapter link rate in bits per second.
        (self.down.max(self.up.unwrap_or_default()) * 800.0 / self.link_bps).clamp(0.0, 100.0)
    }
}

impl Activity {
    pub fn new() -> Self {
        let mut query = 0;
        // The query owns all counters until Drop closes it.
        if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) } != 0 {
            return Self::default();
        }
        let add = |path: PCWSTR| {
            let mut handle = 0;
            (unsafe { PdhAddEnglishCounterW(query, path, 0, &mut handle) } == 0).then_some(handle)
        };
        Self {
            query,
            received: add(w!(r"\Network Interface(*)\Bytes Received/sec")),
            sent: add(w!(r"\Network Interface(*)\Bytes Sent/sec")),
            bandwidth: add(w!(r"\Network Interface(*)\Current Bandwidth")),
            idle: add(w!(r"\PhysicalDisk(*)\% Idle Time")),
            engines: add(w!(r"\GPU Engine(*)\Utilization Percentage")),
            ..Self::default()
        }
    }

    pub fn refresh(&mut self, group: Option<&std::collections::HashSet<u32>>) {
        self.network = None;
        self.disk = None;
        self.gpu = None;
        if self.query == 0 || unsafe { PdhCollectQueryData(self.query) } != 0 {
            return;
        }
        let mut adapters = HashMap::<String, Network>::new();
        visit(self.received, |name, rate| {
            adapters.entry(name.to_owned()).or_default().down = rate;
        });
        visit(self.sent, |name, rate| {
            if let Some(adapter) = adapters.get_mut(name) {
                adapter.up = Some(rate);
            }
        });
        visit(self.bandwidth, |name, speed| {
            if let Some(adapter) = adapters.get_mut(name) {
                adapter.link_bps = speed;
            }
        });
        self.network = adapters
            .into_values()
            .filter(|a| a.up.is_some() && a.link_bps > 0.0)
            .max_by(|a, b| a.percent().total_cmp(&b.percent()));

        let mut disks = 0;
        let mut active = 0.0;
        visit(self.idle, |name, idle| {
            if !name.eq_ignore_ascii_case("_Total") {
                active += (100.0 - idle).clamp(0.0, 100.0);
                disks += 1;
            }
        });
        if disks > 0 {
            self.disk = Some(active / disks as f64);
        }
        // Combine processes on the same adapter and engine before choosing the busiest.
        let mut totals = HashMap::new();
        visit(self.engines, |name, usage| {
            if let Some((process, engine)) = name.split_once("_luid_") {
                if let Some(pids) = group
                    && !process
                        .strip_prefix("pid_")
                        .and_then(|id| id.parse().ok())
                        .is_some_and(|id: u32| pids.contains(&id))
                {
                    return;
                }
                *totals.entry(engine.to_owned()).or_insert(0.0) += usage;
            }
        });
        self.gpu = totals
            .into_values()
            .reduce(f64::max)
            .map(|v| v.clamp(0.0, 100.0));
    }
}

impl Drop for Activity {
    fn drop(&mut self) {
        if self.query != 0 {
            unsafe {
                PdhCloseQuery(self.query);
            }
        }
    }
}

fn visit(counter: Option<isize>, mut sample: impl FnMut(&str, f64)) {
    let Some(handle) = counter else { return };
    let mut bytes = 0;
    let mut count = 0;
    // PDH writes aligned records and their UTF-16 names into one caller-owned buffer.
    unsafe {
        if PdhGetFormattedCounterArrayW(handle, PDH_FMT_DOUBLE, &mut bytes, &mut count, None)
            != PDH_MORE_DATA
        {
            return;
        }
        let capacity = (bytes as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>());
        let mut items = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); capacity];
        if PdhGetFormattedCounterArrayW(
            handle,
            PDH_FMT_DOUBLE,
            &mut bytes,
            &mut count,
            Some(items.as_mut_ptr()),
        ) != 0
        {
            return;
        }
        for item in items.iter().take(count as usize) {
            if item.FmtValue.CStatus > 1 || item.szName.is_null() {
                continue;
            }
            let value = item.FmtValue.Anonymous.doubleValue;
            if value.is_finite()
                && let Ok(name) = item.szName.to_string()
            {
                sample(&name, value);
            }
        }
    }
}
