#[cfg(any(target_os = "windows", target_os = "macos", test))]
use std::collections::{HashMap, HashSet};
#[cfg(any(target_os = "windows", target_os = "macos"))]
use std::process::Stdio;
#[cfg(any(target_os = "windows", target_os = "macos"))]
use std::time::Duration;

use serde::Serialize;
#[cfg(any(target_os = "windows", target_os = "macos"))]
use tokio::process::Command as TokioCommand;
#[cfg(target_os = "windows")]
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE};
#[cfg(target_os = "windows")]
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
#[cfg(target_os = "windows")]
use windows_sys::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    PROCESS_MEMORY_COUNTERS_EX2,
};
#[cfg(target_os = "windows")]
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
#[cfg(target_os = "windows")]
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetProcessTimes, GetSystemTimes, OpenProcess,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
};

#[cfg(any(target_os = "windows", target_os = "macos"))]
use super::build_async_command;
#[cfg(target_os = "windows")]
use super::{summarize_windows_process_kill_output, summarize_windows_process_output};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct MemoryStats {
    pub(super) process_memory_bytes: u64,
    pub(super) total_system_memory_bytes: u64,
    pub(super) available_system_memory_bytes: u64,
    pub(super) app_cpu_percent: Option<f64>,
}

#[cfg(target_os = "windows")]
/// 返回当前应用processtreepids。
pub(super) fn current_app_process_tree_pids() -> Result<Vec<u32>, String> {
    let current_pid = unsafe { GetCurrentProcessId() };
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err("创建进程快照失败".to_string());
    }

    let mut process_tree: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;

    let first_ok = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    if !first_ok {
        unsafe {
            CloseHandle(snapshot);
        }
        return Err("读取进程列表失败".to_string());
    }

    loop {
        process_tree
            .entry(entry.th32ParentProcessID)
            .or_default()
            .push(entry.th32ProcessID);

        if unsafe { Process32NextW(snapshot, &mut entry) } == 0 {
            break;
        }
    }

    unsafe {
        CloseHandle(snapshot);
    }

    let mut process_ids = Vec::new();
    let mut visited = HashSet::new();
    let mut stack = vec![current_pid];

    while let Some(pid) = stack.pop() {
        if !visited.insert(pid) {
            continue;
        }
        process_ids.push(pid);
        if let Some(children) = process_tree.get(&pid) {
            stack.extend(children.iter().copied());
        }
    }

    Ok(process_ids)
}

#[cfg(target_os = "windows")]
/// 转换 Windows FILETIME 为可用数值。
pub(super) fn filetime_to_u64(filetime: FILETIME) -> u64 {
    ((filetime.dwHighDateTime as u64) << 32) | filetime.dwLowDateTime as u64
}

#[cfg(target_os = "windows")]
/// 读取当前系统总 CPU 时间（内核态 + 用户态）。
pub(super) fn sample_windows_system_total_cpu_time() -> Result<u64, String> {
    let mut idle_time: FILETIME = unsafe { std::mem::zeroed() };
    let mut kernel_time: FILETIME = unsafe { std::mem::zeroed() };
    let mut user_time: FILETIME = unsafe { std::mem::zeroed() };
    if unsafe { GetSystemTimes(&mut idle_time, &mut kernel_time, &mut user_time) } == 0 {
        return Err("读取系统 CPU 时间失败".to_string());
    }
    Ok(filetime_to_u64(kernel_time).saturating_add(filetime_to_u64(user_time)))
}

#[cfg(target_os = "windows")]
/// 读取指定进程句柄的累计 CPU 时间（内核态 + 用户态）。
pub(super) fn process_cpu_time(process: *mut core::ffi::c_void) -> Option<u64> {
    let mut creation_time: FILETIME = unsafe { std::mem::zeroed() };
    let mut exit_time: FILETIME = unsafe { std::mem::zeroed() };
    let mut process_kernel_time: FILETIME = unsafe { std::mem::zeroed() };
    let mut process_user_time: FILETIME = unsafe { std::mem::zeroed() };
    let got_times = unsafe {
        GetProcessTimes(
            process,
            &mut creation_time,
            &mut exit_time,
            &mut process_kernel_time,
            &mut process_user_time,
        )
    } != 0;
    if got_times {
        Some(
            filetime_to_u64(process_kernel_time)
                .saturating_add(filetime_to_u64(process_user_time)),
        )
    } else {
        None
    }
}

