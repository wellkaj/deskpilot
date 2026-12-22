//! System metrics collection built on `sysinfo`.
//!
//! The collector is a plain struct: the host app drives it on its own thread
//! (keeping the sampling off the async runtime) and serialises the returned
//! [`MetricsSnapshot`] to the UI.

use serde::{Deserialize, Serialize};
use sysinfo::{Disks, MemoryRefreshKind, Networks, System};

/// One sample of system-wide metrics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricsSnapshot {
    /// Unix timestamp in milliseconds.
    pub ts: u64,
    pub cpu: CpuMetrics,
    pub mem: MemMetrics,
    pub disks: Vec<DiskMetrics>,
    pub net: NetMetrics,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CpuMetrics {
    /// Overall usage in percent (0-100).
    pub total: f32,
    /// Per-logical-core usage in percent, same order as `cpus()`.
    pub per_core: Vec<f32>,
    pub brand: String,
    pub cores: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemMetrics {
    pub used: u64,
    pub total: u64,
    pub swap_used: u64,
    pub swap_total: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskMetrics {
    pub name: String,
    pub mount: String,
    pub fs: String,
    pub used: u64,
    pub total: u64,
    pub removable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetMetrics {
    /// Bytes per second received across all interfaces.
    pub rx_rate: u64,
    /// Bytes per second transmitted across all interfaces.
    pub tx_rate: u64,
    pub rx_total: u64,
    pub tx_total: u64,
}

/// Static machine information, read once at startup.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemInfo {
    pub hostname: String,
    pub os_name: String,
    pub os_version: String,
    pub kernel: String,
    pub cpu_brand: String,
    pub logical_cores: usize,
    pub total_memory: u64,
}

impl SystemInfo {
    pub fn collect() -> Self {
        let mut sys = System::new().expect("failed to initialise sysinfo");
        sys.refresh_cpu_list(sysinfo::CpuRefreshKind::everything());
        sys.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
        Self {
            hostname: System::host_name().unwrap_or_default(),
            os_name: System::name().unwrap_or_default(),
            os_version: System::os_version().unwrap_or_default(),
            kernel: System::kernel_version().unwrap_or_default(),
            cpu_brand: sys
                .cpus()
                .first()
                .map(|c| c.brand().trim().to_string())
                .filter(|b| !b.is_empty())
                .unwrap_or_else(|| "Unknown CPU".into()),
            logical_cores: sys.cpus().len(),
            total_memory: sys.total_memory(),
        }
    }
}

/// Stateful collector. Call [`Collector::sample`] periodically.
///
/// `sysinfo` reports CPU usage and network throughput as deltas between two
/// refreshes, so the first sample after construction is used only to prime the
/// counters and is not representative.
pub struct Collector {
    sys: System,
    disks: Disks,
    networks: Networks,
    started: std::time::Instant,
    last_net_refresh: Option<std::time::Instant>,
}

impl Collector {
    pub fn new() -> Self {
        let mut sys = System::new().expect("failed to initialise sysinfo");
        // Populate the CPU list, then prime the counters so the next refresh
        // yields a real delta.
        sys.refresh_cpu_list(sysinfo::CpuRefreshKind::everything());
        sys.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram().with_swap());
        Self {
            sys,
            disks: Disks::new_with_refreshed_list().expect("failed to list disks"),
            networks: Networks::new_with_refreshed_list().expect("failed to list networks"),
            started: std::time::Instant::now(),
            last_net_refresh: None,
        }
    }

    /// Refresh and return one snapshot.
    pub fn sample(&mut self) -> MetricsSnapshot {
        let now = std::time::Instant::now();

        self.sys.refresh_cpu_usage();
        self.sys
            .refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram().with_swap());
        self.disks
            .refresh_specifics(true, sysinfo::DiskRefreshKind::nothing().with_storage());

        self.networks.refresh(true);

        let (rx_rate, tx_rate, rx_total, tx_total) = self.net_rates(now);

        let cpus = self.sys.cpus();
        let per_core = cpus.iter().map(|c| c.usage()).collect::<Vec<_>>();
        let total = if cpus.is_empty() {
            0.0
        } else {
            cpus.iter().map(|c| c.usage()).sum::<f32>() / cpus.len() as f32
        };

        let disks = self
            .disks
            .iter()
            .filter(|d| d.total_space() > 0)
            .map(|d| DiskMetrics {
                name: d.name().to_string_lossy().into_owned(),
                mount: d.mount_point().to_string_lossy().into_owned(),
                fs: d.file_system().to_string_lossy().into_owned(),
                used: d.total_space().saturating_sub(d.available_space()),
                total: d.total_space(),
                removable: d.is_removable(),
            })
            .collect();

        MetricsSnapshot {
            ts: unix_millis(),
            cpu: CpuMetrics {
                total,
                per_core,
                brand: cpus
                    .first()
                    .map(|c| c.brand().trim().to_string())
                    .unwrap_or_default(),
                cores: cpus.len(),
            },
            mem: MemMetrics {
                used: self.sys.used_memory(),
                total: self.sys.total_memory(),
                swap_used: self.sys.used_swap(),
                swap_total: self.sys.total_swap(),
            },
            disks,
            net: NetMetrics {
                rx_rate,
                tx_rate,
                rx_total,
                tx_total,
            },
        }
    }

    /// Aggregate per-interface deltas into rates (bytes/sec).
    fn net_rates(&mut self, now: std::time::Instant) -> (u64, u64, u64, u64) {
        // `received()` / `transmitted()` return bytes since the previous
        // refresh, which is exactly what we need for a rate.
        let mut rx = 0u64;
        let mut tx = 0u64;
        let mut rx_total = 0u64;
        let mut tx_total = 0u64;
        for (_, data) in self.networks.iter() {
            rx += data.received();
            tx += data.transmitted();
            rx_total += data.total_received();
            tx_total += data.total_transmitted();
        }

        let elapsed = self
            .last_net_refresh
            .map(|t| now.duration_since(t).as_secs_f64().max(0.001))
            .unwrap_or_else(|| {
                // First sample: use time since collector start.
                now.duration_since(self.started).as_secs_f64().max(0.001)
            });
        self.last_net_refresh = Some(now);

        (
            (rx as f64 / elapsed) as u64,
            (tx as f64 / elapsed) as u64,
            rx_total,
            tx_total,
        )
    }
}

impl Default for Collector {
    fn default() -> Self {
        Self::new()
    }
}

fn unix_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_info_is_populated() {
        let info = SystemInfo::collect();
        assert!(!info.os_name.is_empty());
        assert!(info.logical_cores > 0);
        assert!(info.total_memory > 0);
    }

    #[test]
    fn collector_produces_sane_snapshot() {
        let mut c = Collector::new();
        std::thread::sleep(std::time::Duration::from_millis(120));
        let s = c.sample();
        assert!(s.ts > 0);
        assert!(s.mem.total > 0);
        assert!(s.mem.used <= s.mem.total);
        assert!(s.cpu.total >= 0.0 && s.cpu.total <= 100.0);
        assert_eq!(s.cpu.per_core.len(), s.cpu.cores);
    }
}
