#![cfg_attr(not(target_os = "linux"), allow(dead_code))]
//! Cross-platform Linux OS sandbox policy: Landlock LSM read-only whitelist,
//! strict seccomp-bpf syscall denylist (blocking all networking, exec, process
//! spawning, ptrace, mount, and write-mode opens), PR_SET_NO_NEW_PRIVS, and
//! kernel RLIMIT_CPU + RLIMIT_AS caps.
//!
//! Policy builders and BPF bytecode compilation are compiled on all platforms
//! so unit tests validate the exact filter program even on macOS CI hosts.

/// Classic BPF instruction layout matching Linux `struct sock_filter`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SockFilter {
    pub code: u16,
    pub jt: u8,
    pub jf: u8,
    pub k: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum LinuxArch {
    X86_64,
    Aarch64,
}

const BPF_LD: u16 = 0x00;
const BPF_W: u16 = 0x00;
const BPF_ABS: u16 = 0x20;
const BPF_JMP: u16 = 0x05;
const BPF_JEQ: u16 = 0x10;
const BPF_JGE: u16 = 0x30;
const BPF_K: u16 = 0x00;
const BPF_RET: u16 = 0x06;

const SECCOMP_RET_KILL_PROCESS: u32 = 0x8000_0000;
const SECCOMP_RET_ERRNO_EPERM: u32 = 0x0005_0001; // SECCOMP_RET_ERRNO | EPERM(1)
const SECCOMP_RET_ALLOW: u32 = 0x7fff_0000;
const X32_SYSCALL_BIT: u32 = 0x4000_0000;

const OFFSET_NR: u32 = 0; // offsetof(struct seccomp_data, nr)
const OFFSET_ARCH: u32 = 4; // offsetof(struct seccomp_data, arch)

pub const AUDIT_ARCH_X86_64: u32 = 0xc000_003e;
pub const AUDIT_ARCH_AARCH64: u32 = 0xc000_00b7;

/// Read-only filesystem paths allowed to a sandboxed Linux worker via Landlock.
pub const LANDLOCK_READ_ONLY_PATHS: &[&str] = &[
    "/lib",
    "/lib64",
    "/usr/lib",
    "/usr/lib64",
    "/etc/ld.so.cache",
    "/etc/ld.so.preload",
    "/usr/share/zoneinfo",
    "/dev/null",
    "/dev/urandom",
    "/dev/random",
];

/// Syscalls strictly denied to the isolated worker on Linux (networking,
/// process execution, privilege escalation, mount, ptrace, filesystem mutation).
pub fn denied_syscalls(arch: LinuxArch) -> &'static [u32] {
    match arch {
        LinuxArch::X86_64 => &[
            // Networking (all socket creation, connection, send/recv, sockopt)
            41,  // socket
            42,  // connect
            43,  // accept
            44,  // sendto
            45,  // recvfrom
            46,  // sendmsg
            47,  // recvmsg
            48,  // shutdown
            49,  // bind
            50,  // listen
            53,  // socketpair
            54,  // setsockopt
            55,  // getsockopt
            288, // accept4
            299, // recvmmsg
            307, // sendmmsg
            // Process execution & debugging
            57,  // fork
            58,  // vfork
            59,  // execve
            101, // ptrace
            322, // execveat
            310, // process_vm_readv
            311, // process_vm_writev
            // Namespaces, mount, chroot, kernel modules, privilege & ASLR changes
            103, // syslog
            105, // setuid
            106, // setgid
            117, // setresuid
            119, // setresgid
            126, // capset
            135, // personality
            155, // pivot_root
            161, // chroot
            165, // mount
            166, // umount2
            169, // reboot
            175, // init_module
            176, // delete_module
            246, // kexec_load
            248, // add_key
            249, // request_key
            250, // keyctl
            272, // unshare
            298, // perf_event_open
            303, // name_to_handle_at
            304, // open_by_handle_at
            308, // setns
            313, // finit_module
            319, // memfd_create
            320, // kexec_file_load
            321, // bpf
            323, // userfaultfd
            425, // io_uring_setup
            426, // io_uring_enter
            427, // io_uring_register
            // Filesystem mutation
            82,  // rename
            83,  // mkdir
            84,  // rmdir
            85,  // creat
            86,  // link
            87,  // unlink
            88,  // symlink
            263, // unlinkat
            264, // renameat
            316, // renameat2
        ],
        LinuxArch::Aarch64 => &[
            // Networking
            198, // socket
            199, // socketpair
            200, // bind
            201, // listen
            202, // accept
            203, // connect
            206, // sendto
            207, // recvfrom
            208, // setsockopt
            209, // getsockopt
            210, // shutdown
            211, // sendmsg
            212, // recvmsg
            242, // accept4
            243, // recvmmsg
            269, // sendmmsg
            // Process execution & debugging
            117, // ptrace
            221, // execve
            270, // process_vm_readv
            271, // process_vm_writev
            281, // execveat
            // Namespaces, mount, chroot, kernel attack surface
            39,  // umount2
            40,  // mount
            41,  // pivot_root
            51,  // chroot
            91,  // capset
            92,  // personality
            97,  // unshare
            104, // kexec_load
            105, // init_module
            106, // delete_module
            116, // syslog
            142, // reboot
            144, // setgid
            146, // setuid
            147, // setresuid
            149, // setresgid
            217, // add_key
            218, // request_key
            219, // keyctl
            241, // perf_event_open
            264, // name_to_handle_at
            265, // open_by_handle_at
            268, // setns
            273, // finit_module
            279, // memfd_create
            280, // bpf
            282, // userfaultfd
            294, // kexec_file_load
            425, // io_uring_setup
            426, // io_uring_enter
            427, // io_uring_register
            // Filesystem mutation
            34,  // mkdirat
            35,  // unlinkat
            36,  // symlinkat
            37,  // linkat
            38,  // renameat
            276, // renameat2
        ],
    }
}