#[cfg(target_os = "windows")]
/// 对指定 PID 列表采样各自的累计 CPU 时间。
pub(super) fn sample_windows_process_cpu_times(pids: &[u32]) -> HashMap<u32, u64> {
    let mut result = HashMap::with_capacity(pids.len());
    for &pid in pids {
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if process.is_null() {
            continue;
        }
        if let Some(cpu_time) = process_cpu_time(process) {
            result.insert(pid, cpu_time);
        }
        unsafe {
            CloseHandle(process);
        }
    }
    result
}

#[cfg(target_os = "windows")]
/// 通过 250ms 短窗口按 PID 双采样，同时获取应用进程树实时 CPU 与内存占用。
pub(super) fn collect_windows_memory_and_cpu_stats() -> Result<MemoryStats, String> {
    let current_pid = unsafe { GetCurrentProcessId() };
    let system_t1 = sample_windows_system_total_cpu_time().ok();
    let pids_t1 = current_app_process_tree_pids().unwrap_or_else(|_| vec![current_pid]);
    let cpu_t1 = sample_windows_process_cpu_times(&pids_t1);

    std::thread::sleep(Duration::from_millis(250));

    let system_t2 = sample_windows_system_total_cpu_time().ok();
    let pids_t2 = current_app_process_tree_pids().unwrap_or_else(|_| vec![current_pid]);

    let mut total_app_memory_bytes = 0_u64;
    let mut app_cpu_delta = 0_u64;

    for pid in pids_t2 {
        let mut process =
            unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, 0, pid) };
        if process.is_null() {
            process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        }
        if process.is_null() {
            continue;
        }

        if let Some(memory_bytes) = process_private_memory_bytes(process) {
            total_app_memory_bytes = total_app_memory_bytes.saturating_add(memory_bytes);
        }

        if let Some(curr_cpu_time) = process_cpu_time(process) {
            let delta = match cpu_t1.get(&pid) {
                Some(&prev_cpu_time) => curr_cpu_time.saturating_sub(prev_cpu_time),
                None => curr_cpu_time,
            };
            app_cpu_delta = app_cpu_delta.saturating_add(delta);
        }

        unsafe {
            CloseHandle(process);
        }
    }

    if total_app_memory_bytes == 0 {
        let process_handle = unsafe { GetCurrentProcess() };
        total_app_memory_bytes = process_private_memory_bytes(process_handle)
            .ok_or_else(|| "读取主进程内存失败".to_string())?;
    }

    let mut memory_status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    memory_status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut memory_status) } == 0 {
        return Err("读取系统内存失败".to_string());
    }

    let app_cpu_percent = match (system_t1, system_t2) {
        (Some(t1), Some(t2)) => {
            let system_delta = t2.saturating_sub(t1);
            if system_delta == 0 {
                None
            } else {
                Some(((app_cpu_delta as f64 / system_delta as f64) * 100.0).clamp(0.0, 100.0))
            }
        }
        _ => None,
    };

    Ok(MemoryStats {
        process_memory_bytes: total_app_memory_bytes,
        total_system_memory_bytes: memory_status.ullTotalPhys,
        available_system_memory_bytes: memory_status.ullAvailPhys,
        app_cpu_percent,
    })
}

#[cfg(target_os = "windows")]
/// 读取指定进程句柄的私有内存占用字节数。
pub(super) fn process_private_memory_bytes(process: *mut core::ffi::c_void) -> Option<u64> {
    let mut counters_ex2: PROCESS_MEMORY_COUNTERS_EX2 = unsafe { std::mem::zeroed() };
    counters_ex2.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
    if unsafe {
        K32GetProcessMemoryInfo(
            process,
            &mut counters_ex2 as *mut _ as *mut PROCESS_MEMORY_COUNTERS,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
        )
    } != 0
    {
        let private_working_set = counters_ex2.PrivateWorkingSetSize as u64;
        if private_working_set > 0 {
            return Some(private_working_set);
        }
    }

    let mut counters_ex: PROCESS_MEMORY_COUNTERS_EX = unsafe { std::mem::zeroed() };
    counters_ex.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    if unsafe {
        K32GetProcessMemoryInfo(
            process,
            &mut counters_ex as *mut _ as *mut PROCESS_MEMORY_COUNTERS,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        )
    } != 0
    {
        let private_usage = counters_ex.PrivateUsage as u64;
        if private_usage > 0 {
            return Some(private_usage);
        }
        let working_set = counters_ex.WorkingSetSize as u64;
        if working_set > 0 {
            return Some(working_set);
        }
    }

    let mut counters: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
    counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    if unsafe {
        K32GetProcessMemoryInfo(
            process,
            &mut counters,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        )
    } != 0
    {
        let working_set = counters.WorkingSetSize as u64;
        if working_set > 0 {
            return Some(working_set);
        }
    }

    None
}

