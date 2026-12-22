// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//!
//! `GitAccel` 文件落地与包装器生成（T13 阶段 2 起文件读写/权限位也收口到 Rust）。
//! 镜像链唯一真源在 `runtime_policy`；Kotlin 只保留薄入口。

use std::fs;
use std::path::Path;

use crate::runtime_policy::{DOWNLOAD_CHAIN, GIT_CHAIN};

pub const BEGIN: &str = "# >>> zhengdao git accel >>>";
pub const END: &str = "# <<< zhengdao git accel <<<";
pub const WRAPPER_MARK: &str = "# zhengdao git accel wrapper";
pub const WRAPPER_REL_PATH: &str = "usr/local/bin/git";
pub const LOG_PATH: &str = "/root/.zz-git-accel.log";

/// 历史镜像前缀（只用于清理旧 `insteadOf` 段，不用于提速）。
pub const LEGACY_MIRROR_PREFIXES: [&str; 3] = [
    "https://hk.gh-proxy.com/",
    "https://hub.gitmirror.com/",
    "https://gh.llkk.cc/",
];

/// 当前与历史镜像前缀全集（下载链 + git 链 + 旧前缀，按出现顺序去重）。
pub fn known_mirror_prefixes() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in DOWNLOAD_CHAIN
        .iter()
        .chain(GIT_CHAIN.iter())
        .chain(LEGACY_MIRROR_PREFIXES.iter())
    {
        if !out.iter().any(|x| x == p) {
            out.push((*p).to_string());
        }
    }
    out
}

pub fn default_git_mirrors() -> String {
    GIT_CHAIN.join(" ")
}

fn managed_section() -> String {
    format!(
        "{BEGIN}\n\
# 本段由证道 App 生成（2026-10-11），请勿手改：每次开终端会按内容比对重写。\n\
# 要恢复原状：删掉本段（含 BEGIN/END 两行）与 /usr/local/bin/git 即可。\n\
# 这里**故意没有** url.insteadOf —— 镜像由 /usr/local/bin/git 包装器只对\n\
# clone/fetch/pull/ls-remote/submodule/archive 临时注入，push 永远直连 github.com。\n\
[http]\n\
\tversion = HTTP/1.1\n\
\tlowSpeedLimit = 1000\n\
\tlowSpeedTime = 120\n\
\tpostBuffer = 524288000\n\
[protocol]\n\
\tversion = 2\n\
[fetch]\n\
\tparallel = 4\n\
\tfsckObjects = true\n\
[transfer]\n\
\tfsckObjects = true\n\
[submodule]\n\
\tfetchJobs = 4\n\
{END}"
    )
}

