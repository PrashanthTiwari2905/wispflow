//! CPU, memory and per-process usage straight from the Mach kernel and libproc.
//! No polling thread: callers sample on demand and we compute deltas here.

use std::ffi::c_void;
use std::mem::size_of;
use std::time::Instant;

type KernReturn = i32;
type MachPort = u32;

const HOST_CPU_LOAD_INFO: i32 = 3;
const HOST_VM_INFO64: i32 = 4;
const RUSAGE_INFO_V2: i32 = 2;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct MachTimebase {
    numer: u32,
    denom: u32,
}

/// `struct vm_statistics64` from <mach/vm_statistics.h>.
#[repr(C, align(8))]
#[derive(Default)]
struct VmStatistics64 {
    free_count: u32,
    active_count: u32,
    inactive_count: u32,
    wire_count: u32,
    zero_fill_count: u64,
    reactivations: u64,
    pageins: u64,
    pageouts: u64,
    faults: u64,
    cow_faults: u64,
    lookups: u64,
    hits: u64,
    purges: u64,
    purgeable_count: u32,
    speculative_count: u32,
    decompressions: u64,
    compressions: u64,
    swapins: u64,
    swapouts: u64,
    compressor_page_count: u32,
    throttled_count: u32,
    external_page_count: u32,
    internal_page_count: u32,
    total_uncompressed_pages_in_compressor: u64,
}

/// `struct rusage_info_v2` from <sys/resource.h>.
#[repr(C)]
#[derive(Default)]
struct RusageInfoV2 {
    uuid: [u8; 16],
    user_time: u64,
    system_time: u64,
    pkg_idle_wkups: u64,
    interrupt_wkups: u64,
    pageins: u64,
    wired_size: u64,
    resident_size: u64,
    phys_footprint: u64,
    proc_start_abstime: u64,
    proc_exit_abstime: u64,
    child_user_time: u64,
    child_system_time: u64,
    child_pkg_idle_wkups: u64,
    child_interrupt_wkups: u64,
    child_pageins: u64,
    child_elapsed_abstime: u64,
    diskio_bytesread: u64,
    diskio_byteswritten: u64,
}

/// `struct xsw_usage` (sysctl vm.swapusage).
#[repr(C)]
#[derive(Default)]
struct XswUsage {
    total: u64,
    avail: u64,
    used: u64,
    pagesize: u32,
    encrypted: bool,
}

extern "C" {
    fn mach_host_self() -> MachPort;
    fn host_statistics(host: MachPort, flavor: i32, info: *mut i32, count: *mut u32) -> KernReturn;
    fn host_statistics64(host: MachPort, flavor: i32, info: *mut i32, count: *mut u32) -> KernReturn;
    fn mach_timebase_info(info: *mut MachTimebase) -> KernReturn;
    fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut c_void) -> i32;
}