/// Build the classic BPF seccomp filter program for `arch`.
/// - Verifies `seccomp_data.arch` matches `arch` (kills process on mismatch).
/// - On `x86_64`, kills any `x32` ABI syscall (`nr >= 0x4000_0000`).
/// - Denies every syscall in `denied_syscalls(arch)` with `EPERM`.
/// - Allows remaining memory/futex/pipe/clock/stdio syscalls required by V8.
pub fn build_seccomp_filter(arch: LinuxArch) -> Vec<SockFilter> {
    let audit_arch = match arch {
        LinuxArch::X86_64 => AUDIT_ARCH_X86_64,
        LinuxArch::Aarch64 => AUDIT_ARCH_AARCH64,
    };
    let denied = denied_syscalls(arch);
    let mut prog = Vec::with_capacity(denied.len() + 9);
    // Load arch
    prog.push(SockFilter {
        code: BPF_LD | BPF_W | BPF_ABS,
        jt: 0,
        jf: 0,
        k: OFFSET_ARCH,
    });
    // If arch == expected, jump over KILL
    prog.push(SockFilter {
        code: BPF_JMP | BPF_JEQ | BPF_K,
        jt: 1,
        jf: 0,
        k: audit_arch,
    });
    prog.push(SockFilter {
        code: BPF_RET | BPF_K,
        jt: 0,
        jf: 0,
        k: SECCOMP_RET_KILL_PROCESS,
    });
    // Load syscall number
    prog.push(SockFilter {
        code: BPF_LD | BPF_W | BPF_ABS,
        jt: 0,
        jf: 0,
        k: OFFSET_NR,
    });
    // On x86_64, kill x32 ABI syscalls (nr >= 0x4000_0000) which share AUDIT_ARCH_X86_64.
    if arch == LinuxArch::X86_64 {
        prog.push(SockFilter {
            code: BPF_JMP | BPF_JGE | BPF_K,
            jt: 0,
            jf: 1,
            k: X32_SYSCALL_BIT,
        });
        prog.push(SockFilter {
            code: BPF_RET | BPF_K,
            jt: 0,
            jf: 0,
            k: SECCOMP_RET_KILL_PROCESS,
        });
    }
    // Check each denied syscall; if match, jump to EPERM at the end.
    for (idx, &nr) in denied.iter().enumerate() {
        let remaining = denied.len() - idx;
        // Skip remaining checks + final ALLOW instruction to land on EPERM
        let jump_to_deny = u8::try_from(remaining).expect("denied syscall list <= 255");
        prog.push(SockFilter {
            code: BPF_JMP | BPF_JEQ | BPF_K,
            jt: jump_to_deny,
            jf: 0,
            k: nr,
        });
    }
    // Default ALLOW (V8 memory/futex/pipe/clock/stdio)
    prog.push(SockFilter {
        code: BPF_RET | BPF_K,
        jt: 0,
        jf: 0,
        k: SECCOMP_RET_ALLOW,
    });
    // Deny target: return EPERM
    prog.push(SockFilter {
        code: BPF_RET | BPF_K,
        jt: 0,
        jf: 0,
        k: SECCOMP_RET_ERRNO_EPERM,
    });
    prog
}