fn drop_managed_section(text: &str) -> String {
    if !text.contains(BEGIN) {
        return text.to_string();
    }
    let mut out = String::new();
    let mut skipping = false;
    for line in text.split('\n') {
        let t = line.trim();
        if t == BEGIN {
            skipping = true;
        } else if t == END {
            skipping = false;
        } else if !skipping {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

fn mirror_prefix_of(header: &str, known: &[String]) -> Option<String> {
    let lower = header.to_ascii_lowercase();
    if !lower.starts_with("[url ") || !header.ends_with(']') {
        return None;
    }
    let start = header.find('"')?;
    let end = header.rfind('"')?;
    if end <= start {
        return None;
    }
    let url = &header[start + 1..end];
    known.iter().find(|p| url.starts_with(p.as_str())).cloned()
}

fn drop_legacy_mirror_sections(text: &str, known: &[String]) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out = String::new();
    let mut i = 0usize;
    while i < lines.len() {
        let is_mirror = mirror_prefix_of(lines[i].trim(), known).is_some();
        if is_mirror {
            let mut j = i + 1;
            let mut has_github = false;
            while j < lines.len() && !lines[j].trim().starts_with('[') {
                let norm: String = lines[j].replace(' ', "").trim().to_string();
                if norm.eq_ignore_ascii_case("insteadOf=https://github.com/") {
                    has_github = true;
                }
                j += 1;
            }
            if has_github {
                i = j;
                continue;
            }
        }
        out.push_str(lines[i]);
        out.push('\n');
        i += 1;
    }
    out
}

/// 返回 None 表示内容已一致、无需写盘（Kotlin 侧对应 null）。
pub fn merge_config(existing: Option<&str>, known_prefixes: &[String]) -> Option<String> {
    let original = existing.unwrap_or("").replace("\r\n", "\n");
    let kept = drop_legacy_mirror_sections(&drop_managed_section(&original), known_prefixes);
    let head = if kept.trim().is_empty() {
        String::new()
    } else {
        format!("{}\n", kept.trim_end())
    };
    let merged = format!("{head}{}\n", managed_section());
    if merged == original { None } else { Some(merged) }
}

const WRAPPER_TEMPLATE: &str = r#"#!/bin/sh
# zhengdao git accel wrapper
# 由证道 App 生成（2026-10-11）。删掉本文件即恢复系统 git；正文每次开终端按内容比对重写。
# 只给「取数」类子命令临时注入国内镜像；push 等写操作**永远**直连真实 git。
# 开关：ZZ_NO_GIT_WRAPPER=1 完全绕过；ZZ_GIT_DIRECT=1 只直连；ZZ_GIT_MIRROR_RETRIES=N 改重试次数。
# 超时：fetch/pull 每源默认 90s（直连首轮 60s）、总预算 240s（Hermes update 的 git 硬超时是 300s，
#       慢在直连 33KB/s 而镜像 150KB/s 时必须在 300s 前换源）；ls-remote/archive/submodule 更短；
#       clone 总预算默认 1800s（可用 ZZ_GIT_CLONE_TIMEOUT 覆盖；也用 ZZ_GIT_TOTAL_TIMEOUT 统一覆盖）。
#       各源超时可用 ZZ_GIT_ATTEMPT_TIMEOUT / ZZ_GIT_DIRECT_TIMEOUT / ZZ_GIT_TOTAL_TIMEOUT 覆盖（秒，0=不限）。
# clone 失败保护：先在目标父目录下的临时目录 clone（避免跨文件系统 rename EXDEV），成功后原子移动到目标；
#       失败只清理自己的临时目录再换源，不再把 git 自己留下的半成品误判成用户已有目录。

REAL=""
for cand in /usr/bin/git /bin/git /usr/lib/git-core/git /usr/local/libexec/git-core/git; do
  if [ -x "$cand" ]; then REAL="$cand"; break; fi
done
if [ -z "$REAL" ]; then
  echo "zz-git: 找不到系统 git（/usr/bin/git）—— 本包装器只应存在于证道的 proot 客户机内" >&2
  exit 127
fi

LOG="__LOG_PATH__"
zz_log() {
  # 记不上账不算错误（home 没挂上时 shell 会往 stderr 喷脏话，所以先判可写）
  [ -w /root ] || return 0
  printf '%s %s\n' "$(date '+%F %T' 2>/dev/null || echo '-')" "$1" >>"$LOG" 2>/dev/null || true
}

if [ -n "${ZZ_NO_GIT_WRAPPER:-}" ]; then exec "$REAL" "$@"; fi

# 找子命令与 clone 的位置参数：跳过全局选项，以及会吃掉下一个参数的选项
# （-C <path> / -c <k=v> / --git-dir <p>，外加 clone 自己那一票带值选项）。
# ⚠️ 子命令是**第一个非选项参数**——全局选项按 git 的规矩都排在子命令之前，所以
#    `git clone --branch main URL` 里的 `main` 不会把子命令认错（那时 CMD 已是 clone）。
# ⚠️ clone 的带值选项（--branch/--depth/-o/-u/-j/--filter…）必须单独跳过，
#    否则 `git clone --branch main URL` 的 `main` 会被当成仓库地址、URL 被当成目标目录。
CMD=""
REPO=""
DEST=""
DEST_IDX=0
SKIP=0
POS=0
for arg in "$@"; do
  POS=$((POS+1))
  if [ "$SKIP" = 1 ]; then SKIP=0; continue; fi
  case "$arg" in
    -C|-c|--git-dir|--work-tree|--namespace|--exec-path|--config) SKIP=1; continue ;;
    -b|--branch|--depth|--separate-git-dir|--reference|--reference-if-able) SKIP=1; continue ;;
    -o|--origin|-u|--upload-pack|--template|-j|--jobs|--filter) SKIP=1; continue ;;
    --shallow-since|--shallow-exclude|--server-option|--bundle-uri|--revision) SKIP=1; continue ;;
    --*=*|-C?*) continue ;;
    -*) continue ;;
  esac
  if [ -z "$CMD" ]; then CMD="$arg"
  elif [ -z "$REPO" ]; then REPO="$arg"
  elif [ -z "$DEST" ]; then DEST="$arg"; DEST_IDX="$POS"
  fi
