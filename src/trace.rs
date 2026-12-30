use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
    thread,
    time::Instant,
};
use windows::{
    Win32::{
        Foundation::CloseHandle,
        System::Diagnostics::{Etw::*, ToolHelp::*},
    },
    core::{GUID, PCWSTR, PWSTR},
};

#[derive(Default)]
struct Core {
    running: u32,
    since: i64,
    ticks: i64,
}

#[derive(Default)]
struct Counters {
    pids: HashSet<u32>,
    threads: HashSet<u32>,
    cores: Vec<Core>,
    incoming: u64,
    outgoing: u64,
    last: i64,
    baseline: i64,
}

impl Counters {
    fn switch(&mut self, index: usize, now: i64, next: u32, previous: u32) {
        let Some(core) = self.cores.get_mut(index) else {
            return;
        };
        if core.running == previous && self.threads.contains(&previous) {
            core.ticks += (now - core.since).max(0);
        }
        core.running = next;
        core.since = now;
        self.last = self.last.max(now);
    }

    fn sample(&mut self) -> Option<Reading> {
        let elapsed = self.last - self.baseline;
        let ready = self.baseline != 0 && elapsed > 0;
        self.baseline = self.last;
        let cores = self
            .cores
            .iter_mut()
            .map(|core| {
                if self.threads.contains(&core.running) {
                    core.ticks += (self.last - core.since).max(0);
                }
                core.since = self.last;
                let ticks = std::mem::take(&mut core.ticks);
                (100.0 * ticks as f64 / elapsed.max(1) as f64).clamp(0.0, 100.0)
            })
            .collect();
        // ProcessTrace converts timestamps to 100 ns units.
        let seconds = elapsed.max(1) as f64 / 10_000_000.0;
        let incoming = std::mem::take(&mut self.incoming) as f64 / seconds;
        let outgoing = std::mem::take(&mut self.outgoing) as f64 / seconds;
        ready.then_some(Reading {
            cores,
            incoming,
            outgoing,
        })
    }

    fn network(&mut self, opcode: u8, pid: u32, size: u32) {
        if self.pids.contains(&pid) {
            match opcode {
                10 | 26 => self.outgoing += u64::from(size),
                11 | 27 => self.incoming += u64::from(size),
                _ => {}
            }
        }
    }
}

pub struct Reading {
    pub cores: Vec<f64>,
    pub incoming: f64,
    pub outgoing: f64,
}

// ETW passes the context registered at OpenTrace until ProcessTrace returns.
unsafe extern "system" fn record(ptr: *mut EVENT_RECORD) {
    let record = unsafe { &*ptr };
    if record.UserDataLength < 8 || record.UserData.is_null() {
        return;
    }
    let header = &record.EventHeader;
    let opcode = header.EventDescriptor.Opcode;
    let provider = header.ProviderId;
    if provider != ThreadGuid && provider != TcpIpGuid && provider != UdpIpGuid {
        return;
    }
    let words = record.UserData.cast::<u32>();
    let (first, second) = unsafe { (words.read_unaligned(), words.add(1).read_unaligned()) };
    let state = unsafe { &*record.UserContext.cast::<Mutex<Counters>>() };
    let Ok(mut counters) = state.lock() else {
        return;
    };
    if provider == ThreadGuid {
        match opcode {
            36 => {
                let cpu = unsafe {
                    if u32::from(header.Flags) & EVENT_HEADER_FLAG_PROCESSOR_INDEX != 0 {
                        record.BufferContext.Anonymous.ProcessorIndex as usize
                    } else {
                        record.BufferContext.Anonymous.Anonymous.ProcessorNumber as usize
                    }
                };
                counters.switch(cpu, header.TimeStamp, first, second);
            }
            1 | 3 if counters.pids.contains(&first) => {
                counters.threads.insert(second);
            }
            1 | 2 | 4 => {
                counters.threads.remove(&second);
            }
            _ => {}
        }
    } else {
        counters.network(opcode, first, second);
    }
}

#[repr(C)]
struct Properties {
    props: EVENT_TRACE_PROPERTIES,
    name: [u16; 128],
}

pub struct Trace {
    session: CONTROLTRACE_HANDLE,
    properties: Box<Properties>,
    state: Arc<Mutex<Counters>>,
    worker: Option<thread::JoinHandle<()>>,
    started: Instant,
}

