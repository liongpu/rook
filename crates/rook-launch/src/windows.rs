//! Isolated Windows worker launch via zero-capability AppContainer + Job Object
//! (blocking filesystem read/write, networking, child processes, and UI access)
//! with explicit 3-handle stdio inheritance.
use super::PipedChild;
use std::{
    ffi::{CStr, c_void},
    io,
    os::windows::{io::AsRawHandle, process::ExitStatusExt},
    process::ExitStatus,
    ptr,
};

type Handle = *mut c_void;
type Bool = i32;

const HANDLE_FLAG_INHERIT: u32 = 0x0000_0001;
const STARTF_USESTDHANDLES: u32 = 0x0000_0100;
const CREATE_SUSPENDED: u32 = 0x0000_0004;
const CREATE_UNICODE_ENVIRONMENT: u32 = 0x0000_0400;
const EXTENDED_STARTUPINFO_PRESENT: u32 = 0x0008_0000;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const PROC_THREAD_ATTRIBUTE_HANDLE_LIST: usize = 0x0002_0002;
const PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY: usize = 0x0002_0007;
const PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES: usize = 0x0002_0009;

// Chromium-grade Windows process exploit mitigation flags for untrusted renderers.
const MITIGATION_POLICY_WORKER: u64 = 0x0000_0001 // DEP_ENABLE
    | 0x0000_0004 // SEHOP_ENABLE
    | (0x1u64 << 12) // HEAP_TERMINATE_ALWAYS_ON
    | (0x1u64 << 16) // BOTTOM_UP_ASLR_ALWAYS_ON
    | (0x1u64 << 20) // HIGH_ENTROPY_ASLR_ALWAYS_ON
    | (0x1u64 << 24) // STRICT_HANDLE_CHECKS_ALWAYS_ON
    | (0x1u64 << 32) // EXTENSION_POINT_DISABLE_ALWAYS_ON
    | (0x1u64 << 52) // IMAGE_LOAD_NO_REMOTE_ALWAYS_ON
    | (0x1u64 << 56); // IMAGE_LOAD_NO_LOW_LABEL_ALWAYS_ON

const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: i32 = 9;
const JOB_OBJECT_BASIC_UI_RESTRICTIONS_CLASS: i32 = 4;
const JOB_OBJECT_LIMIT_ACTIVE_PROCESS: u32 = 0x0000_0008;
const JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION: u32 = 0x0000_0400;
const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;
const JOB_OBJECT_UILIMIT_ALL: u32 = 0x0000_00FF;

const WAIT_OBJECT_0: u32 = 0;
const WAIT_TIMEOUT: u32 = 258;
const INFINITE: u32 = 0xFFFF_FFFF;
const STILL_ACTIVE: u32 = 259;

const SE_FILE_OBJECT: u32 = 1;
const DACL_SECURITY_INFORMATION: u32 = 0x0000_0004;
const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_EXECUTE: u32 = 0x2000_0000;
const GRANT_ACCESS: i32 = 1;
const NO_INHERITANCE: u32 = 0;
const TRUSTEE_IS_SID: i32 = 0;
const TRUSTEE_IS_WELL_KNOWN_GROUP: i32 = 5;

const HRESULT_ALREADY_EXISTS: i32 = 0x8007_00B7u32 as i32;

#[repr(C)]
struct StartupInfoW {
    cb: u32,
    lp_reserved: *mut u16,
    lp_desktop: *mut u16,
    lp_title: *mut u16,
    dw_x: u32,
    dw_y: u32,
    dw_x_size: u32,
    dw_y_size: u32,
    dw_x_count_chars: u32,
    dw_y_count_chars: u32,
    dw_fill_attribute: u32,
    dw_flags: u32,
    w_show_window: u16,
    cb_reserved2: u16,
    lp_reserved2: *mut u8,
    h_std_input: Handle,
    h_std_output: Handle,
    h_std_error: Handle,
}

#[repr(C)]
struct StartupInfoExW {
    startup_info: StartupInfoW,
    lp_attribute_list: *mut c_void,
}

#[repr(C)]
#[derive(Default)]
struct ProcessInformation {
    h_process: Handle,
    h_thread: Handle,
    dw_process_id: u32,
    dw_thread_id: u32,
}

#[repr(C)]
struct SecurityCapabilities {
    app_container_sid: *mut c_void,
    capabilities: *mut c_void,
    capability_count: u32,
    reserved: u32,
}