done

MIRRORS="__MIRRORS__"
case "$CMD" in
  clone|fetch|pull|ls-remote|submodule|archive) : ;;
  status|checkout|switch|restore|reset|merge|rebase|cherry-pick|revert|stash|diff|log|show|rev-list|blame|grep|cat-file|ls-files|ls-tree|read-tree|update-index|update-ref|merge-base|rev-parse|branch|tag|describe|gc|maintenance|fsck|repack|pack-objects|prune|count-objects|verify-pack|worktree|clean)
    # 本地命令在 partial clone / promisor 仓库（Hermes 是 blob:none）里也可能触发 lazy fetch；
    # 单次注入首选镜像、不重试（避免 diff 等非零退出被误判）。push 永远直连，不在此列。
    if [ -z "${ZZ_GIT_DIRECT:-}" ]; then
      _first_m="${MIRRORS%% *}"
      if [ -n "$_first_m" ]; then
        GIT_CONFIG_COUNT=1
        GIT_CONFIG_KEY_0="url.${_first_m}https://github.com/.insteadOf"
        GIT_CONFIG_VALUE_0="https://github.com/"
        export GIT_CONFIG_COUNT GIT_CONFIG_KEY_0 GIT_CONFIG_VALUE_0
      fi
    fi
    exec "$REAL" "$@"
    ;;
  *) exec "$REAL" "$@" ;;
esac

if [ -n "${ZZ_GIT_DIRECT:-}" ]; then
  zz_log "direct(forced) $CMD"
  exec "$REAL" "$@"
fi

# 单源 / 总预算超时：没有它，直连慢但没断（lowSpeedLimit 只管 <1KB/s 的僵死连接）会把
# 调用方（如 Hermes update 的 subprocess timeout=300）整个耗死，包装器永远走不到下面的镜像。
ATTEMPT_TIMEOUT="0"
DIRECT_TIMEOUT="0"
TOTAL_TIMEOUT="0"
case "$CMD" in
  fetch|pull)
    ATTEMPT_TIMEOUT="${ZZ_GIT_ATTEMPT_TIMEOUT:-90}"
    DIRECT_TIMEOUT="${ZZ_GIT_DIRECT_TIMEOUT:-60}"
    TOTAL_TIMEOUT="${ZZ_GIT_TOTAL_TIMEOUT:-240}"
    ;;
  ls-remote|archive|submodule)
    ATTEMPT_TIMEOUT="${ZZ_GIT_ATTEMPT_TIMEOUT:-60}"
    DIRECT_TIMEOUT="${ZZ_GIT_DIRECT_TIMEOUT:-30}"
    TOTAL_TIMEOUT="${ZZ_GIT_TOTAL_TIMEOUT:-120}"
    ;;
  clone)
    ATTEMPT_TIMEOUT="${ZZ_GIT_ATTEMPT_TIMEOUT:-0}"
    DIRECT_TIMEOUT="${ZZ_GIT_DIRECT_TIMEOUT:-0}"
    TOTAL_TIMEOUT="${ZZ_GIT_TOTAL_TIMEOUT:-${ZZ_GIT_CLONE_TIMEOUT:-1800}}"
    ;;
  *)
    ATTEMPT_TIMEOUT="${ZZ_GIT_ATTEMPT_TIMEOUT:-0}"
    DIRECT_TIMEOUT="${ZZ_GIT_DIRECT_TIMEOUT:-0}"
    TOTAL_TIMEOUT="${ZZ_GIT_TOTAL_TIMEOUT:-0}"
    ;;
esac
TIMEOUT_BIN=""
if [ "$ATTEMPT_TIMEOUT" != 0 ] || [ "$DIRECT_TIMEOUT" != 0 ] || [ "$TOTAL_TIMEOUT" != 0 ]; then
  command -v timeout >/dev/null 2>&1 && TIMEOUT_BIN="timeout"
fi
START=""
if [ "$TOTAL_TIMEOUT" != 0 ]; then
  _now="$(date +%s 2>/dev/null || echo '')"
  case "$_now" in ''|*[!0-9]*) : ;; *) START="$_now" ;; esac
fi