#[cfg(target_os = "windows")]
/// 检查 Windows 上是否存在正在运行的 Chrome 进程。
pub(super) async fn is_chrome_process_running_windows() -> Result<bool, String> {
    let output = TokioCommand::from(build_async_command("tasklist"))
        .args(["/FI", "IMAGENAME eq chrome.exe"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|err| format!("检查 Chrome 进程失败: {err}"))?;

    if !output.status.success() {
        let stdout = summarize_windows_process_kill_output(&output.stdout);
        let stderr = summarize_windows_process_kill_output(&output.stderr);
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        return Err(if detail.is_empty() {
            "检查 Chrome 进程失败".to_string()
        } else {
            format!("检查 Chrome 进程失败: {detail}")
        });
    }

    let stdout = summarize_windows_process_output(&output.stdout).to_ascii_lowercase();
    Ok(stdout.contains("chrome.exe"))
}

#[cfg(any(target_os = "macos", test))]
/// 解析 Unix `ps -o rss=,%cpu=` 的单行输出，返回 `(rss_bytes, cpu_percent)`。
pub(super) fn parse_ps_rss_and_cpu_output(output: &str) -> (u64, Option<f64>) {
    let mut parts = output.split_whitespace();
    let rss_kb = parts
        .next()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);
    let cpu = parts
        .next()
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0);
    (rss_kb.saturating_mul(1024), cpu)
}

#[cfg(any(target_os = "macos", test))]
/// 解析 macOS `ps -axo pid=,ppid=,rss=,%cpu=` 输出，汇总目标进程及其子进程树的 RSS 与归一化 CPU%。
pub(super) fn parse_macos_process_tree_ps_output(
    output: &str,
    root_pid: u32,
    cpu_cores: u32,
) -> (u64, Option<f64>) {
    let mut children_by_parent: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut stats_by_pid: HashMap<u32, (u64, f64)> = HashMap::new();

    for line in output.lines() {
        let mut parts = line.split_whitespace();
        let Some(pid) = parts.next().and_then(|v| v.parse::<u32>().ok()) else {
            continue;
        };
        let Some(ppid) = parts.next().and_then(|v| v.parse::<u32>().ok()) else {
            continue;
        };
        let rss_kb = parts.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        let cpu = parts
            .next()
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(0.0);

        stats_by_pid.insert(pid, (rss_kb, cpu));
        if pid != ppid {
            children_by_parent.entry(ppid).or_default().push(pid);
        }
    }

    if !stats_by_pid.contains_key(&root_pid) {
        return (0, None);
    }

    let mut stack = vec![root_pid];
    let mut visited = HashSet::new();
    let mut total_rss_kb = 0u64;
    let mut total_cpu = 0.0f64;

    while let Some(pid) = stack.pop() {
        if !visited.insert(pid) {
            continue;
        }
        if let Some((rss_kb, cpu)) = stats_by_pid.get(&pid) {
            total_rss_kb = total_rss_kb.saturating_add(*rss_kb);
            total_cpu += *cpu;
        }
        if let Some(children) = children_by_parent.get(&pid) {
            stack.extend(children.iter().copied());
        }
    }

    let normalized_cpu = (total_cpu / cpu_cores.max(1) as f64).clamp(0.0, 100.0);
    (total_rss_kb.saturating_mul(1024), Some(normalized_cpu))
}

