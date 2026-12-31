#!/usr/bin/env python3
# 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
"""从 tools/zd-sv/smoke-policy.sh 静态解析 check 名称，逐项分类为
M2（决策由 zd_sv::policy/util 承担，语料已覆盖）或 GLUE（M3+ 引擎接线层，
本阶段只登记不改语义），输出 smoke-policy-mapping.txt 并打印读数。
用法：python3 tools/zd-sv/diff/gen-policy-mapping.py [smoke-policy.sh 路径]
"""
import pathlib
import re
import sys

VARIANT_LABELS = [
    "self_dot", "self_dblslash", "self_trailing", "thread_self_dot",
    "thread_self_plain", "own_pid_dot", "own_pid_plain", "dirfd_dot", "dirfd_plain",
]


def collect_names(text: str) -> list[str]:
    names: list[str] = []
    # 字面 check("name", ...) —— 排除循环模板串（前缀拼接以 _ 结尾、含 % 格式符）
    for m in re.finditer(r'check\("([^"]+)"', text):
        name = m.group(1)
        if name.endswith("_") or "%" in name:
            continue
        names.append(name)
    # 循环生成
    for p in ("/proc/self/status", "/proc/self/maps", "/proc/self/comm",
              "/proc/cpuinfo", "/proc/meminfo"):
        names.append("proc_read_" + p.strip("/").replace("/", "_"))
    for p in ("/proc/self/mounts", "/proc/self/mountinfo", "/proc/self/mountstats",
              "/proc/self/smaps", "/proc/self/numa_maps", "/proc/self/pagemap",
              "/proc/self/mem", "/proc/version", "/proc/uptime",
              "/proc/sys/kernel/hostname"):
        names.append("proc_hide_" + p.strip("/").replace("/", "_"))
    for p in ("/sys/kernel/osrelease", "/sys/kernel/uevent_seqnum",
              "/sys/class/net/lo/address", "/sys/devices/system/cpu/vulnerabilities"):
        names.append("sys_hide_" + p.strip("/").replace("/", "_"))
    for target in ("rootfs", "bind"):
        for lab in VARIANT_LABELS:
            names.append(f"proc_fd_var_{target}_readlink_{lab}")
    for target in ("rootfs", "bind"):
        for api in ("open", "openat2"):
            names.append(f"proc_fd_var_{target}_{api}_variants")
    for obj in ("socket", "pipe", "memfd"):
        names.append(f"proc_fd_var_{obj}_readlink_variants")
        names.append(f"proc_fd_var_{obj}_reopen_enxio_variants")
    return names