# clone 的目标目录（`git clone <repo> [<dir>]`）：显式给了 <dir> 就用它；没给就取仓库地址的末段并去掉 .git。
if [ "$CMD" = clone ] && [ -z "$DEST" ]; then
  DEST="${REPO##*/}"
  DEST="${DEST%.git}"
  DEST_IDX=0
fi
# 去掉尾部斜杠，便于判断父目录和原子移动（原参数位置仍用 DEST_IDX 重写）。
DEST_CLEAN="$DEST"
if [ "$CMD" = clone ]; then
  while [ "$DEST_CLEAN" != "/" ] && [ "${DEST_CLEAN%/}" != "$DEST_CLEAN" ]; do
    DEST_CLEAN="${DEST_CLEAN%/}"
  done
  # 目标已存在且不是空目录（或不是真实目录）：这与换不换源无关，直接交给真实 git 报错，
  # 绝不覆盖/改动用户已有内容。
  if [ -e "$DEST_CLEAN" ] || [ -L "$DEST_CLEAN" ]; then
    if [ -d "$DEST_CLEAN" ] && [ ! -L "$DEST_CLEAN" ] && [ -z "$(ls -A "$DEST_CLEAN" 2>/dev/null)" ]; then
      DEST_EMPTY_DIR=1
    else
      zz_log "dest-exists(non-empty) clone: $DEST_CLEAN"
      exec "$REAL" "$@"
    fi
  else
    DEST_EMPTY_DIR=0
  fi
fi

