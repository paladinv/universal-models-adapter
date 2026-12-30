pub(super) struct Monitor {
    pid: u32,
    pub peak_footprint: Option<u64>,
    pub peak_vram: Option<u64>,
    #[cfg(windows)]
    counters: Option<windows_memory::GpuCounters>,
}

impl Monitor {
    pub fn new(pid: u32, gpu: bool) -> Self {
        #[cfg(not(windows))]
        let _ = gpu;
        Self {
            pid,
            peak_footprint: None,
            peak_vram: None,
            #[cfg(windows)]
            counters: gpu.then(windows_memory::GpuCounters::open).flatten(),
        }
    }

    pub fn sample(&mut self) {
        #[cfg(target_os = "macos")]
        {
            let mut usage: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
            let result = unsafe {
                libc::proc_pid_rusage(
                    self.pid as i32,
                    libc::RUSAGE_INFO_V4,
                    (&mut usage as *mut libc::rusage_info_v4).cast(),
                )
            };
            if result == 0 {
                let bytes = usage
                    .ri_lifetime_max_phys_footprint
                    .max(usage.ri_phys_footprint);
                if bytes > 0 {
                    self.peak_footprint = Some(self.peak_footprint.unwrap_or(0).max(bytes));
                }
            }
        }
        #[cfg(windows)]
        if let Some(bytes) = self
            .counters
            .as_ref()
            .and_then(|counters| counters.sample(self.pid))
        {
            self.peak_vram = Some(self.peak_vram.unwrap_or(0).max(bytes));
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        let _ = self.pid;
    }
}

#[cfg(windows)]
pub(super) use windows_memory::peak_working_set;

#[cfg(windows)]
mod windows_memory {
    use std::{os::windows::io::AsRawHandle, process::Child};
    use windows::{
        core::{w, PCWSTR},
        Win32::{
            Foundation::HANDLE,
            System::{
                Performance::*,
                ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            },
        },
    };

    pub fn peak_working_set(child: &Child) -> Option<u64> {
        let mut usage = PROCESS_MEMORY_COUNTERS::default();
        let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        usage.cb = size;
        unsafe { GetProcessMemoryInfo(HANDLE(child.as_raw_handle()), &mut usage, size) }
            .ok()
            .map(|_| usage.PeakWorkingSetSize as u64)
    }

    pub struct GpuCounters {
        query: PDH_HQUERY,
        counter: PDH_HCOUNTER,
    }

    impl GpuCounters {
        pub fn open() -> Option<Self> {
            let mut query = PDH_HQUERY::default();
            if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) } != 0 {
                return None;
            }
            let mut counters = Self {
                query,
                counter: PDH_HCOUNTER::default(),
            };
            if unsafe {
                PdhAddEnglishCounterW(
                    query,
                    w!(r"\GPU Process Memory(*)\Dedicated Usage"),
                    0,
                    &mut counters.counter,
                )
            } != 0
            {
                return None;
            }
            Some(counters)
        }

        pub fn sample(&self, pid: u32) -> Option<u64> {
            if unsafe { PdhCollectQueryData(self.query) } != 0 {
                return None;
            }
            let mut size = 0;
            let mut count = 0;
            if unsafe {
                PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_LARGE,
                    &mut size,
                    &mut count,
                    None,
                )
            } != PDH_MORE_DATA
                || size == 0
            {
                return None;
            }
            let mut storage = vec![0u64; (size as usize).div_ceil(std::mem::size_of::<u64>())];
            let pointer = storage.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if unsafe {
                PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_LARGE,
                    &mut size,
                    &mut count,
                    Some(pointer),
                )
            } != 0
            {
                return None;
            }
            let prefix = format!("pid_{pid}_");
            let values = unsafe { std::slice::from_raw_parts(pointer, count as usize) };
            let mut bytes = None;
            for item in values {
                if !matches!(
                    item.FmtValue.CStatus,
                    PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA
                ) {
                    continue;
                }
                if unsafe { item.szName.to_string() }.is_ok_and(|name| name.starts_with(&prefix)) {
                    let value = unsafe { item.FmtValue.Anonymous.largeValue };
                    if value >= 0 {
                        bytes = Some(bytes.unwrap_or(0u64).saturating_add(value as u64));
                    }
                }
            }
            bytes
        }
    }

    impl Drop for GpuCounters {
        fn drop(&mut self) {
            unsafe { PdhCloseQuery(self.query) };
        }
    }
}