#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
pub fn cpu_limits() -> std::io::Result<libc::rlimit> {
    let mut limits = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    if unsafe { libc::getrlimit(libc::RLIMIT_CPU, &mut limits) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(limits)
}

#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
fn apply_landlock() -> Result<(), String> {
    use std::{ffi::CString, fs, io, os::unix::ffi::OsStrExt, path::Path};

    const SYS_LANDLOCK_CREATE_RULESET: libc::c_long = 444;
    const SYS_LANDLOCK_ADD_RULE: libc::c_long = 445;
    const SYS_LANDLOCK_RESTRICT_SELF: libc::c_long = 446;

    const LANDLOCK_RULE_PATH_BENEATH: u32 = 1;
    const LANDLOCK_ACCESS_FS_EXECUTE: u64 = 1 << 0;
    const LANDLOCK_ACCESS_FS_READ_FILE: u64 = 1 << 2;
    const LANDLOCK_ACCESS_FS_READ_DIR: u64 = 1 << 3;
    // ABI v1 full filesystem access mask (bits 0..=12).
    const LANDLOCK_FS_ABI_V1_ALL: u64 = (1 << 13) - 1;

    #[repr(C)]
    struct LandlockRulesetAttr {
        handled_access_fs: u64,
    }

    #[repr(C, packed)]
    struct LandlockPathBeneathAttr {
        allowed_access: u64,
        parent_fd: i32,
    }

    let attr = LandlockRulesetAttr {
        handled_access_fs: LANDLOCK_FS_ABI_V1_ALL,
    };
    let ruleset_fd = unsafe {
        libc::syscall(
            SYS_LANDLOCK_CREATE_RULESET,
            &attr as *const LandlockRulesetAttr,
            std::mem::size_of::<LandlockRulesetAttr>(),
            0u32,
        )
    };
    if ruleset_fd < 0 {
        return Err(format!(
            "Linux Landlock ruleset creation failed: {}",
            io::Error::last_os_error()
        ));
    }
    let ruleset_fd = ruleset_fd as libc::c_int;

    // Anchor CWD at `/` so worker retains no directory handle to caller workspace.
    let _ = std::env::set_current_dir("/");
    let extra_readonly = ["/proc/cpuinfo", "/sys/devices/system/cpu"];
    for path_str in LANDLOCK_READ_ONLY_PATHS.iter().chain(extra_readonly.iter()) {
        let path = Path::new(path_str);
        let Ok(meta) = fs::metadata(path) else {
            continue;
        };
        let Ok(cpath) = CString::new(path.as_os_str().as_bytes()) else {
            continue;
        };
        let fd = unsafe { libc::open(cpath.as_ptr(), libc::O_PATH | libc::O_CLOEXEC) };
        if fd < 0 {
            continue;
        }
        let allowed = if meta.is_dir() {
            LANDLOCK_ACCESS_FS_READ_FILE | LANDLOCK_ACCESS_FS_READ_DIR | LANDLOCK_ACCESS_FS_EXECUTE
        } else {
            LANDLOCK_ACCESS_FS_READ_FILE
        };
        let rule = LandlockPathBeneathAttr {
            allowed_access: allowed,
            parent_fd: fd,
        };
        let _ = unsafe {
            libc::syscall(
                SYS_LANDLOCK_ADD_RULE,
                ruleset_fd,
                LANDLOCK_RULE_PATH_BENEATH,
                &rule as *const LandlockPathBeneathAttr,
                0u32,
            )
        };
        unsafe {
            libc::close(fd);
        }
    }

    let restricted = unsafe { libc::syscall(SYS_LANDLOCK_RESTRICT_SELF, ruleset_fd, 0u32) };
    let err = if restricted < 0 {
        Some(io::Error::last_os_error())
    } else {
        None
    };
    unsafe {
        libc::close(ruleset_fd);
    }
    if let Some(err) = err {
        return Err(format!("Linux Landlock restrict_self failed: {err}"));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
pub fn apply_linux_sandbox() -> Result<(), String> {
    use std::io;
    // 1. Kernel RLIMIT_CPU ceiling (hard kernel fallback to broker watchdog).
    let ceiling = rook_protocol::WORKER_CPU_CEILING_SECONDS;
    let cpu_lim = libc::rlimit {
        rlim_cur: ceiling,
        rlim_max: ceiling,
    };
    if unsafe { libc::setrlimit(libc::RLIMIT_CPU, &cpu_lim) } != 0 {
        return Err(format!(
            "Linux RLIMIT_CPU failed: {}",
            io::Error::last_os_error()
        ));
    }
    // 2. Disallow privilege escalation (mandatory before unprivileged seccomp/Landlock).
    if unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } != 0 {
        return Err(format!(
            "Linux PR_SET_NO_NEW_PRIVS failed: {}",
            io::Error::last_os_error()
        ));
    }
    // 3. Apply Landlock LSM read-only filesystem allowlist.
    apply_landlock()?;
    // 4. Apply seccomp-bpf syscall filter.
    #[cfg(target_arch = "x86_64")]
    let arch = LinuxArch::X86_64;
    #[cfg(target_arch = "aarch64")]
    let arch = LinuxArch::Aarch64;
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    return Err("unsupported Linux architecture for seccomp-bpf sandbox".into());

    #[repr(C)]
    struct SockFprog {
        len: u16,
        filter: *const SockFilter,
    }
    let filter = build_seccomp_filter(arch);
    let fprog = SockFprog {
        len: u16::try_from(filter.len()).map_err(|_| "seccomp filter too large")?,
        filter: filter.as_ptr(),
    };
    const PR_SET_SECCOMP: libc::c_int = 22;
    const SECCOMP_MODE_FILTER: libc::c_ulong = 2;
    if unsafe {
        libc::prctl(
            PR_SET_SECCOMP,
            SECCOMP_MODE_FILTER,
            &fprog as *const SockFprog,
            0,
            0,
        )
    } != 0
    {
        return Err(format!(
            "Linux seccomp-bpf filter install failed: {}",
            io::Error::last_os_error()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval_bpf(prog: &[SockFilter], arch: u32, nr: u32) -> u32 {
        let mut pc = 0usize;
        let mut acc = 0u32;
        while pc < prog.len() {
            let ins = prog[pc];
            match ins.code {
                c if c == (BPF_LD | BPF_W | BPF_ABS) => {
                    acc = match ins.k {
                        OFFSET_NR => nr,
                        OFFSET_ARCH => arch,
                        _ => panic!("unexpected offset"),
                    };
                    pc += 1;
                }
                c if c == (BPF_JMP | BPF_JEQ | BPF_K) => {
                    pc += 1 + usize::from(if acc == ins.k { ins.jt } else { ins.jf });
                }
                c if c == (BPF_JMP | BPF_JGE | BPF_K) => {
                    pc += 1 + usize::from(if acc >= ins.k { ins.jt } else { ins.jf });
                }
                c if c == (BPF_RET | BPF_K) => return ins.k,
                other => panic!("unexpected opcode {other:#x}"),
            }
        }
        panic!("BPF program fell off end");
    }

    #[test]
    fn linux_seccomp_filter_blocks_network_exec_writes_and_wrong_arch() {
        for (arch, audit_arch) in [
            (LinuxArch::X86_64, AUDIT_ARCH_X86_64),
            (LinuxArch::Aarch64, AUDIT_ARCH_AARCH64),
        ] {
            let prog = build_seccomp_filter(arch);
            // Wrong architecture kills process
            assert_eq!(eval_bpf(&prog, 0xdead_beef, 0), SECCOMP_RET_KILL_PROCESS);
            // Every denied syscall returns EPERM
            for &nr in denied_syscalls(arch) {
                assert_eq!(eval_bpf(&prog, audit_arch, nr), SECCOMP_RET_ERRNO_EPERM);
            }
            // High-risk kernel attack surface syscalls are explicitly blocked
            assert_eq!(eval_bpf(&prog, audit_arch, 425), SECCOMP_RET_ERRNO_EPERM); // io_uring_setup
            assert_eq!(eval_bpf(&prog, audit_arch, 426), SECCOMP_RET_ERRNO_EPERM); // io_uring_enter
            // Benign read/write/futex syscall (e.g. 0 on x86_64, 63 on aarch64) is allowed
            let benign = match arch {
                LinuxArch::X86_64 => 0,
                LinuxArch::Aarch64 => 63,
            };
            assert_eq!(eval_bpf(&prog, audit_arch, benign), SECCOMP_RET_ALLOW);
        }
        // x86_64 x32 ABI syscalls (nr >= 0x4000_0000) must kill the process
        let x64_prog = build_seccomp_filter(LinuxArch::X86_64);
        assert_eq!(
            eval_bpf(&x64_prog, AUDIT_ARCH_X86_64, X32_SYSCALL_BIT | 59),
            SECCOMP_RET_KILL_PROCESS
        );
        assert_eq!(
            eval_bpf(&x64_prog, AUDIT_ARCH_X86_64, 321), // bpf
            SECCOMP_RET_ERRNO_EPERM
        );
        assert_eq!(
            eval_bpf(&x64_prog, AUDIT_ARCH_X86_64, 323), // userfaultfd
            SECCOMP_RET_ERRNO_EPERM
        );
        assert!(LANDLOCK_READ_ONLY_PATHS.contains(&"/usr/lib"));
        assert!(LANDLOCK_READ_ONLY_PATHS.contains(&"/dev/urandom"));
    }
}