#[repr(C)]
#[derive(Default)]
struct JobObjectBasicLimitInformation {
    per_process_user_time_limit: i64,
    per_job_user_time_limit: i64,
    limit_flags: u32,
    minimum_working_set_size: usize,
    maximum_working_set_size: usize,
    active_process_limit: u32,
    affinity: usize,
    priority_class: u32,
    scheduling_class: u32,
}

#[repr(C)]
#[derive(Default)]
struct IoCounters {
    read_operation_count: u64,
    write_operation_count: u64,
    other_operation_count: u64,
    read_transfer_count: u64,
    write_transfer_count: u64,
    other_transfer_count: u64,
}

#[repr(C)]
#[derive(Default)]
struct JobObjectExtendedLimitInformation {
    basic_limit_information: JobObjectBasicLimitInformation,
    io_info: IoCounters,
    process_memory_limit: usize,
    job_memory_limit: usize,
    peak_process_memory_used: usize,
    peak_job_memory_used: usize,
}

#[repr(C)]
struct JobObjectBasicUiRestrictions {
    ui_restrictions_class: u32,
}

#[repr(C)]
struct TrusteeW {
    p_multiple_trustee: *mut TrusteeW,
    multiple_trustee_operation: i32,
    trustee_form: i32,
    trustee_type: i32,
    ptstr_name: *mut u16,
}

#[repr(C)]
struct ExplicitAccessW {
    grf_access_permissions: u32,
    grf_access_mode: i32,
    grf_inheritance: u32,
    trustee: TrusteeW,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CloseHandle(handle: Handle) -> Bool;
    fn LocalFree(mem: *mut c_void) -> *mut c_void;
    fn SetHandleInformation(handle: Handle, mask: u32, flags: u32) -> Bool;
    fn InitializeProcThreadAttributeList(
        list: *mut c_void,
        attr_count: u32,
        flags: u32,
        size: *mut usize,
    ) -> Bool;
    fn UpdateProcThreadAttribute(
        list: *mut c_void,
        flags: u32,
        attribute: usize,
        value: *mut c_void,
        size: usize,
        prev_value: *mut c_void,
        return_size: *mut usize,
    ) -> Bool;
    fn DeleteProcThreadAttributeList(list: *mut c_void);
    fn CreateProcessW(
        app_name: *const u16,
        cmd_line: *mut u16,
        proc_attrs: *mut c_void,
        thread_attrs: *mut c_void,
        inherit_handles: Bool,
        creation_flags: u32,
        environment: *const c_void,
        current_dir: *const u16,
        startup_info: *const StartupInfoW,
        proc_info: *mut ProcessInformation,
    ) -> Bool;
    fn CreateJobObjectW(attrs: *mut c_void, name: *const u16) -> Handle;
    fn SetInformationJobObject(job: Handle, class: i32, info: *const c_void, length: u32) -> Bool;
    fn AssignProcessToJobObject(job: Handle, process: Handle) -> Bool;
    fn TerminateJobObject(job: Handle, exit_code: u32) -> Bool;
    fn TerminateProcess(process: Handle, exit_code: u32) -> Bool;
    fn ResumeThread(thread: Handle) -> u32;
    fn WaitForSingleObject(handle: Handle, millis: u32) -> u32;
    fn GetExitCodeProcess(process: Handle, exit_code: *mut u32) -> Bool;
    fn PeekNamedPipe(
        pipe: Handle,
        buf: *mut c_void,
        buf_size: u32,
        bytes_read: *mut u32,
        total_avail: *mut u32,
        bytes_left: *mut u32,
    ) -> Bool;
}

#[link(name = "userenv")]
unsafe extern "system" {
    fn CreateAppContainerProfile(
        name: *const u16,
        display_name: *const u16,
        description: *const u16,
        capabilities: *const c_void,
        capability_count: u32,
        sid: *mut *mut c_void,
    ) -> i32;
    fn DeriveAppContainerSidFromAppContainerName(name: *const u16, sid: *mut *mut c_void) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn FreeSid(sid: *mut c_void) -> *mut c_void;
    fn ConvertStringSidToSidW(string_sid: *const u16, sid: *mut *mut c_void) -> Bool;
    fn GetNamedSecurityInfoW(
        object_name: *const u16,
        object_type: u32,
        security_info: u32,
        owner: *mut *mut c_void,
        group: *mut *mut c_void,
        dacl: *mut *mut c_void,
        sacl: *mut *mut c_void,
        sd: *mut *mut c_void,
    ) -> u32;
    fn SetEntriesInAclW(
        count: u32,
        entries: *const ExplicitAccessW,
        old_acl: *mut c_void,
        new_acl: *mut *mut c_void,
    ) -> u32;
    fn SetNamedSecurityInfoW(
        object_name: *const u16,
        object_type: u32,
        security_info: u32,
        owner: *mut c_void,
        group: *mut c_void,
        dacl: *mut c_void,
        sacl: *mut c_void,
    ) -> u32;
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| c == ' ' || c == '\t' || c == '"') {
        return arg.to_owned();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                for _ in 0..(backslashes * 2 + 1) {
                    out.push('\\');
                }
                out.push('"');
                backslashes = 0;
            }
            _ => {
                for _ in 0..backslashes {
                    out.push('\\');
                }
                backslashes = 0;
                out.push(ch);
            }
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    out
}