# 每项：M2 决策（函数:输入:期望）或 GLUE（M3+ 引擎接线层）
M2 = {
    "proc_root_open_denied": "proc_suffix_allowed('')=0 → bind 根隐藏",
    "proc_root_list_denied": "proc_suffix_allowed('')=0",
    "proc_pid1_cmdline_denied": "proc_suffix_allowed('/1/cmdline')=0（pid≠own）",
    "proc_pid1_stat_denied": "proc_suffix_allowed('/1')=0",
    "proc_read_proc_self_status": "proc_suffix_allowed('/self/status')=1",
    "proc_read_proc_self_maps": "proc_suffix_allowed('/self/maps')=1",
    "proc_read_proc_self_comm": "proc_suffix_allowed('/self/comm')=1",
    "proc_read_proc_cpuinfo": "proc_suffix_allowed('/cpuinfo')=1",
    "proc_read_proc_meminfo": "proc_suffix_allowed('/meminfo')=1",
    "proc_self_task_list": "proc_suffix_allowed('/self/task')=1",
    "proc_self_stat_allowed": "proc_suffix_allowed('/self')=1",
    "proc_self_root_stays_guest": "proc_suffix_allowed('/self/root')=1（深层 /self/root/... 策略层=0，由 M3+ 虚拟视图钳制解析，见 GLUE 注记）",
    "proc_self_fd_readlink": "proc_suffix_allowed('/self/fd')=1",
    "proc_hide_proc_self_mounts": "proc_suffix_allowed('/self/mounts')=0",
    "proc_hide_proc_self_mountinfo": "proc_suffix_allowed('/self/mountinfo')=0",
    "proc_hide_proc_self_mountstats": "proc_suffix_allowed('/self/mountstats')=0",
    "proc_hide_proc_self_smaps": "proc_suffix_allowed('/self/smaps')=0",
    "proc_hide_proc_self_numa_maps": "proc_suffix_allowed('/self/numa_maps')=0",
    "proc_hide_proc_self_pagemap": "proc_suffix_allowed('/self/pagemap')=0",
    "proc_hide_proc_self_mem": "proc_suffix_allowed('/self/mem')=0",
    "proc_hide_proc_version": "proc_suffix_allowed('/version')=0",
    "proc_hide_proc_uptime": "proc_suffix_allowed('/uptime')=0",
    "proc_hide_proc_sys_kernel_hostname": "proc_suffix_allowed('/sys/kernel/hostname')=0",
    "proc_self_exe_readlink_guest": "proc_suffix_allowed('/self/exe')=1",
    "proc_self_root_readlink_root": "proc_suffix_allowed('/self/root')=1",
    "proc_comm_write_open_denied": "open_flags_need_write(O_WRONLY)=1 + suf('/self/comm')=1 → 受保护写拒",
    "proc_status_write_open_denied": "open_flags_need_write(O_WRONLY)=1 + suf('/self/status')=1",
    "proc_status_truncate_denied": "policy_guest_path_protected('/proc/self/status')=1（变更类拒）",
    "proc_status_unlink_denied": "policy_guest_path_protected=1",
    "proc_status_mkdir_denied": "policy_guest_path_protected=1",
    "proc_status_rename_denied": "policy_guest_path_protected=1",
    "proc_status_symlink_denied": "policy_guest_path_protected=1",
    "proc_status_chmod_denied": "policy_guest_path_protected=1",
    "proc_status_xattr_denied": "policy_guest_path_protected=1",
    "proc_openat2_read_allowed": "open_flags_need_write(O_RDONLY)=0 + suf('/self/status')=1",
    "proc_openat2_write_denied": "open_flags_need_write(O_WRONLY)=1",
    "chdir_proc_self_denied": "policy_guest_path_protected('/proc/self')=1（chdir trap 拒绝）",
    "chdir_sys_denied": "policy_guest_path_protected('/sys')=1",
    "fchdir_proc_task_denied": "policy_guest_path_protected('/proc/self/task')=1",
    "openat_rel_hide_mounts": "解析(M3+)后 suf('/self/mounts')=0 → 隐藏",
    "sys_root_open_denied": "sys_suffix_allowed('')=0",
    "sys_root_list_denied": "sys_suffix_allowed('')=0",
    "sys_cpu_dir_list_denied": "sys_suffix_allowed('/devices/system/cpu')=0",
    "sys_hide_sys_kernel_osrelease": "sys_suffix_allowed('/kernel/osrelease')=0",
    "sys_hide_sys_kernel_uevent_seqnum": "sys_suffix_allowed('/kernel/uevent_seqnum')=0",
    "sys_hide_sys_class_net_lo_address": "sys_suffix_allowed('/class/net/lo/address')=0",
    "sys_hide_sys_devices_system_cpu_vulnerabilities": "sys_suffix_allowed('/devices/system/cpu/vulnerabilities')=0",
    "sys_cpu_online_allowed": "sys_suffix_allowed('/devices/system/cpu/online')=1",
    "sys_cpu_online_write_denied": "sys_suffix_allowed(online)=1 + open_flags_need_write=1",
    "sys_kernel_write_denied": "sys_suffix_allowed('/kernel/uevent_seqnum')=0 → 隐藏",
    "proc_fd_view_internal_900_readlink_denied": "suf('/self/fd/900')：fd 视图层 ENOENT（fd 非 guest fd）",
    "proc_fd_view_internal_900_open_denied": "同上",
    "proc_fd_view_maps_still_readable": "proc_suffix_allowed('/self/maps')=1",
    "proc_fd_view_maps_still_readonly": "open_flags_need_write(O_WRONLY)=1 + suf('/self/maps')=1",
    "proc_fd_var_internal_900_denied": "变体形态解析(M3+)后 suf('/self/fd/900') 决策同规范路径",
    "proc_fd_var_closed_denied": "同上（closed fd → fd 视图层 ENOENT）",
    "proc_fd_var_excl_eacces": "policy_guest_path_protected('/proc/self/fd')=1 + O_CREAT|O_EXCL 写标志 → EACCES 优先",
}
GLUE = {
    "proc_self_root_stays_guest": "深层读取由 /proc/self/root 虚拟视图钳制（M3+）",
    "proc_self_exe_readlink_guest": "exe 虚拟链路回译（M3+ proc_virtual_link_target_at）",
    "proc_fd_view_rootfs_readlink": "fd 虚拟 readlink 回译（M3+）",
    "proc_fd_view_rootfs_reopen": "magic-link reopen 重解析（M3+）",
    "proc_fd_view_openat2_rootfs_allowed": "openat2 跟随 magic-link（M3+）",
    "proc_fd_view_bind_readlink": "bind fd 视图回译（M3+）",
    "proc_fd_view_bind_reopen": "M3+",
    "proc_fd_view_deleted_suffix": "\" (deleted)\" 后缀回译（M3+）",
    "proc_fd_view_socket_readlink": "非路径 fd 保留内核串（M3+）",
    "proc_fd_view_socket_reopen_enxio": "非路径 reopen ENXIO（M3+）",
    "proc_fd_view_pipe_readlink": "M3+",
    "proc_fd_view_pipe_reopen_enxio": "M3+",
    "proc_fd_view_memfd_readlink": "M3+",
    "proc_fd_view_memfd_reopen_enxio": "M3+（memfd reopen ENXIO）",
    "proc_fd_var_nofollow_eloop": "O_NOFOLLOW 遇 magic-link ELOOP（M3+ 解析层）",
}
for lab in VARIANT_LABELS:
    GLUE[f"proc_fd_var_rootfs_readlink_{lab}"] = "变体路径形态解析（M3+）；策略层决策已覆盖"
    GLUE[f"proc_fd_var_bind_readlink_{lab}"] = "变体路径形态解析（M3+）"
