# 虚径 P0-2 `/proc` 路径语义候选契约（2026-12-29）

- 状态：候选（未冻结，未合 main/proto，未 push，不构成生产准入或 proot 替换声明）
- 适用实现：`feat/zd-vpath-p0-proc-20261229`，实现提交 `5126ff460a7f2887e45ebd9c68b751180b1d240e`（基线 `a1e4ee3af342ef0d6426a2bf8958b6f25306c8fd`）
- 证据范围：App 域真机 E3（arm64 Android 17 / 4K 页，`wt-zd-vpath-p0-proc` 最终探针），不是 E4。

## 1. 生效开关

- P0-2 语义**无条件生效**，不依赖 `ZD_SV_FAKE_ROOT`；默认模式（`-0` 类）与 fake 模式均可用，均不改变 P0-1 的 fake/off 身份语义。
- 无额外环境变量开关；当无法确定 guest 可执行文件路径（`g_guest_exe` 为空，例如宿主 launcher 位于 guest rootfs/binds 之外）时，`exe` 虚拟链接 fail-closed 返回 `-ENOENT`。

## 2. 覆盖的 proc 路径形态

仅覆盖本进程以下路径；PID/TID 按宿主视角的本进程数值匹配：

| 形态 | 说明 |
|---|---|
| `/proc/self/exe`、`/proc/self/cwd`、`/proc/self/root` | 支持；`self` 经宿主解析后按 own-pid 处理 |
| `/proc/thread-self/exe`、`/proc/thread-self/cwd`、`/proc/thread-self/root` | 支持；经宿主解析为 `/proc/<own-pid>/task/<own-tid>/...` |
| `/proc/<own-pid>/{exe,cwd,root}` | 支持 |
| `/proc/<own-pid>/task/<own-tid>/{exe,cwd,root}` | 支持 |
| `/proc/self/fd/exe`、`/proc/<own-pid>/fd/exe`、`/dev/fd/exe` | 支持 `exe` 别名（`/dev/fd -> /proc/self/fd`） |

策略白名单同时只放行本单必要的 proc 子项：`status`、`maps`、`comm`、`root`、`exe`、`cwd`、`task`（自身）、`task/<own-tid>/{exe,cwd,root}`、`fd`（及 `fd/<digits>`、`fd/exe`）；未扩为完整 `/proc` 白名单，`/proc/self/auxv`、`fdinfo`、`mounts` 等仍拒绝。

## 3. 语义定义

### 3.1 `exe`

- `readlink`/`readlinkat` 返回**当前 guest 可执行文件的 guest 绝对路径**，不返回宿主 tracer/loader 路径，不泄露宿主根目录。
- 路径来源：exec 成功前从待执行 fd 的宿主 `/proc/self/fd/<fd>` 路径经 guest rootfs/bind 映射得到，并仅在 exec 成功后提交；直接以 `LD_PRELOAD` 启动时，构造函数仅在宿主 `/proc/self/exe` 可映射进 guest rootfs/binds 时 seed，否则留空 fail-closed。
- `open`/`stat` 跟随 `/proc/self/exe` 等虚拟链接时解析到该 guest 可执行文件；`execve("/proc/self/exe")`、`/proc/thread-self/exe`、`/proc/<own-pid>/exe` 执行 guest 自身可执行文件，不执行宿主 `zd_sv`/loader；`/dev/fd/exe` 等价。
- 不追踪执行文件被 rename/unlink 后的 `" (deleted)"` 后缀或 inode 回查；此为本候选已知未覆盖范围。

### 3.2 `cwd`

- 返回 guest 当前工作目录（物理路径映回 guest）；当宿主 getcwd 不可用或不在 guest rootfs/binds 内时，回退为追踪的 guest cwd，再回退 `/`。
- 对 `/proc/self/cwd/...` 的路径解析重锚到 guest cwd；`..` 不得逃逸 guest 根/bind 边界（如 `/proc/self/cwd/../marker` 解析到 guest cwd 父目录下的 marker）。

### 3.3 `root`

- `readlink` 恒返回 guest 根 `/`（与生产 tracer 的 guest root 口径一致）。
- `/proc/self/root/...` 路径解析被钳制在 guest root；`/proc/self/root/../../..` 等不得越出 guest 根；`chdir /proc/self/root/usr` 后物理 getcwd 为 `/usr`；`/proc/self/root` 下访问宿主绝对路径（即使带宿主根前缀）拒绝或仍解析在 guest 根内，不能逃逸。

### 3.4 readlink / readlinkat 错误语义

| 条件 | 返回 |
|---|---|
| 正常短缓冲 | 返回实际拷贝字节数（`min(target_len, bufsiz)`），不补 NUL，不写 buffer 尾字节 |
| 刚好/更大缓冲 | 返回目标长度，不额外写入；大缓冲尾部哨兵不被改写 |
| `bufsiz == 0` | `-EINVAL`（含 `buf == NULL, bufsiz == 0` 的情况） |
| `buf == NULL` 且 `bufsiz > 0` | `-EFAULT` |
| 坏用户指针（写缓冲时） | `-EFAULT` |
| 目标内部超出内部容量/路径超长 | `-ENAMETOOLONG` |
| guest exe 缺失（未初始化或映射不到 guest） | `-ENOENT` |
| 其他 PID、同进程其他 tid | 识别为 proc 虚拟域后 fail-closed `-ENOENT`，不回落宿主 readlink |
| 未知/未放行 proc 叶子或路径 | 明确失败（按既有策略返回 `-ENOENT`/错误），不伪造成功、不泄露宿主路径 |

## 4. 未覆盖 / 不做（本候选边界）

- 其他 guest PID 的 `exe/cwd/root`；同进程非 own-tid 的 `task/<tid>` 虚拟链接（均 fail-closed）。
- 完整 `/proc` 白名单（P1-5）、`/proc/self/auxv`、`fdinfo`、`mounts`、`/proc/meminfo`、hostname、`/sys` 扩展。
- `openat2` 的 `RESOLVE_IN_ROOT` / `RESOLVE_BENEATH` 组合专项验证（未作为本单用例实测；不宣称等价）。
- 动态 UID/GID（P0-1 后续）、argv-layout/libuv（P0-4）、生产 launch/session/vPTY、seccomp 外层过滤、E4 端到端生产接入。
- 不复制 Zdroid/proot 实现；不引入第三方依赖；不宣称可替换 proot 或已满足生产完整 procfs 等价。