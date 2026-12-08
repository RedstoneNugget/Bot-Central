//! Performance display: CPU and memory of the app and the device.

use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

pub struct Perf {
    sys: Option<System>,
    pid: Option<Pid>,
    last: Instant,
    cores: usize,
    /// App: CPU in % of the whole device, RAM in bytes
    pub app_cpu: f32,
    pub app_mem: u64,
    /// Device: CPU in %, RAM used/total in bytes
    pub sys_cpu: f32,
    pub sys_mem_used: u64,
    pub sys_mem_total: u64,
}

impl Perf {
    pub fn new() -> Self {
        // Measuring is display only: if it fails, the display stays empty.
        let mut sys = System::new().ok();
        if let Some(s) = sys.as_mut() {
            s.refresh_cpu_usage();
            s.refresh_memory();
        }
        let cores = sys.as_ref().map(|s| s.cpus().len()).unwrap_or(1).max(1);
        Self {
            sys,
            pid: sysinfo::get_current_pid().ok(),
            last: Instant::now() - Duration::from_secs(5),
            cores,
            app_cpu: 0.0,
            app_mem: 0,
            sys_cpu: 0.0,
            sys_mem_used: 0,
            sys_mem_total: 0,
        }
    }

    /// Measure at most once per second.
    pub fn update(&mut self) {
        if self.last.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.last = Instant::now();
        let Some(sys) = self.sys.as_mut() else { return };
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        self.sys_cpu = sys.global_cpu_usage();
        self.sys_mem_used = sys.used_memory();
        self.sys_mem_total = sys.total_memory();
        if let Some(pid) = self.pid {
            sys.refresh_processes_specifics(
                ProcessesToUpdate::Some(&[pid]),
                true,
                ProcessRefreshKind::nothing().with_cpu().with_memory(),
            );
            if let Some(p) = sys.process(pid) {
                // sysinfo counts per core (up to 100 % × cores) – convert to whole device
                self.app_cpu = p.cpu_usage() / self.cores as f32;
                self.app_mem = p.memory();
            }
        }
    }
}

pub fn mb(bytes: u64) -> String {
    let mb = bytes as f64 / 1024.0 / 1024.0;
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{mb:.0} MB")
    }
}