#[cfg(target_os = "macos")]
/// 在 macOS 上采集当前进程及子进程树内存、归一化 CPU 与系统内存总量。
pub(super) fn collect_macos_memory_and_cpu_stats() -> Result<MemoryStats, String> {
    let root_pid = std::process::id();
    let cpu_cores = std::process::Command::new("sysctl")
        .args(["-n", "hw.ncpu"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8_lossy(&out.stdout).trim().parse::<u32>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(1);

    let ps_output = std::process::Command::new("ps")
        .args(["-axo", "pid=,ppid=,rss=,%cpu="])
        .output()
        .map_err(|err| format!("读取 macOS 进程状态失败: {err}"))?;
    let (process_memory_bytes, app_cpu_percent) = if ps_output.status.success() {
        parse_macos_process_tree_ps_output(
            &String::from_utf8_lossy(&ps_output.stdout),
            root_pid,
            cpu_cores,
        )
    } else {
        (0, None)
    };

    let total_system_memory_bytes = std::process::Command::new("sysctl")
        .args(["-n", "hw.memsize"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8_lossy(&out.stdout).trim().parse::<u64>().ok())
        .unwrap_or(0);

    let available_system_memory_bytes = std::process::Command::new("vm_stat")
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| parse_macos_vm_stat_available_bytes(&String::from_utf8_lossy(&out.stdout)))
        .unwrap_or(0);

    Ok(MemoryStats {
        process_memory_bytes,
        total_system_memory_bytes,
        available_system_memory_bytes,
        app_cpu_percent,
    })
}

#[cfg(any(target_os = "macos", test))]
/// 解析 macOS `vm_stat` 输出估算可用内存字节数（free + inactive + speculative）。
pub(super) fn parse_macos_vm_stat_available_bytes(output: &str) -> u64 {
    let mut page_size: u64 = 16384;
    let mut available_pages: u64 = 0;
    for line in output.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Mach Virtual Memory Statistics:") {
            if let Some(size_part) = rest.split("page size of ").nth(1) {
                if let Some(num) = size_part.split_whitespace().next() {
                    if let Ok(parsed) = num.parse::<u64>() {
                        if parsed > 0 {
                            page_size = parsed;
                        }
                    }
                }
            }
            continue;
        }
        if trimmed.starts_with("Pages free:")
            || trimmed.starts_with("Pages inactive:")
            || trimmed.starts_with("Pages speculative:")
        {
            if let Some((_, val)) = trimmed.split_once(':') {
                let cleaned = val.trim().trim_end_matches('.');
                if let Ok(pages) = cleaned.parse::<u64>() {
                    available_pages = available_pages.saturating_add(pages);
                }
            }
        }
    }
    available_pages.saturating_mul(page_size)
}

#[cfg(target_os = "macos")]
/// 检查 macOS 上是否存在正在运行的 Google Chrome 进程。
pub(super) async fn is_chrome_process_running_macos() -> Result<bool, String> {
    let status = TokioCommand::from(build_async_command("pgrep"))
        .args(["-x", "Google Chrome"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .map_err(|err| format!("检查 Chrome 进程失败: {err}"))?;
    Ok(status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ps_rss_and_cpu_output_parses_kb_and_percent() {
        assert_eq!(
            parse_ps_rss_and_cpu_output("  128000   4.5\n"),
            (128000 * 1024, Some(4.5))
        );
        assert_eq!(parse_ps_rss_and_cpu_output(""), (0, None));
    }

    #[test]
    fn parse_macos_vm_stat_available_bytes_sums_free_inactive_and_speculative() {
        let sample = "\
Mach Virtual Memory Statistics: (page size of 16384 bytes)
Pages free:                               1000.
Pages active:                             5000.
Pages inactive:                           2000.
Pages speculative:                         500.
";
        assert_eq!(
            parse_macos_vm_stat_available_bytes(sample),
            (1000 + 2000 + 500) * 16384
        );
    }

    #[test]
    fn parse_macos_process_tree_ps_output_aggregates_descendants_and_normalizes_cpu() {
        let sample = "\
  100     1   50000  20.0
  101   100   30000  60.0
  102   101   20000  80.0
  999     1  900000 100.0
";
        let (rss_bytes, cpu) = parse_macos_process_tree_ps_output(sample, 100, 8);
        assert_eq!(rss_bytes, (50000 + 30000 + 20000) * 1024);
        assert_eq!(cpu, Some(20.0));

        // Clamp when raw sum / cores exceeds 100%
        let (_, clamped_cpu) = parse_macos_process_tree_ps_output(
            "100 1 1000 250.0\n",
            100,
            2,
        );
        assert_eq!(clamped_cpu, Some(100.0));

        // Missing root PID returns (0, None)
        assert_eq!(parse_macos_process_tree_ps_output(sample, 555, 4), (0, None));
    }
}
