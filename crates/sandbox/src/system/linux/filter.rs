//! System calls that no tool needs and that reach deep into the kernel.
//!
//! The list refuses instead of allowing, because the programs are not known in advance. The
//! namespaces and Landlock carry the isolation. This makes the kernel behind them smaller.

use std::collections::BTreeMap;

use seccompiler::{
    BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter,
    SeccompRule, TargetArch,
};

const REFUSED: &[libc::c_long] = &[
    libc::SYS_acct,
    libc::SYS_add_key,
    libc::SYS_bpf,
    libc::SYS_chroot,
    libc::SYS_clock_adjtime,
    libc::SYS_clock_settime,
    libc::SYS_delete_module,
    libc::SYS_fanotify_init,
    libc::SYS_finit_module,
    libc::SYS_fsconfig,
    libc::SYS_fsmount,
    libc::SYS_fsopen,
    libc::SYS_fspick,
    libc::SYS_init_module,
    libc::SYS_io_uring_enter,
    libc::SYS_io_uring_register,
    libc::SYS_io_uring_setup,
    libc::SYS_kcmp,
    libc::SYS_kexec_file_load,
    libc::SYS_kexec_load,
    libc::SYS_keyctl,
    // Memory without a mapping would not be counted.
    libc::SYS_memfd_create,
    libc::SYS_memfd_secret,
    libc::SYS_mount,
    libc::SYS_mount_setattr,
    libc::SYS_move_mount,
    libc::SYS_msgget,
    libc::SYS_name_to_handle_at,
    libc::SYS_open_by_handle_at,
    libc::SYS_open_tree,
    libc::SYS_perf_event_open,
    libc::SYS_personality,
    libc::SYS_pidfd_getfd,
    libc::SYS_pivot_root,
    libc::SYS_process_madvise,
    libc::SYS_process_vm_readv,
    libc::SYS_process_vm_writev,
    libc::SYS_ptrace,
    libc::SYS_quotactl,
    libc::SYS_reboot,
    libc::SYS_request_key,
    libc::SYS_semget,
    libc::SYS_setdomainname,
    libc::SYS_sethostname,
    libc::SYS_setns,
    libc::SYS_settimeofday,
    libc::SYS_shmget,
    libc::SYS_swapoff,
    libc::SYS_swapon,
    libc::SYS_syslog,
    libc::SYS_umount2,
    libc::SYS_unshare,
    libc::SYS_userfaultfd,
    libc::SYS_vhangup,
];

/// The only kinds of socket that make sense in the namespace. `AF_VSOCK` in particular would
/// lead to the host of a virtual machine and ignores network namespaces.
const SOCKETS: [libc::c_int; 4] = [
    libc::AF_UNIX,
    libc::AF_INET,
    libc::AF_INET6,
    libc::AF_NETLINK,
];

/// The second table of numbers that some x86-64 kernels accept for the same calls.
#[cfg(target_arch = "x86_64")]
const OTHER_NUMBERS: Option<libc::c_long> = Some(0x4000_0000);
#[cfg(not(target_arch = "x86_64"))]
const OTHER_NUMBERS: Option<libc::c_long> = None;

type Rules = BTreeMap<libc::c_long, Vec<SeccompRule>>;

fn add(rules: &mut Rules, call: libc::c_long, when: &[SeccompRule]) {
    rules.insert(call, when.to_vec());
    if let Some(offset) = OTHER_NUMBERS {
        rules.insert(call | offset, when.to_vec());
    }
}

fn argument(
    index: u8,
    size: SeccompCmpArgLen,
    operator: SeccompCmpOp,
    value: u64,
) -> Result<SeccompCondition, seccompiler::Error> {
    Ok(SeccompCondition::new(index, size, operator, value)?)
}

fn build(rules: Rules, answer: libc::c_int) -> Result<BpfProgram, seccompiler::Error> {
    let architecture: TargetArch = std::env::consts::ARCH.try_into()?;
    let filter = SeccompFilter::new(
        rules,
        SeccompAction::Allow,
        SeccompAction::Errno(answer.unsigned_abs()),
        architecture,
    )?;
    Ok(filter.try_into()?)
}

/// Built before the program is started, applied right before it runs.
///
/// With `is_alone`, the program may start threads and no other process.
pub(super) fn programs(is_alone: bool) -> Result<[BpfProgram; 2], seccompiler::Error> {
    let mut rules = Rules::new();
    for call in REFUSED {
        add(&mut rules, *call, &[]);
    }
    let new_namespaces = [
        libc::CLONE_NEWCGROUP,
        libc::CLONE_NEWIPC,
        libc::CLONE_NEWNET,
        libc::CLONE_NEWNS,
        libc::CLONE_NEWPID,
        libc::CLONE_NEWUSER,
        libc::CLONE_NEWUTS,
    ];
    let mut clone = Vec::new();
    for flag in new_namespaces {
        let flag = u64::from(flag.unsigned_abs());
        clone.push(SeccompRule::new(vec![argument(
            0,
            SeccompCmpArgLen::Qword,
            SeccompCmpOp::MaskedEq(flag),
            flag,
        )?])?);
    }
    if is_alone {
        let thread = u64::from(libc::CLONE_THREAD.unsigned_abs());
        clone.push(SeccompRule::new(vec![argument(
            0,
            SeccompCmpArgLen::Qword,
            SeccompCmpOp::MaskedEq(thread),
            0,
        )?])?);
        #[cfg(target_arch = "x86_64")]
        for call in [libc::SYS_fork, libc::SYS_vfork] {
            add(&mut rules, call, &[]);
        }
    }
    add(&mut rules, libc::SYS_clone, &clone);

    let mut others = Vec::new();
    for kind in SOCKETS {
        others.push(argument(
            0,
            SeccompCmpArgLen::Dword,
            SeccompCmpOp::Ne,
            u64::from(kind.unsigned_abs()),
        )?);
    }
    let others = [SeccompRule::new(others)?];
    add(&mut rules, libc::SYS_socket, &others);

    // Typing into the terminal of the engine.
    let mut typing = Vec::new();
    for request in [libc::TIOCSTI, libc::TIOCLINUX] {
        #[allow(
            clippy::unnecessary_cast,
            clippy::cast_lossless,
            clippy::cast_sign_loss,
            reason = "the type differs between C libraries"
        )]
        let request = request as u64;
        typing.push(SeccompRule::new(vec![argument(
            1,
            SeccompCmpArgLen::Dword,
            SeccompCmpOp::Eq,
            request,
        )?])?);
    }
    add(&mut rules, libc::SYS_ioctl, &typing);

    // Its flags lie in memory, where a filter cannot look. The C library then uses `clone`.
    let mut newer = Rules::new();
    add(&mut newer, libc::SYS_clone3, &[]);
    Ok([build(rules, libc::EPERM)?, build(newer, libc::ENOSYS)?])
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_filter_builds() {
        for is_alone in [true, false] {
            let programs = super::programs(is_alone).unwrap();
            assert!(programs.iter().all(|program| !program.is_empty()));
        }
    }
}