for target in ("rootfs", "bind"):
    for api in ("open", "openat2"):
        GLUE[f"proc_fd_var_{target}_{api}_variants"] = "变体形态 open/openat2 解析（M3+）"
for obj in ("socket", "pipe", "memfd"):
    GLUE[f"proc_fd_var_{obj}_readlink_variants"] = "变体形态 readlink 解析（M3+）"
    GLUE[f"proc_fd_var_{obj}_reopen_enxio_variants"] = "变体形态 reopen ENXIO（M3+）"


def main() -> int:
    script = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else
                          "tools/zd-sv/smoke-policy.sh")
    text = script.read_text(encoding="utf-8")
    names = collect_names(text)
    seen: list[str] = []
    for n in names:
        if n not in seen:
            seen.append(n)
    lines = ["# smoke-policy.sh 检查项 → M2 归属映射（gen-policy-mapping.py 生成）",
             "# 格式：name\tCLASS\t说明\t对应语料（m2 差分语料 policy-corpus.txt 覆盖）"]
    m2 = glue = unclassified = 0
    for n in seen:
        if n in M2 and n not in GLUE:
            lines.append(f"{n}\tM2\t{M2[n]}\tyes")
            m2 += 1
        elif n in GLUE:
            lines.append(f"{n}\tGLUE\t{GLUE[n]}\t-")
            glue += 1
        else:
            lines.append(f"{n}\tUNCLASSIFIED\t\t-")
            unclassified += 1
    out = pathlib.Path("tools/zd-sv/diff/smoke-policy-mapping.txt")
    out.write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"SMOKE_POLICY_CHECKS_TOTAL={len(seen)}")
    print(f"SMOKE_POLICY_M2_COVERED={m2}")
    print(f"SMOKE_POLICY_GLUE={glue}")
    print(f"SMOKE_POLICY_UNCLASSIFIED={unclassified}")
    return 0 if unclassified == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
