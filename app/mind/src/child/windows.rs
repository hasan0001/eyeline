use super::Ends;
use std::collections::{HashMap, HashSet};
use std::io;
use std::mem::{size_of, zeroed};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command};
use std::ptr::null;
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
    TerminateProcess,
};

pub(super) fn prepare(command: &mut Command) {
    command.creation_flags(CREATE_NO_WINDOW);
}

struct Owned(HANDLE);

// A handle may be used from every thread.
unsafe impl Send for Owned {}

impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

/// What holds a program to Eyeline. Windows ends the program when the job closes, which happens however Eyeline ends. What
/// the program starts is not in the job: among that are the apps that `eyeline` opens for the person.
pub(super) struct Leash {
    program: u32,
    ends: Ends,
    _job: Owned,
}

impl Leash {
    pub fn on(program: &Child, ends: Ends) -> io::Result<Leash> {
        unsafe {
            let job = CreateJobObjectW(null(), null());
            if job.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = Owned(job);
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
            limits.BasicLimitInformation.LimitFlags =
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;
            let size = size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
            let set =
                SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size);
            if set == 0 || AssignProcessToJobObject(job.0, program.as_raw_handle()) == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Leash { program: program.id(), ends, _job: job })
        }
    }

    /// Ends the program and what it has started, but for `eyeline` and the apps that it has opened for the person, or only the
    /// parts of the program itself: some of them come as a program of node's that starts the real one.
    pub fn pull(self) {
        let all = programs();
        let mut found = HashSet::from([self.program]);
        let mut open = vec![self.program];
        while let Some(above) = open.pop() {
            for (id, one) in &all {
                let goes = !one.is_eyeline && (self.ends == Ends::All || one.is_ai);
                let is_below = one.above == above && goes && !found.contains(id);
                // Windows gives numbers out again. What is older than the one above it was not started by it.
                if is_below && age(*id) >= age(above) {
                    found.insert(*id);
                    open.push(*id);
                }
            }
        }
        for id in found {
            unsafe {
                let program = OpenProcess(PROCESS_TERMINATE, 0, id);
                if !program.is_null() {
                    TerminateProcess(program, 1);
                    CloseHandle(program);
                }
            }
        }
    }

    /// The program has ended by itself.
    pub fn let_go(self) {}
}

struct Program {
    above: u32,
    is_eyeline: bool,
    is_ai: bool,
}

fn programs() -> HashMap<u32, Program> {
    let mut all = HashMap::new();
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return all;
        }
        let list = Owned(list);
        let mut entry: PROCESSENTRY32W = zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut there = Process32FirstW(list.0, &mut entry);
        while there != 0 {
            let name = String::from_utf16_lossy(&entry.szExeFile).to_lowercase();
            let program = Program {
                above: entry.th32ParentProcessID,
                is_eyeline: name.starts_with("eyeline"),
                is_ai: ["claude", "codex", "gemini", "agy", "antigravity", "node"]
                    .iter()
                    .any(|ai| name.starts_with(ai)),
            };
            all.insert(entry.th32ProcessID, program);
            there = Process32NextW(list.0, &mut entry);
        }
    }
    all
}

/// When a program was started. 0 when Windows does not say.
fn age(id: u32) -> u64 {
    unsafe {
        let program = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if program.is_null() {
            return 0;
        }
        let program = Owned(program);
        let mut times: [FILETIME; 4] = zeroed();
        let [began, ended, kernel, user] = &mut times;
        if GetProcessTimes(program.0, began, ended, kernel, user) == 0 {
            return 0;
        }
        u64::from(began.dwHighDateTime) << 32 | u64::from(began.dwLowDateTime)
    }
}