struct OwnedSid(*mut c_void);
impl Drop for OwnedSid {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = FreeSid(self.0);
            }
        }
    }
}

struct OwnedJob(Handle);
impl OwnedJob {
    fn into_raw(mut self) -> Handle {
        let h = self.0;
        self.0 = ptr::null_mut();
        h
    }
}
impl Drop for OwnedJob {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

fn ensure_appcontainer_sid() -> io::Result<OwnedSid> {
    let name = to_wide("Rook.IsolatedWorker.v1");
    let display = to_wide("Rook Isolated Worker");
    let desc = to_wide("Zero-capability AppContainer sandbox for Rook V8 worker");
    let mut sid: *mut c_void = ptr::null_mut();
    let hr = unsafe {
        CreateAppContainerProfile(
            name.as_ptr(),
            display.as_ptr(),
            desc.as_ptr(),
            ptr::null(),
            0,
            &mut sid,
        )
    };
    if hr >= 0 && !sid.is_null() {
        return Ok(OwnedSid(sid));
    }
    if hr == HRESULT_ALREADY_EXISTS {
        let hr2 = unsafe { DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &mut sid) };
        if hr2 >= 0 && !sid.is_null() {
            return Ok(OwnedSid(sid));
        }
        return Err(io::Error::other(format!(
            "DeriveAppContainerSidFromAppContainerName failed: 0x{:08x}",
            hr2 as u32
        )));
    }
    Err(io::Error::other(format!(
        "CreateAppContainerProfile failed: 0x{:08x}",
        hr as u32
    )))
}

/// Ensure the `rook-worker.exe` image itself grants Read+Execute to
/// ALL APPLICATION PACKAGES (`S-1-15-2-1`) so Windows can map it inside the
/// zero-capability AppContainer without granting access to any user directory.
fn grant_worker_image_rx(path: &str) {
    let mut wide_path = to_wide(path);
    let sid_str = to_wide("S-1-15-2-1");
    let mut sid: *mut c_void = ptr::null_mut();
    if unsafe { ConvertStringSidToSidW(sid_str.as_ptr(), &mut sid) } == 0 || sid.is_null() {
        return;
    }
    let mut old_dacl: *mut c_void = ptr::null_mut();
    let mut sd: *mut c_void = ptr::null_mut();
    let rc = unsafe {
        GetNamedSecurityInfoW(
            wide_path.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            ptr::null_mut(),
            ptr::null_mut(),
            &mut old_dacl,
            ptr::null_mut(),
            &mut sd,
        )
    };
    if rc == 0 {
        let ea = ExplicitAccessW {
            grf_access_permissions: GENERIC_READ | GENERIC_EXECUTE,
            grf_access_mode: GRANT_ACCESS,
            grf_inheritance: NO_INHERITANCE,
            trustee: TrusteeW {
                p_multiple_trustee: ptr::null_mut(),
                multiple_trustee_operation: 0,
                trustee_form: TRUSTEE_IS_SID,
                trustee_type: TRUSTEE_IS_WELL_KNOWN_GROUP,
                ptstr_name: sid.cast::<u16>(),
            },
        };
        let mut new_dacl: *mut c_void = ptr::null_mut();
        if unsafe { SetEntriesInAclW(1, &ea, old_dacl, &mut new_dacl) } == 0 && !new_dacl.is_null()
        {
            unsafe {
                let _ = SetNamedSecurityInfoW(
                    wide_path.as_mut_ptr(),
                    SE_FILE_OBJECT,
                    DACL_SECURITY_INFORMATION,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    new_dacl,
                    ptr::null_mut(),
                );
                let _ = LocalFree(new_dacl);
            }
        }
        if !sd.is_null() {
            unsafe {
                let _ = LocalFree(sd);
            }
        }
    }
    unsafe {
        let _ = LocalFree(sid);
    }
}