impl Trace {
    pub fn start(count: usize, pids: HashSet<u32>) -> Result<Self, u32> {
        let mut name: Vec<_> = format!("wintop-{}\0", std::process::id())
            .encode_utf16()
            .collect();
        let mut properties = Box::new(Properties {
            props: Default::default(),
            name: [0; 128],
        });
        let props = &mut properties.props;
        props.Wnode.BufferSize = size_of::<Properties>() as u32;
        props.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        props.Wnode.ClientContext = 1;
        props.Wnode.Guid = GUID::from_u128(
            0xb3120fb1_7f1a_4f31_915b_f29100000000 | u128::from(std::process::id()),
        );
        props.LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
        props.LogFileMode = EVENT_TRACE_REAL_TIME_MODE | EVENT_TRACE_SYSTEM_LOGGER_MODE;
        props.EnableFlags =
            EVENT_TRACE_FLAG_CSWITCH | EVENT_TRACE_FLAG_THREAD | EVENT_TRACE_FLAG_NETWORK_TCPIP;
        props.FlushTimer = 1;
        let mut session = CONTROLTRACE_HANDLE::default();
        let status = unsafe { StartTraceW(&mut session, PCWSTR(name.as_ptr()), props) };
        if status.0 != 0 {
            return Err(status.0);
        }
        let mut trace = Self {
            session,
            properties,
            state: Arc::new(Mutex::new(Counters {
                cores: (0..count).map(|_| Core::default()).collect(),
                ..Default::default()
            })),
            worker: None,
            started: Instant::now(),
        };
        trace.update(pids)?;
        let state = trace.state.clone();
        let mut log = EVENT_TRACE_LOGFILEW {
            LoggerName: PWSTR(name.as_mut_ptr()),
            ..Default::default()
        };
        log.Anonymous1.ProcessTraceMode =
            PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
        log.Anonymous2.EventRecordCallback = Some(record);
        log.Context = Arc::as_ptr(&state).cast_mut().cast();
        let handle = unsafe { OpenTraceW(&mut log) };
        if handle.Value == u64::MAX {
            return Err(unsafe { windows::Win32::Foundation::GetLastError() }.0);
        }
        trace.worker = Some(thread::spawn(move || {
            unsafe {
                let _ = ProcessTrace(&[handle], None, None);
                let _ = CloseTrace(handle);
            }
            drop((state, name));
        }));
        Ok(trace)
    }

    pub fn update(&self, pids: HashSet<u32>) -> Result<Option<Reading>, u32> {
        if self.worker.as_ref().is_some_and(|w| w.is_finished()) {
            return Err(6);
        }
        let mut state = self.state.lock().map_err(|_| 6u32)?;
        if state.pids != pids {
            let mut threads = HashSet::new();
            // Seed already-running threads. Subsequent thread events keep this set current.
            unsafe {
                let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0)
                    .map_err(|e| e.code().0 as u32)?;
                let mut entry = THREADENTRY32 {
                    dwSize: size_of::<THREADENTRY32>() as u32,
                    ..Default::default()
                };
                let mut result = Thread32First(snapshot, &mut entry);
                while result.is_ok() {
                    if pids.contains(&entry.th32OwnerProcessID) {
                        threads.insert(entry.th32ThreadID);
                    }
                    result = Thread32Next(snapshot, &mut entry);
                }
                let _ = CloseHandle(snapshot);
            }
            state.pids = pids;
            state.threads = threads;
        }
        let sample = state.sample();
        if state.last == 0 && self.started.elapsed().as_secs() > 5 {
            return Err(1460);
        }
        Ok(sample)
    }
}

impl Drop for Trace {
    fn drop(&mut self) {
        let status = unsafe {
            ControlTraceW(
                self.session,
                PCWSTR::null(),
                &mut self.properties.props,
                EVENT_TRACE_CONTROL_STOP,
            )
        };
        if status.0 == 0
            && let Some(worker) = self.worker.take()
        {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accounts_for_migration_and_filters_network_events() {
        let mut c = Counters {
            cores: vec![Core::default(), Core::default()],
            ..Default::default()
        };
        c.threads.insert(7);
        c.pids.insert(42);
        c.switch(0, 10_000_000, 7, 0);
        assert!(c.sample().is_none());
        c.switch(0, 12_500_000, 0, 7);
        c.switch(1, 15_000_000, 7, 0);
        c.switch(1, 20_000_000, 0, 7);
        c.network(10, 42, 100);
        c.network(27, 42, 200);
        c.network(11, 99, 999);
        let r = c.sample().unwrap();
        assert_eq!(r.cores, [25.0, 50.0]);
        assert_eq!((r.incoming, r.outgoing), (200.0, 100.0));
    }
}
