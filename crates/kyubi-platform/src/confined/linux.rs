// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The confined process on Linux: a `seccomp` allow-list. A system call that
//! is not on it fails with `EPERM`. None that takes a path, makes a
//! descriptor or a process, or names another process is on it, and one that
//! makes a thread only where threads were asked for, so
//! neither namespaces nor Landlock have anything left to refuse. Those are
//! not used: distributions restrict user namespaces, and `seccomp` with
//! `no_new_privs` works for any user on a kernel built with it, inside
//! Flatpak too. The newest call used is `close_range`, of Linux 5.9; where
//! it is missing no process is confined and no picture is shown.

use std::io;

/// The system calls a decoder makes once its threads run and its code is
/// loaded: its two pipes, memory, locks, the clock, random numbers for hash
/// tables, and its end.
const ALLOWED: &[libc::c_long] = &[
    libc::SYS_read,
    libc::SYS_write,
    libc::SYS_readv,
    libc::SYS_writev,
    libc::SYS_close,
    libc::SYS_munmap,
    libc::SYS_mremap,
    libc::SYS_madvise,
    libc::SYS_brk,
    libc::SYS_futex,
    libc::SYS_sched_yield,
    libc::SYS_nanosleep,
    libc::SYS_clock_nanosleep,
    libc::SYS_clock_gettime,
    libc::SYS_gettimeofday,
    libc::SYS_getrandom,
    libc::SYS_getpid,
    libc::SYS_gettid,
    libc::SYS_rt_sigreturn,
    libc::SYS_rt_sigprocmask,
    libc::SYS_sigaltstack,
    libc::SYS_restart_syscall,
    libc::SYS_exit,
    libc::SYS_exit_group,
];

/// What the C library calls beside [`ALLOWED`] when it starts a thread, and
/// what a program asks to learn how many it should start.
const ALLOWED_WITH_THREADS: &[libc::c_long] = &[
    libc::SYS_rseq,
    libc::SYS_set_robust_list,
    libc::SYS_sched_getaffinity,
];

/// Allowed too, unless their third argument asks for memory that is code.
const ALLOWED_WITHOUT_EXEC: &[libc::c_long] = &[libc::SYS_mmap, libc::SYS_mprotect];

#[cfg(target_arch = "x86_64")]
const AUDIT_ARCH: u32 = 0xC000_003E;
#[cfg(target_arch = "aarch64")]
const AUDIT_ARCH: u32 = 0xC000_00B7;

/// Offsets in `struct seccomp_data` (linux/seccomp.h). An argument's low half
/// comes first: both architectures are little-endian.
const NUMBER: u32 = 0;
const ARCH: u32 = 4;
const FIRST_ARGUMENT: u32 = 16;
const THIRD_ARGUMENT: u32 = 16 + 2 * 8;

/// The flags of `clone` that ask for a namespace.
const NAMESPACES: u32 = (libc::CLONE_NEWNS
    | libc::CLONE_NEWCGROUP
    | libc::CLONE_NEWUTS
    | libc::CLONE_NEWIPC
    | libc::CLONE_NEWUSER
    | libc::CLONE_NEWPID
    | libc::CLONE_NEWNET)
    .cast_unsigned();

const LOAD: u32 = libc::BPF_LD | libc::BPF_W | libc::BPF_ABS;
const IF_EQUAL: u32 = libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K;
const IF_ANY_BIT: u32 = libc::BPF_JMP | libc::BPF_JSET | libc::BPF_K;
const RETURN: u32 = libc::BPF_RET | libc::BPF_K;

fn step(code: u32, k: u32, yes: u8, no: u8) -> libc::sock_filter {
    libc::sock_filter {
        code: u16::try_from(code).unwrap_or(u16::MAX),
        jt: yes,
        jf: no,
        k,
    }
}

