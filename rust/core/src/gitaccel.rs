// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//!
//! `GitAccel` 纯逻辑（合并 `.gitconfig`、生成 `/usr/local/bin/git` 包装器脚本）。
//! 文件读写/权限位与日志仍由 Kotlin 编排；镜像链前缀由 Kotlin 传入，保持单一事实来源。

pub const BEGIN: &str = "# >>> zhengdao git accel >>>";
pub const END: &str = "# <<< zhengdao git accel <<<";
pub const WRAPPER_MARK: &str = "# zhengdao git accel wrapper";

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
\tlowSpeedTime = 30\n\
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
#       clone 默认不限。用 ZZ_GIT_ATTEMPT_TIMEOUT / ZZ_GIT_DIRECT_TIMEOUT / ZZ_GIT_TOTAL_TIMEOUT
#       覆盖（秒，0=不限）。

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
SKIP=0
for arg in "$@"; do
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
  elif [ -z "$DEST" ]; then DEST="$arg"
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

# clone 的目标目录（`git clone <repo> [<dir>]`）：只用于"失败后还要不要继续换源"的判断。
# 显式给了 <dir> 就用它；没给就取仓库地址的末段并去掉 .git。
if [ "$CMD" = clone ] && [ -z "$DEST" ]; then
  DEST="${REPO##*/}"
  DEST="${DEST%.git}"
fi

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
  if [ -n "$TIMEOUT_BIN" ] && [ "$CAP" != 0 ]; then
    "$TIMEOUT_BIN" -k 5 "$CAP" "$REAL" "$@"
  else
    "$REAL" "$@"
  fi
  CODE=$?
  if [ "$CODE" = 0 ]; then exit 0; fi
  if [ "$CODE" = 124 ] || [ "$CODE" = 137 ]; then
    zz_log "timeout(${CAP}s) ${src}"
  else
    zz_log "fail($CODE) ${src}"
  fi
  if [ "$CMD" = clone ] && [ -n "$DEST" ]; then
    if [ -d "$DEST" ] && [ -n "$(ls -A "$DEST" 2>/dev/null)" ]; then
      echo "zz-git: clone 失败，且 $DEST 已存在且非空 —— 不再换源（避免动到已有内容）。" >&2
      echo "        清掉它或换目标目录后重试；ZZ_GIT_DIRECT=1 可只走直连。" >&2
      exit "$CODE"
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

pub fn dispatch(
    op: &str,
    a: Option<&str>,
    b: Option<&str>,
    _c: Option<&str>,
    _d: Option<&str>,
) -> Option<Result<String, String>> {
    Some(match op {
        "gitaccel.merge_config" => {
            let known: Vec<String> = b
                .unwrap_or("")
                .split('\n')
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .collect();
            Ok(merge_config(a, &known).unwrap_or_default())
        }
        "gitaccel.wrapper_script" => {
            let mirrors = a.unwrap_or("");
            let log_path = b.unwrap_or("/root/.zz-git-accel.log");
            Ok(wrapper_script(mirrors, log_path))
        }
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
    }
}