fn sysctl_u64(name: &str) -> Option<u64> {
    let cname = std::ffi::CString::new(name).ok()?;
    let mut v: u64 = 0;
    let mut len = size_of::<u64>();
    // SAFETY: buffer sized for u64 (sysctl may write fewer bytes for 32-bit values).
    let rc = unsafe { libc::sysctlbyname(cname.as_ptr(), &mut v as *mut u64 as *mut c_void, &mut len, std::ptr::null_mut(), 0) };
    (rc == 0).then_some(v)
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemSample {
    pub logical_cpus: u32,
    pub physical_cpus: u32,
    /// Whole machine, 0–100. None on the first sample (needs a delta).
    pub system_cpu_percent: Option<f32>,
    /// This process, Activity Monitor style: 100 = one full core.
    pub process_cpu_percent: Option<f32>,
    pub mem_total_bytes: u64,
    /// App + wired + compressed, matching Activity Monitor's "Memory Used".
    pub mem_used_bytes: u64,
    pub mem_compressed_bytes: u64,
    pub swap_used_bytes: u64,
    /// This process's physical footprint (Activity Monitor's "Memory" column).
    pub process_footprint_bytes: u64,
    pub process_resident_bytes: u64,
}

pub struct Sampler {
    host: MachPort,
    timebase: MachTimebase,
    page_size: u64,
    prev_cpu_ticks: Option<[u32; 4]>,
    prev_proc: Option<(u64, Instant)>,
}

impl Default for Sampler {
    fn default() -> Self {
        let mut timebase = MachTimebase::default();
        // SAFETY: plain out-parameter calls.
        unsafe { mach_timebase_info(&mut timebase) };
        if timebase.denom == 0 {
            timebase = MachTimebase { numer: 1, denom: 1 };
        }
        Self {
            host: unsafe { mach_host_self() },
            timebase,
            page_size: unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(4096) as u64,
            prev_cpu_ticks: None,
            prev_proc: None,
        }
    }
}

impl Sampler {
    pub fn sample(&mut self) -> SystemSample {
        let logical_cpus = sysctl_u64("hw.logicalcpu").unwrap_or(1) as u32;
        let physical_cpus = sysctl_u64("hw.physicalcpu").unwrap_or(1) as u32;

        // --- whole-machine CPU (tick deltas) ---
        let mut ticks = [0u32; 4]; // user, system, idle, nice
        let mut count = 4u32;
        let ok = unsafe { host_statistics(self.host, HOST_CPU_LOAD_INFO, ticks.as_mut_ptr() as *mut i32, &mut count) } == 0;
        let system_cpu_percent = match (ok, self.prev_cpu_ticks) {
            (true, Some(prev)) => {
                let d: Vec<u64> = (0..4).map(|i| ticks[i].wrapping_sub(prev[i]) as u64).collect();
                let total = d.iter().sum::<u64>();
                (total > 0).then(|| ((d[0] + d[1] + d[3]) as f32 / total as f32) * 100.0)
            }
            _ => None,
        };
        if ok {
            self.prev_cpu_ticks = Some(ticks);
        }

        // --- memory ---
        let mut vm = VmStatistics64::default();
        let mut count = (size_of::<VmStatistics64>() / size_of::<i32>()) as u32;
        let vm_ok = unsafe { host_statistics64(self.host, HOST_VM_INFO64, &mut vm as *mut _ as *mut i32, &mut count) } == 0;
        let pages = |n: u32| n as u64 * self.page_size;
        let (mem_used_bytes, mem_compressed_bytes) = if vm_ok {
            let app = pages(vm.internal_page_count.saturating_sub(vm.purgeable_count));
            let wired = pages(vm.wire_count);
            let compressed = pages(vm.compressor_page_count);
            (app + wired + compressed, compressed)
        } else {
            (0, 0)
        };
        let mut swap = XswUsage::default();
        let mut len = size_of::<XswUsage>();
        let swap_name = std::ffi::CString::new("vm.swapusage").unwrap();
        unsafe {
            libc::sysctlbyname(swap_name.as_ptr(), &mut swap as *mut _ as *mut c_void, &mut len, std::ptr::null_mut(), 0)
        };

        // --- this process ---
        let mut ru = RusageInfoV2::default();
        let pid = unsafe { libc::getpid() };
        let ru_ok = unsafe { proc_pid_rusage(pid, RUSAGE_INFO_V2, &mut ru as *mut _ as *mut c_void) } == 0;
        let cpu_ns = (ru.user_time + ru.system_time) * self.timebase.numer as u64 / self.timebase.denom as u64;
        let now = Instant::now();
        let process_cpu_percent = match (ru_ok, self.prev_proc) {
            (true, Some((prev_ns, prev_t))) => {
                let wall = now.duration_since(prev_t).as_nanos() as f64;
                (wall > 0.0).then(|| (cpu_ns.saturating_sub(prev_ns) as f64 / wall * 100.0) as f32)
            }
            _ => None,
        };
        if ru_ok {
            self.prev_proc = Some((cpu_ns, now));
        }

        SystemSample {
            logical_cpus,
            physical_cpus,
            system_cpu_percent,
            process_cpu_percent,
            mem_total_bytes: sysctl_u64("hw.memsize").unwrap_or(0),
            mem_used_bytes,
            mem_compressed_bytes,
            swap_used_bytes: swap.used,
            process_footprint_bytes: ru.phys_footprint,
            process_resident_bytes: ru.resident_size,
        }
    }
}