/// The filter program. The x32 calls of x86-64 have numbers of their own,
/// which are not on the list.
///
/// With `threads`, `clone` may start one of this process, which can do no
/// more than those it has. The flags of `clone3` are in memory, where a
/// filter can't look, so it is refused as a call that the kernel does not
/// know: the C library then uses `clone`.
fn filter(threads: bool) -> Vec<libc::sock_filter> {
    let refuse = libc::SECCOMP_RET_ERRNO | libc::EPERM.unsigned_abs();
    let number = |call: libc::c_long| u32::try_from(call).unwrap_or(u32::MAX);
    let mut program = vec![
        step(LOAD, ARCH, 0, 0),
        step(IF_EQUAL, AUDIT_ARCH, 1, 0),
        step(RETURN, libc::SECCOMP_RET_KILL_PROCESS, 0, 0),
        step(LOAD, NUMBER, 0, 0),
    ];
    let with_threads = if threads { ALLOWED_WITH_THREADS } else { &[] };
    for &call in ALLOWED.iter().chain(with_threads) {
        program.push(step(IF_EQUAL, number(call), 0, 1));
        program.push(step(RETURN, libc::SECCOMP_RET_ALLOW, 0, 0));
    }
    for &call in ALLOWED_WITHOUT_EXEC {
        program.push(step(IF_EQUAL, number(call), 0, 4));
        program.push(step(LOAD, THIRD_ARGUMENT, 0, 0));
        program.push(step(IF_ANY_BIT, libc::PROT_EXEC.unsigned_abs(), 0, 1));
        program.push(step(RETURN, refuse, 0, 0));
        program.push(step(RETURN, libc::SECCOMP_RET_ALLOW, 0, 0));
    }
    if threads {
        program.push(step(IF_EQUAL, number(libc::SYS_clone3), 0, 1));
        program.push(step(
            RETURN,
            libc::SECCOMP_RET_ERRNO | libc::ENOSYS.unsigned_abs(),
            0,
            0,
        ));
        program.push(step(IF_EQUAL, number(libc::SYS_clone), 0, 5));
        program.push(step(LOAD, FIRST_ARGUMENT, 0, 0));
        program.push(step(IF_ANY_BIT, NAMESPACES, 2, 0));
        program.push(step(IF_ANY_BIT, libc::CLONE_THREAD.unsigned_abs(), 0, 1));
        program.push(step(RETURN, libc::SECCOMP_RET_ALLOW, 0, 0));
        program.push(step(RETURN, refuse, 0, 0));
    }
    program.push(step(RETURN, refuse, 0, 0));
    program
}

fn done(status: libc::c_long) -> io::Result<()> {
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Closes every descriptor but the first three. A library in the parent may
/// have opened one without `O_CLOEXEC`.
#[expect(unsafe_code, reason = "Linux descriptor call (D850)")]
pub(super) fn close_others() -> io::Result<()> {
    // SAFETY: the process has just started and owns no descriptor above 2;
    // what it inherited there nothing in it uses.
    done(unsafe { libc::syscall(libc::SYS_close_range, 3_u32, u32::MAX, 0_u32) })
}

#[expect(unsafe_code, reason = "Linux seccomp (D850)")]
pub(super) fn confine(threads: bool) -> io::Result<()> {
    // SAFETY: the call takes numbers only. Another process of the user can
    // then neither trace this one nor read its memory.
    done(unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) }.into())?;
    // SAFETY: as above. A filter needs it, and it holds for good.
    done(unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) }.into())?;
    let mut steps = filter(threads);
    let program = libc::sock_fprog {
        len: u16::try_from(steps.len()).map_err(|_too_long| io::ErrorKind::InvalidInput)?,
        filter: steps.as_mut_ptr(),
    };
    // SAFETY: `program` names `steps`, whole, and both outlive the call,
    // which copies them. `TSYNC` puts the filter on every thread; where one
    // cannot take it, the call gives that thread's number.
    done(unsafe {
        libc::syscall(
            libc::SYS_seccomp,
            libc::SECCOMP_SET_MODE_FILTER,
            libc::SECCOMP_FILTER_FLAG_TSYNC,
            &raw const program,
        )
    })
}

/// Whether a byte of the memory of `pid` can be read. The address is this
/// process's own: the attempt fails for a lack of permission before it
/// matters, and with `EFAULT` once permission was given.
#[expect(unsafe_code, reason = "Linux cross-process read (D850)")]
pub(super) fn reads_memory(pid: libc::pid_t) -> bool {
    let mut byte = 0_u8;
    let ours = libc::iovec {
        iov_base: (&raw mut byte).cast(),
        iov_len: 1,
    };
    let theirs = libc::iovec {
        iov_base: std::ptr::dangling_mut::<u8>().cast(),
        iov_len: 1,
    };
    // SAFETY: `ours` names one writable byte. `theirs` is an address in the
    // other process, which the kernel checks there.
    let read = unsafe { libc::process_vm_readv(pid, &raw const ours, 1, &raw const theirs, 1, 0) };
    read >= 0 || io::Error::last_os_error().raw_os_error() == Some(libc::EFAULT)
}
