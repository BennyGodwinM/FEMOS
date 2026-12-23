//! Process and machine memory.

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    /// (working set, peak working set) in bytes.
    pub fn working_set() -> Option<(usize, usize)> {
        // SAFETY: the structure is plain data and its size is passed with it.
        unsafe {
            let mut c: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
            c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            (GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) != 0)
                .then_some((c.WorkingSetSize, c.PeakWorkingSetSize))
        }
    }

    /// (total, available) physical memory in bytes.
    pub fn physical() -> Option<(u64, u64)> {
        // SAFETY: as above.
        unsafe {
            let mut s: MEMORYSTATUSEX = std::mem::zeroed();
            s.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            (GlobalMemoryStatusEx(&mut s) != 0).then_some((s.ullTotalPhys, s.ullAvailPhys))
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn working_set() -> Option<(usize, usize)> {
        None
    }
    pub fn physical() -> Option<(u64, u64)> {
        None
    }
}

pub use imp::{physical, working_set};