# clone 临时目录放在目标父目录下（同一文件系统，避免跨分区 rename 的 EXDEV）；
# 只有 clone 成功后才 rename 到目标，失败只删我们自己的临时目录。
DEST_PARENT="."
if [ "$CMD" = clone ]; then
  case "$DEST_CLEAN" in
    */*) DEST_PARENT="${DEST_CLEAN%/*}"; [ -n "$DEST_PARENT" ] || DEST_PARENT="/" ;;
  esac
fi

make_clone_tmp() {
  CLONE_TMP=""
  if [ ! -d "$DEST_PARENT" ] || [ ! -w "$DEST_PARENT" ]; then
    return 1
  fi
  if command -v mktemp >/dev/null 2>&1; then
    CLONE_TMP="$(mktemp -d "$DEST_PARENT/.zhengdao-clone.XXXXXX" 2>/dev/null)" || CLONE_TMP=""
  fi
  if [ -z "$CLONE_TMP" ]; then
    _n=0
    while [ "$_n" -lt 64 ]; do
      _cand="$DEST_PARENT/.zhengdao-clone.$$.$_n"
      if mkdir "$_cand" 2>/dev/null; then CLONE_TMP="$_cand"; break; fi
      _n=$((_n+1))
    done
  fi
  [ -n "$CLONE_TMP" ]
}

cleanup_clone_tmp() {
  [ -n "$1" ] || return 0
  case "$1" in
    "$DEST_PARENT"/.zhengdao-clone.*)
      if [ -d "$1" ] && [ ! -L "$1" ]; then rm -rf -- "$1" 2>/dev/null || true; fi
      ;;
  esac
}

run_git_attempt() {
  if [ "$CMD" = clone ]; then
    if ! make_clone_tmp; then
      echo "zz-git: 无法在目标父目录 $DEST_PARENT 创建 clone 临时目录" >&2
      return 97
    fi
    # 把本函数位置参数里的 clone 目标位置换成临时目录；没显式给目标就追加到末尾。
    REWRITTEN=""
    _i=0
    for _a in "$@"; do
      _i=$((_i+1))
      if [ "$DEST_IDX" != 0 ] && [ "$_i" = "$DEST_IDX" ]; then
        _a="$CLONE_TMP"
      fi
      _esc=$(printf '%s' "$_a" | sed "s/'/'\\\\''/g")
      REWRITTEN="$REWRITTEN '$_esc'"
    done
    if [ "$DEST_IDX" = 0 ]; then
      _esc=$(printf '%s' "$CLONE_TMP" | sed "s/'/'\\\\''/g")
      REWRITTEN="$REWRITTEN '$_esc'"
    fi
    eval "set -- $REWRITTEN"
  fi
  if [ -n "$TIMEOUT_BIN" ] && [ "$CAP" != 0 ]; then
    "$TIMEOUT_BIN" -k 5 "$CAP" "$REAL" "$@"
  else
    "$REAL" "$@"
  fi
}

# 成功后的发布：目标原本是空目录时先 rmdir（不覆盖并发写入），再把临时目录 rename 到目标；
# 临时目录就在父目录下，同一文件系统内 rename 是原子的。
publish_clone() {
  _tmp="$1"; _dst="$2"
  if [ "$DEST_EMPTY_DIR" = 1 ]; then
    if ! rmdir "$_dst" 2>/dev/null; then
      echo "zz-git: clone 成功但目标目录 $_dst 已不再为空，未覆盖；结果保留在 $_tmp" >&2
      return 1
    fi
  fi
  if mv "$_tmp" "$_dst" 2>/dev/null; then
    return 0
  fi
  echo "zz-git: clone 成功但原子移动到 $_dst 失败；结果保留在 $_tmp" >&2
  return 1
}

RETRIES="${ZZ_GIT_MIRROR_RETRIES:-2}"
LIST="-"
for m in $MIRRORS; do
  n=0
  while [ "$n" -lt "$RETRIES" ]; do
    LIST="$LIST $m"
    n=$((n+1))
  done
done

CODE=1
for src in $LIST; do
  if [ "$src" = "-" ]; then
    unset GIT_CONFIG_COUNT GIT_CONFIG_KEY_0 GIT_CONFIG_VALUE_0
    zz_log "direct: $CMD"
  else
    GIT_CONFIG_COUNT=1
    GIT_CONFIG_KEY_0="url.${src}https://github.com/.insteadOf"
    GIT_CONFIG_VALUE_0="https://github.com/"
    export GIT_CONFIG_COUNT GIT_CONFIG_KEY_0 GIT_CONFIG_VALUE_0
    zz_log "mirror ${src}: $CMD"
  fi
  CAP="$ATTEMPT_TIMEOUT"
  if [ "$src" = "-" ] && [ "$DIRECT_TIMEOUT" != 0 ]; then CAP="$DIRECT_TIMEOUT"; fi
  if [ -n "$START" ] && [ "$TOTAL_TIMEOUT" != 0 ]; then
    _now="$(date +%s 2>/dev/null || echo '')"
    case "$_now" in
      ''|*[!0-9]*) : ;;
      *)
        ELAPSED=$((_now - START))
        REMAIN=$((TOTAL_TIMEOUT - ELAPSED))
        if [ "$REMAIN" -le 5 ]; then
          zz_log "budget exhausted (${ELAPSED}s/${TOTAL_TIMEOUT}s) $CMD"
          CODE=124
          break
        fi
        if [ "$CAP" = 0 ] || [ "$CAP" -gt "$REMAIN" ]; then CAP="$REMAIN"; fi
        ;;
    esac
  fi
  run_git_attempt "$@"
  CODE=$?
  if [ "$CODE" = 0 ]; then
    if [ "$CMD" = clone ]; then
      if publish_clone "$CLONE_TMP" "$DEST_CLEAN"; then exit 0; fi
      exit 1
    fi
    exit 0
  fi
  if [ "$CODE" = 124 ] || [ "$CODE" = 137 ]; then
    zz_log "timeout(${CAP}s) ${src}"
  else
    zz_log "fail($CODE) ${src}"
  fi
  if [ "$CMD" = clone ]; then
    # 只清理本轮自己创建的临时目录，随后继续换下一个源（不再被失败残留阻断）。
    cleanup_clone_tmp "$CLONE_TMP"
    if [ "$CODE" = 97 ]; then
      echo "zz-git: 目标父目录 $DEST_PARENT 不可写或不支持创建临时目录，无法安全 clone。" >&2
      exit 1
    fi
  fi
done

if [ "$CODE" = 124 ]; then
  echo "zz-git: $CMD 在超时预算内没完成（最近一次退出码 124）。" >&2
  echo "        看尝试记录：tail -n 20 $LOG" >&2
  echo "        放宽/只走直连：ZZ_GIT_TOTAL_TIMEOUT=0 ZZ_GIT_DIRECT=1 git $CMD …" >&2
  exit "$CODE"
fi
echo "zz-git: 直连与镜像都失败了（最后退出码 $CODE）。" >&2
echo "        看尝试记录：tail -n 20 $LOG" >&2
echo "        只走直连：ZZ_GIT_DIRECT=1 git $CMD …" >&2
exit "$CODE""#;

pub fn wrapper_script(mirrors: &str, log_path: &str) -> String {
    WRAPPER_TEMPLATE
        .replace("__LOG_PATH__", log_path)
        .replace("__MIRRORS__", mirrors)
}

#[cfg(unix)]
pub(crate) fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
pub(crate) fn is_executable(path: &Path) -> bool {
    fs::metadata(path).map(|m| m.is_file()).unwrap_or(false)
}

#[cfg(unix)]
fn make_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    let mode = meta.permissions().mode();
    fs::set_permissions(path, fs::Permissions::from_mode(mode | 0o111))
        .map_err(|e| e.to_string())
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> Result<(), String> {
    Ok(())
}

/// 落盘：`<home>/.gitconfig`（按内容比对）＋ `<rootfs>/usr/local/bin/git`（包装器）。
/// 返回动作列表（幂等时为空）；错误语义与原 Kotlin 一致（写失败向上返回）。
pub fn apply(rootfs: &Path, home: &Path) -> Result<Vec<String>, String> {
    let mut actions: Vec<String> = Vec::new();
    let gitconfig = home.join(".gitconfig");
    let existing = if gitconfig.is_file() {
        fs::read_to_string(&gitconfig).ok()
    } else {
        None
    };
    if let Some(merged) = merge_config(existing.as_deref(), &known_mirror_prefixes()) {
        if let Some(p) = gitconfig.parent() {
            let _ = fs::create_dir_all(p);
        }
        fs::write(&gitconfig, merged).map_err(|e| e.to_string())?;
        actions.push(if existing.is_none() {
            format!("git 加固配置已写入（{}）", gitconfig.display())
        } else {
            format!(
                "git 配置已更新（清掉旧镜像段 + 加固键，{}）",
                gitconfig.display()
            )
        });
    }

    let wrapper = rootfs.join(WRAPPER_REL_PATH);
    let want = wrapper_script(&default_git_mirrors(), LOG_PATH);
    let current = if wrapper.is_file() {
        fs::read_to_string(&wrapper).ok()
    } else {
        None
    };
    match current {
        None => {
            let parent_ok = wrapper
                .parent()
                .map(|p| p.is_dir() || fs::create_dir_all(p).is_ok())
                .unwrap_or(false);
            if parent_ok {
                fs::write(&wrapper, want).map_err(|e| e.to_string())?;
                make_executable(&wrapper)?;
                actions.push(format!("git 加速包装器已就绪（/{WRAPPER_REL_PATH}）"));
            }
        }
        Some(cur) if !cur.contains(WRAPPER_MARK) => {
            actions.push(format!(
                "警告：/{WRAPPER_REL_PATH} 已存在且不是证道的包装器，拒绝覆盖"
            ));
        }
        Some(cur) => {
            if cur != want || !is_executable(&wrapper) {
                fs::write(&wrapper, want).map_err(|e| e.to_string())?;
                make_executable(&wrapper)?;
                actions.push(format!("git 加速包装器已更新（/{WRAPPER_REL_PATH}）"));
            }
        }
    }
    Ok(actions)
}

pub fn dispatch(
    op: &str,
    a: Option<&str>,
    b: Option<&str>,
    _c: Option<&str>,
    _d: Option<&str>,
) -> Option<Result<String, String>> {
    Some(match op {
        "gitaccel.merge_config" => {
            let known: Vec<String> = match b.filter(|s| !s.is_empty()) {
                Some(raw) => raw
                    .split('\n')
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .collect(),
                None => known_mirror_prefixes(),
            };
            Ok(merge_config(a, &known).unwrap_or_default())
        }
        "gitaccel.wrapper_script" => {
            let mirrors = match a.filter(|s| !s.is_empty()) {
                Some(s) => s.to_string(),
                None => default_git_mirrors(),
            };
            let log_path = b.filter(|s| !s.is_empty()).unwrap_or(LOG_PATH);
            Ok(wrapper_script(&mirrors, log_path))
        }
        "gitaccel.apply" => (|| {
            let rootfs = a.ok_or("rootfs 为空")?;
            let home = b.ok_or("home 为空")?;
            let actions = apply(Path::new(rootfs), Path::new(home))?;
            Ok(actions
                .into_iter()
                .map(|s| crate::hexcodec::encode(s.as_bytes()))
                .collect::<Vec<_>>()
                .join("\n"))
        })(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known() -> Vec<String> {
        vec![
            "https://gh-proxy.com/".to_string(),
            "https://hk.gh-proxy.com/".to_string(),
            "https://hub.gitmirror.com/".to_string(),
            "https://gh.llkk.cc/".to_string(),
        ]
    }

    #[test]
    fn merge_empty_and_idempotent() {
        let once = merge_config(None, &known()).unwrap();
        assert!(once.starts_with(BEGIN));
        assert!(once.trim_end().ends_with(END));
        assert!(once.contains("lowSpeedLimit = 1000"));
        assert!(once.contains("lowSpeedTime = 120"));
        assert!(!once.lines().any(|l| !l.trim_start().starts_with('#') && l.contains("insteadOf")));
        assert_eq!(merge_config(Some(&once), &known()), None);
    }

    #[test]
    fn drops_legacy_known_mirror_keeps_user_config() {
        let existing = "[user]\n\tname = 老张\n[url \"https://gh-proxy.com/https://github.com/\"]\n\tinsteadOf = https://github.com/\n[url \"https://my-own-mirror.example/\"]\n\tinsteadOf = https://github.com/\n[core]\n\teditor = vim\n";
        let merged = merge_config(Some(existing), &known()).unwrap();
        assert!(merged.contains("name = 老张"));
        assert!(merged.contains("editor = vim"));
        assert!(merged.contains("https://my-own-mirror.example/"));
        assert!(!merged.contains("gh-proxy.com/https://github.com/"));
        assert_eq!(merged.matches(BEGIN).count(), 1);
    }

    #[test]
    fn wrapper_has_no_placeholder_and_no_tls_bypass() {
        let sh = wrapper_script("https://a/ https://b/", "/root/.zz-git-accel.log");
        assert!(sh.starts_with("#!/bin/sh\n# zhengdao git accel wrapper\n"));
        assert!(!sh.contains('§'));
        assert!(!sh.contains("sslVerify"));
        assert!(!sh.contains("GIT_SSL_NO_VERIFY"));
        assert!(sh.contains("DEST=\"${REPO##*/}\""));
        assert!(sh.contains("GIT_CONFIG_COUNT=1"));
        assert!(sh.contains("MIRRORS=\"https://a/ https://b/\""));
        assert!(sh.ends_with("exit \"$CODE\""));
    }

    #[test]
    fn wrapper_bounds_slow_sources_before_hermes_timeout() {
        let sh = wrapper_script("https://a/ https://b/", "/root/.zz-git-accel.log");
        // Hermes update 的 git fetch 硬超时是 300s；包装器必须在它之前换源/收尾。
        assert!(sh.contains("TOTAL_TIMEOUT=\"${ZZ_GIT_TOTAL_TIMEOUT:-240}\""));
        assert!(sh.contains("DIRECT_TIMEOUT=\"${ZZ_GIT_DIRECT_TIMEOUT:-60}\""));
        assert!(sh.contains("ATTEMPT_TIMEOUT=\"${ZZ_GIT_ATTEMPT_TIMEOUT:-90}\""));
        assert!(sh.contains("\"$TIMEOUT_BIN\" -k 5 \"$CAP\" \"$REAL\" \"$@\""));
        assert!(sh.contains("zz_log \"timeout(${CAP}s) ${src}\""));
        assert!(sh.contains("budget exhausted"));
        // Hermes 的 status/checkout 在 blob:none partial clone 里会触发 lazy fetch，也必须走镜像。
        assert!(sh.contains("_first_m=\"${MIRRORS%% *}\""));
        assert!(sh.contains("GIT_CONFIG_KEY_0=\"url.${_first_m}https://github.com/.insteadOf\""));
        assert!(sh.contains("status|checkout|switch|restore|reset|merge"));
        assert!(!sh.contains('§'));
        // P2-01：clone 在同父目录临时目录完成，失败清理后继续换源，成功原子移动；有可配置总预算。
        assert!(sh.contains("ZZ_GIT_CLONE_TIMEOUT:-1800"));
        assert!(sh.contains(".zhengdao-clone.XXXXXX"));
        assert!(sh.contains("mktemp -d \"$DEST_PARENT/.zhengdao-clone.XXXXXX\""));
        assert!(sh.contains("cleanup_clone_tmp \"$CLONE_TMP\""));
        assert!(sh.contains("publish_clone \"$CLONE_TMP\" \"$DEST_CLEAN\""));
        assert!(sh.contains("mv \"$_tmp\" \"$_dst\""));
        assert!(sh.contains("dest-exists(non-empty) clone"));
        assert!(!sh.contains("不再换源（避免动到已有内容）"));
    }
}