fn create_sandbox_job() -> io::Result<OwnedJob> {
    let raw = unsafe { CreateJobObjectW(ptr::null_mut(), ptr::null()) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    let job = OwnedJob(raw);
    let mut ext = JobObjectExtendedLimitInformation::default();
    ext.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
        | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
    ext.basic_limit_information.active_process_limit = 1;
    if unsafe {
        SetInformationJobObject(
            job.0,
            JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
            (&ext as *const JobObjectExtendedLimitInformation).cast(),
            u32::try_from(std::mem::size_of::<JobObjectExtendedLimitInformation>()).unwrap_or(0),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let ui = JobObjectBasicUiRestrictions {
        ui_restrictions_class: JOB_OBJECT_UILIMIT_ALL,
    };
    if unsafe {
        SetInformationJobObject(
            job.0,
            JOB_OBJECT_BASIC_UI_RESTRICTIONS_CLASS,
            (&ui as *const JobObjectBasicUiRestrictions).cast(),
            u32::try_from(std::mem::size_of::<JobObjectBasicUiRestrictions>()).unwrap_or(0),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(job)
}

pub(super) fn spawn(
    program: &CStr,
    arguments: &[&CStr],
    environment: &[&CStr],
) -> io::Result<PipedChild> {
    let program_str = program
        .to_str()
        .map_err(|_| io::Error::other("worker executable must be UTF-8"))?;
    let clean_program = program_str.strip_prefix(r"\\?\").unwrap_or(program_str);
    grant_worker_image_rx(clean_program);

    let (child_input, stdin) = io::pipe()?;
    let (stdout, child_output) = io::pipe()?;
    let (stderr, child_error) = io::pipe()?;

    let mut inherited_handles = [
        child_input.as_raw_handle(),
        child_output.as_raw_handle(),
        child_error.as_raw_handle(),
    ];
    for &h in &inherited_handles {
        if unsafe { SetHandleInformation(h, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) } == 0 {
            return Err(io::Error::other(format!(
                "SetHandleInformation: {}",
                io::Error::last_os_error()
            )));
        }
    }

    let sid = ensure_appcontainer_sid()?;
    let mut caps = SecurityCapabilities {
        app_container_sid: sid.0,
        capabilities: ptr::null_mut(),
        capability_count: 0,
        reserved: 0,
    };

    let mut mitigation_policy: u64 = MITIGATION_POLICY_WORKER;
    let mut attr_size: usize = 0;
    unsafe {
        let _ = InitializeProcThreadAttributeList(ptr::null_mut(), 3, 0, &mut attr_size);
    }
    if attr_size == 0 {
        return Err(io::Error::other(format!(
            "InitializeProcThreadAttributeList(size): {}",
            io::Error::last_os_error()
        )));
    }
    let mut attr_buf = vec![0u64; attr_size.div_ceil(8)];
    let attr_list = attr_buf.as_mut_ptr().cast::<c_void>();
    if unsafe { InitializeProcThreadAttributeList(attr_list, 3, 0, &mut attr_size) } == 0 {
        return Err(io::Error::other(format!(
            "InitializeProcThreadAttributeList(init): {}",
            io::Error::last_os_error()
        )));
    }
    struct AttrGuard(*mut c_void);
    impl Drop for AttrGuard {
        fn drop(&mut self) {
            unsafe {
                DeleteProcThreadAttributeList(self.0);
            }
        }
    }
    let _attr_guard = AttrGuard(attr_list);

    if unsafe {
        UpdateProcThreadAttribute(
            attr_list,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
            inherited_handles.as_mut_ptr().cast(),
            std::mem::size_of_val(&inherited_handles),
            ptr::null_mut(),
            ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::other(format!(
            "UpdateProcThreadAttribute(HANDLE_LIST): {}",
            io::Error::last_os_error()
        )));
    }
    if unsafe {
        UpdateProcThreadAttribute(
            attr_list,
            0,
            PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
            (&mut caps as *mut SecurityCapabilities).cast(),
            std::mem::size_of::<SecurityCapabilities>(),
            ptr::null_mut(),
            ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::other(format!(
            "UpdateProcThreadAttribute(SECURITY_CAPABILITIES): {}",
            io::Error::last_os_error()
        )));
    }
    if unsafe {
        UpdateProcThreadAttribute(
            attr_list,
            0,
            PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY,
            (&mut mitigation_policy as *mut u64).cast(),
            std::mem::size_of::<u64>(),
            ptr::null_mut(),
            ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::other(format!(
            "UpdateProcThreadAttribute(MITIGATION_POLICY): {}",
            io::Error::last_os_error()
        )));
    }

    let mut cmd = quote_arg(clean_program);
    for arg in arguments {
        let s = arg
            .to_str()
            .map_err(|_| io::Error::other("worker argument must be UTF-8"))?;
        cmd.push(' ');
        cmd.push_str(&quote_arg(s));
    }
    let app_wide = to_wide(clean_program);
    let mut cmd_wide = to_wide(&cmd);

    let mut env_entries: Vec<&str> = Vec::with_capacity(environment.len());
    for entry in environment {
        let s = entry
            .to_str()
            .map_err(|_| io::Error::other("worker environment must be UTF-8"))?;
        env_entries.push(s);
    }
    env_entries.sort_by_key(|entry| entry.split('=').next().unwrap_or("").to_ascii_uppercase());
    let mut env_block: Vec<u16> = Vec::new();
    for s in env_entries {
        env_block.extend(s.encode_utf16());
        env_block.push(0);
    }
    if env_block.is_empty() {
        env_block.push(0);
    }
    env_block.push(0);

    let cwd_wide = to_wide(r"C:\Windows\System32");

    let si = StartupInfoExW {
        startup_info: StartupInfoW {
            cb: u32::try_from(std::mem::size_of::<StartupInfoExW>()).unwrap_or(0),
            lp_reserved: ptr::null_mut(),
            lp_desktop: ptr::null_mut(),
            lp_title: ptr::null_mut(),
            dw_x: 0,
            dw_y: 0,
            dw_x_size: 0,
            dw_y_size: 0,
            dw_x_count_chars: 0,
            dw_y_count_chars: 0,
            dw_fill_attribute: 0,
            dw_flags: STARTF_USESTDHANDLES,
            w_show_window: 0,
            cb_reserved2: 0,
            lp_reserved2: ptr::null_mut(),
            h_std_input: inherited_handles[0],
            h_std_output: inherited_handles[1],
            h_std_error: inherited_handles[2],
        },
        lp_attribute_list: attr_list,
    };

    let job = create_sandbox_job()?;
    let mut pi = ProcessInformation::default();
    let created = unsafe {
        CreateProcessW(
            app_wide.as_ptr(),
            cmd_wide.as_mut_ptr(),
            ptr::null_mut(),
            ptr::null_mut(),
            1,
            CREATE_SUSPENDED
                | CREATE_NO_WINDOW
                | CREATE_UNICODE_ENVIRONMENT
                | EXTENDED_STARTUPINFO_PRESENT,
            env_block.as_ptr().cast(),
            cwd_wide.as_ptr(),
            (&si.startup_info) as *const StartupInfoW,
            &mut pi,
        )
    };
    if created == 0 {
        return Err(io::Error::other(format!(
            "CreateProcessW: {}",
            io::Error::last_os_error()
        )));
    }

    if unsafe { AssignProcessToJobObject(job.0, pi.h_process) } == 0 {
        let err = io::Error::other(format!(
            "AssignProcessToJobObject: {}",
            io::Error::last_os_error()
        ));
        unsafe {
            let _ = TerminateProcess(pi.h_process, 1);
            let _ = CloseHandle(pi.h_thread);
            let _ = CloseHandle(pi.h_process);
        }
        return Err(err);
    }

    if unsafe { ResumeThread(pi.h_thread) } == u32::MAX {
        let err = io::Error::last_os_error();
        unsafe {
            let _ = TerminateJobObject(job.0, 1);
            let _ = CloseHandle(pi.h_thread);
            let _ = CloseHandle(pi.h_process);
        }
        return Err(err);
    }
    unsafe {
        let _ = CloseHandle(pi.h_thread);
    }

    // Drop child ends of stdio pipes so EOF propagates cleanly when child exits.
    drop(child_input);
    drop(child_output);
    drop(child_error);

    Ok(PipedChild {
        child: Child {
            process: pi.h_process,
            job: job.into_raw(),
            pid: pi.dw_process_id,
            state: State::Running,
        },
        stdin,
        stdout,
        stderr,
    })
}

enum State {
    Running,
    Exited(ExitStatus),
}

pub struct Child {
    process: Handle,
    job: Handle,
    pid: u32,
    state: State,
}

// SAFETY: Win32 process and job handles are kernel objects safe to transfer/use across threads.
unsafe impl Send for Child {}

impl Drop for Child {
    fn drop(&mut self) {
        if !self.job.is_null() {
            unsafe {
                let _ = CloseHandle(self.job);
            }
            self.job = ptr::null_mut();
        }
        if !self.process.is_null() {
            unsafe {
                let _ = CloseHandle(self.process);
            }
            self.process = ptr::null_mut();
        }
    }
}

impl Child {
    pub fn id(&self) -> u32 {
        self.pid
    }

    pub fn kill(&mut self) -> io::Result<()> {
        if matches!(self.state, State::Exited(_)) {
            return Ok(());
        }
        if !self.job.is_null() && unsafe { TerminateJobObject(self.job, 9) } != 0 {
            return Ok(());
        }
        if !self.process.is_null() && unsafe { TerminateProcess(self.process, 9) } != 0 {
            return Ok(());
        }
        Ok(())
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        if let State::Exited(status) = self.state {
            return Ok(Some(status));
        }
        let wait = unsafe { WaitForSingleObject(self.process, 0) };
        if wait == WAIT_TIMEOUT {
            return Ok(None);
        }
        if wait != WAIT_OBJECT_0 {
            return Err(io::Error::last_os_error());
        }
        let mut code: u32 = STILL_ACTIVE;
        if unsafe { GetExitCodeProcess(self.process, &mut code) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let status = ExitStatus::from_raw(code);
        self.state = State::Exited(status);
        Ok(Some(status))
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        if let State::Exited(status) = self.state {
            return Ok(status);
        }
        let wait = unsafe { WaitForSingleObject(self.process, INFINITE) };
        if wait != WAIT_OBJECT_0 {
            return Err(io::Error::last_os_error());
        }
        let mut code: u32 = STILL_ACTIVE;
        if unsafe { GetExitCodeProcess(self.process, &mut code) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let status = ExitStatus::from_raw(code);
        self.state = State::Exited(status);
        Ok(status)
    }
}

#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptGenRandom(algorithm: *mut c_void, buffer: *mut u8, count: u32, flags: u32) -> i32;
}

/// Fill `buf` with cryptographically strong random bytes via Windows CNG.
pub(super) fn fill_random(buf: &mut [u8]) -> io::Result<()> {
    const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;
    let len = u32::try_from(buf.len()).map_err(|_| io::Error::other("random buffer too large"))?;
    let status = unsafe {
        BCryptGenRandom(
            ptr::null_mut(),
            buf.as_mut_ptr(),
            len,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status < 0 {
        return Err(io::Error::other(format!(
            "BCryptGenRandom failed: 0x{:08x}",
            status as u32
        )));
    }
    Ok(())
}

/// Read an exact expected prefix from a Windows pipe before `deadline` using
/// `PeekNamedPipe` so the caller never blocks past the bootstrap timeout.
pub(super) fn read_exact_prefix(
    pipe: &mut io::PipeReader,
    expected: &[u8],
    timeout: std::time::Duration,
) -> Result<(), String> {
    use std::{io::Read, time::Instant};
    const ERROR_BROKEN_PIPE: i32 = 109;
    let deadline = Instant::now() + timeout;
    let mut read = 0usize;
    let mut buf = vec![0u8; expected.len()];
    while read < expected.len() {
        let mut avail: u32 = 0;
        let ok = unsafe {
            PeekNamedPipe(
                pipe.as_raw_handle(),
                ptr::null_mut(),
                0,
                ptr::null_mut(),
                &mut avail,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            let err = io::Error::last_os_error();
            if err.raw_os_error() == Some(ERROR_BROKEN_PIPE) {
                return Err("invalid worker bootstrap frame".into());
            }
            return Err(format!("worker bootstrap pipe peek: {err}"));
        }
        if avail > 0 {
            let want = (expected.len() - read).min(avail as usize);
            match pipe.read(&mut buf[read..read + want]) {
                Ok(0) => return Err("invalid worker bootstrap frame".into()),
                Ok(count) => {
                    let next = read + count;
                    if buf[read..next] != expected[read..next] {
                        return Err("invalid worker bootstrap frame".into());
                    }
                    read = next;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(format!("worker bootstrap pipe read: {e}")),
            }
            continue;
        }
        if Instant::now() >= deadline {
            return Err("worker bootstrap deadline exceeded".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    Ok(())
}
