// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! P3 模型 / 供应商页宿主侧纯逻辑（CC Switch 等价）：
//! - `~/.zhengdao/providers.tsv` 保存用户新增的供应商档案（app/id/name/baseUrl/apiKey/model/active）
//! - 切换时按目标工具的配置文件格式校验并合并：
//!   - claude  `~/.claude/settings.json`  → `env.ANTHROPIC_{BASE_URL,AUTH_TOKEN,MODEL}`
//!   - codex   `~/.codex/config.toml`     → `model/model_provider` + `[model_providers.zhengdao]`，
//!              并写 `~/.codex/auth.json` 的 `OPENAI_API_KEY`
//!   - gemini  `~/.gemini/settings.json`  → `env.GOOGLE_GEMINI_BASE_URL/GEMINI_API_KEY/GEMINI_MODEL`
//!   - qwen    `~/.qwen/settings.json`    → `env.OPENAI_BASE_URL/OPENAI_API_KEY/OPENAI_MODEL`
//!   - kimi    `~/.kimi/config.toml`      → 顶层 provider/base_url/api_key/model
//!   - dsh     `~/.dsh/config.json`       → 顶层 base_url/api_key/model
//! - 切换前对现有配置做格式校验并备份，生成内容再校验一次，最后同目录临时文件原子替换。
//!
//! 不碰 JNI，由 `ops::dispatch` 以 `provider.*` 暴露给 Kotlin 薄桥。

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_CONFIG_BYTES: usize = 2 * 1024 * 1024;
const MAX_JSON_DEPTH: usize = 64;
const MAX_JSON_NODES: usize = 50_000;
const APPS: [&str; 6] = ["claude", "codex", "gemini", "kimi", "qwen", "dsh"];

/// 每个 home 一把 ProviderStore 事务锁：串行化 journal 恢复、读当前状态、生成事务、提交与清理。
fn home_lock(home: &Path) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    let key = fs::canonicalize(home).unwrap_or_else(|_| home.to_path_buf());
    let map = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|p| p.into_inner());
    guard.entry(key).or_insert_with(|| Arc::new(Mutex::new(()))).clone()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Profile {
    app: String,
    id: String,
    name: String,
    base_url: String,
    api_key: String,
    model: String,
    active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    JsonEnv(&'static str, &'static str, &'static str),
    JsonRoot,
    CodexToml,
    KimiToml,
}

struct Target {
    app: &'static str,
    rel: &'static str,
    kind: Kind,
}

fn target(app: &str) -> Option<Target> {
    match app {
        "claude" => Some(Target {
            app: "claude",
            rel: ".claude/settings.json",
            kind: Kind::JsonEnv("ANTHROPIC_BASE_URL", "ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_MODEL"),
        }),
        "codex" => Some(Target {
            app: "codex",
            rel: ".codex/config.toml",
            kind: Kind::CodexToml,
        }),
        "gemini" => Some(Target {
            app: "gemini",
            rel: ".gemini/settings.json",
            kind: Kind::JsonEnv("GOOGLE_GEMINI_BASE_URL", "GEMINI_API_KEY", "GEMINI_MODEL"),
        }),
        "kimi" => Some(Target {
            app: "kimi",
            rel: ".kimi/config.toml",
            kind: Kind::KimiToml,
        }),
        "qwen" => Some(Target {
            app: "qwen",
            rel: ".qwen/settings.json",
            kind: Kind::JsonEnv("OPENAI_BASE_URL", "OPENAI_API_KEY", "OPENAI_MODEL"),
        }),
        "dsh" => Some(Target {
            app: "dsh",
            rel: ".dsh/config.json",
            kind: Kind::JsonRoot,
        }),
        _ => None,
    }
}

fn providers_path(home: &Path) -> PathBuf {
    home.join(".zhengdao").join("providers.tsv")
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        && id != "."
        && id != ".."
}

fn valid_field(s: &str, max: usize) -> bool {
    !s.is_empty() && s.len() <= max && !s.chars().any(|c| c.is_control())
}

fn valid_api_key(s: &str) -> bool {
    s.len() <= 4096 && !s.chars().any(|c| c.is_control())
}

fn valid_url(url: &str) -> bool {
    if url.is_empty() || url.len() > 1024 || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    let rest = if let Some(r) = url.strip_prefix("https://") {
        r
    } else if let Some(r) = url.strip_prefix("http://") {
        r
    } else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or("");
    !host.is_empty()
        && !host.starts_with(':')
        && !host.contains('\\')
        && !host.contains('"')
        && !host.contains('\'')
}

fn validate_profile(p: &Profile) -> Result<(), String> {
    if target(&p.app).is_none() {
        return Err(format!("不支持的配置目标：{}", p.app));
    }
    if !valid_id(&p.id) {
        return Err("供应商 id 非法（仅允许字母数字 . _ -，1-64 字符）".into());
    }
    if !valid_field(&p.name, 128) {
        return Err("供应商名称不能为空、不能含控制字符，最长 128 字节".into());
    }
    if !valid_url(&p.base_url) {
        return Err("base_url 必须是 http(s) 地址且不能含空白/控制字符".into());
    }
    if !valid_api_key(&p.api_key) {
        return Err("api_key 不能含控制字符，最长 4096 字节".into());
    }
    if !valid_field(&p.model, 256) {
        return Err("model 不能为空、不能含控制字符，最长 256 字节".into());
    }
    Ok(())
}

fn load_profiles(home: &Path) -> Result<Vec<Profile>, String> {
    let path = providers_path(home);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(&path).map_err(|e| format!("读取供应商档案失败：{e}"))?;
    if text.len() > MAX_CONFIG_BYTES {
        return Err("供应商档案过大".into());
    }
    let mut out = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() != 7 {
            return Err(format!("供应商档案第 {} 行格式损坏", idx + 1));
        }
        let active = match cols[6] {
            "1" => true,
            "0" => false,
            _ => return Err(format!("供应商档案第 {} 行 active 字段损坏", idx + 1)),
        };
        let p = Profile {
            app: cols[0].to_string(),
            id: cols[1].to_string(),
            name: cols[2].to_string(),
            base_url: cols[3].to_string(),
            api_key: cols[4].to_string(),
            model: cols[5].to_string(),
            active,
        };
        validate_profile(&p)?;
        if out
            .iter()
            .any(|x: &Profile| x.app == p.app && x.id == p.id)
        {
            return Err(format!("供应商档案存在重复条目：{}/{}", p.app, p.id));
        }
        out.push(p);
    }
    Ok(out)
}

fn serialize_profiles(profiles: &[Profile]) -> Result<Vec<u8>, String> {
    let mut text = String::new();
    for p in profiles {
        validate_profile(p)?;
        text.push_str(&p.app);
        text.push('\t');
        text.push_str(&p.id);
        text.push('\t');
        text.push_str(&p.name);
        text.push('\t');
        text.push_str(&p.base_url);
        text.push('\t');
        text.push_str(&p.api_key);
        text.push('\t');
        text.push_str(&p.model);
        text.push('\t');
        text.push(if p.active { '1' } else { '0' });
        text.push('\n');
    }
    Ok(text.into_bytes())
}

fn save_profiles(home: &Path, profiles: &[Profile]) -> Result<(), String> {
    let bytes = serialize_profiles(profiles)?;
    atomic_write(&providers_path(home), &bytes)
}

fn provider_put(home: &Path, app: &str, id: &str, payload: &str) -> Result<(), String> {
    let lock = home_lock(home);
    let _guard = lock.lock().unwrap_or_else(|p| p.into_inner());
    recover_switch_journal_locked(home)?;
    if target(app).is_none() {
        return Err(format!("不支持的配置目标：{app}"));
    }
    if !valid_id(id) {
        return Err("供应商 id 非法".into());
    }
    let mut parts = payload.splitn(4, '\n');
    let name = parts.next().unwrap_or("").trim().to_string();
    let base_url = parts.next().unwrap_or("").trim().to_string();
    let api_key = parts.next().unwrap_or("").to_string();
    let model = parts.next().unwrap_or("").trim().to_string();
    let mut profiles = load_profiles(home)?;
    let mut incoming = Profile {
        app: app.to_string(),
        id: id.to_string(),
        name,
        base_url,
        api_key,
        model,
        active: true,
    };
    validate_profile(&incoming)?;
    if let Some(old) = profiles.iter_mut().find(|p| p.app == app && p.id == id) {
        incoming.active = old.active;
        *old = incoming;
    } else {
        let mut newp = incoming;
        newp.active = false;
        profiles.push(newp);
    }
    save_profiles(home, &profiles)
}

fn mask_api_key(k: &str) -> String {
    let chars: Vec<char> = k.chars().collect();
    if chars.len() <= 4 {
        "****".to_string()
    } else {
        let tail: String = chars[chars.len() - 4..].iter().collect();
        format!("****{tail}")
    }
}

fn provider_list(home: &Path) -> Result<String, String> {
    let lock = home_lock(home);
    let _guard = lock.lock().unwrap_or_else(|p| p.into_inner());
    recover_switch_journal_locked(home)?;
    let profiles = load_profiles(home)?;
    let mut rows = Vec::new();
    for p in profiles {
        let rel = target(&p.app).map(|t| t.rel).unwrap_or("");
        let exists = if rel.is_empty() {
            false
        } else {
            home.join(rel).is_file()
        };
        rows.push(format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            p.app,
            p.id,
            p.name,
            p.base_url,
            mask_api_key(&p.api_key),
            p.model,
            if p.active { "1" } else { "0" },
            rel,
            if exists { "1" } else { "0" }
        ));
    }
    Ok(rows.join("\n"))
}

fn provider_delete(home: &Path, app: &str, id: &str) -> Result<(), String> {
    let lock = home_lock(home);
    let _guard = lock.lock().unwrap_or_else(|p| p.into_inner());
    recover_switch_journal_locked(home)?;
    let mut profiles = load_profiles(home)?;
    let Some(pos) = profiles.iter().position(|p| p.app == app && p.id == id) else {
        return Err("供应商不存在".into());
    };
    if profiles[pos].active {
        return Err("当前启用的供应商不能删除，请先切换到其它供应商".into());
    }
    profiles.remove(pos);
    save_profiles(home, &profiles)
}

struct PendingWrite {
    path: PathBuf,
    content: Vec<u8>,
    backup: Option<PathBuf>,
}

fn switch_journal_path(home: &Path) -> PathBuf {
    home.join(".zhengdao").join("provider-switch.journal")
}

fn restore_pending_one(w: &PendingWrite) -> Result<(), String> {
    match &w.backup {
        Some(b) => {
            let bytes = fs::read(b)
                .map_err(|e| format!("读取备份 {} 失败：{e}", b.display()))?;
            atomic_write(&w.path, &bytes)
                .map_err(|e| format!("恢复 {} 失败：{e}", w.path.display()))
        }
        None => match fs::remove_file(&w.path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("清理新建文件 {} 失败：{e}", w.path.display())),
        },
    }
}

/// 按备份恢复全部文件；任何一项失败都返回 Err，调用方必须保留 journal 以便下次继续恢复。
fn rollback_pending(pending: &[PendingWrite]) -> Result<(), String> {
    let mut failures = Vec::new();
    for w in pending {
        if let Err(e) = restore_pending_one(w) {
            failures.push(e);
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}

fn parse_switch_journal(text: &str) -> Result<Vec<PendingWrite>, String> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.is_empty() || line == "phase\trollback" {
            continue;
        }
        let rest = line.strip_prefix("file\t").unwrap_or(line);
        let Some((path, backup)) = rest.split_once('\t') else {
            return Err("切换事务日志格式损坏".into());
        };
        if path.is_empty() {
            return Err("切换事务日志缺少目标路径".into());
        }
        out.push(PendingWrite {
            path: PathBuf::from(path),
            content: Vec::new(),
            backup: if backup == "-" { None } else { Some(PathBuf::from(backup)) },
        });
    }
    if out.is_empty() {
        return Err("切换事务日志为空".into());
    }
    Ok(out)
}

/// 恢复未删除 journal 的切换事务。只有全部文件恢复成功后才删除 journal；
/// 任一恢复失败都保留 journal 并返回错误，绝不假装恢复完成。
/// 调用方必须已持有该 home 的事务锁。
fn recover_switch_journal_locked(home: &Path) -> Result<(), String> {
    let jp = switch_journal_path(home);
    if !jp.is_file() {
        return Ok(());
    }
    let text = fs::read_to_string(&jp)
        .map_err(|e| format!("读取切换事务日志失败（已保留）：{e}"))?;
    let pending = parse_switch_journal(&text)
        .map_err(|e| format!("{e}（已保留 {}）", jp.display()))?;
    rollback_pending(&pending)
        .map_err(|e| format!("切换事务恢复失败（已保留 journal 以便重试）：{e}"))?;
    fs::remove_file(&jp).map_err(|e| format!("清理切换事务日志失败：{e}"))
}

fn recover_switch_journal(home: &Path) -> Result<(), String> {
    let lock = home_lock(home);
    let _guard = lock.lock().unwrap_or_else(|p| p.into_inner());
    recover_switch_journal_locked(home)
}

fn write_switch_journal(home: &Path, pending: &[PendingWrite]) -> Result<(), String> {
    // phase 恒为 rollback：journal 存在即表示事务尚未到提交点；恢复总是回滚到全部备份。
    // profiles 文件也必须是 journal 中的一项，保证配置与 active 状态一起恢复。
    let mut text = String::from("phase\trollback\n");
    for w in pending {
        text.push_str("file\t");
        text.push_str(&w.path.to_string_lossy());
        text.push('\t');
        match &w.backup {
            Some(b) => text.push_str(&b.to_string_lossy()),
            None => text.push('-'),
        }
        text.push('\n');
    }
    atomic_write(&switch_journal_path(home), text.as_bytes())
}

fn stage_write(path: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    let parent = path.parent().ok_or_else(|| "目标路径没有父目录".to_string())?;
    fs::create_dir_all(parent).map_err(|e| format!("创建目录 {} 失败：{e}", parent.display()))?;
    let fname = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "目标文件名非法".to_string())?;
    let tmp = parent.join(format!(
        ".{}.stage.{}.{}",
        fname,
        std::process::id(),
        timestamp_nanos()
    ));
    let write_res = (|| -> Result<(), String> {
        use std::io::Write;
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|e| format!("创建临时文件失败：{e}"))?;
        f.write_all(bytes).map_err(|e| format!("写临时文件失败：{e}"))?;
        f.sync_all().map_err(|e| format!("同步临时文件失败：{e}"))?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(tmp)
}

fn commit_staged(tmp: &Path, path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        if path.exists() {
            fs::remove_file(path).map_err(|e| format!("替换旧文件失败：{e}"))?;
        }
    }
    fs::rename(tmp, path).map_err(|e| format!("原子替换失败：{e}"))
}

#[cfg(test)]
thread_local! {
    static SIMULATE_CRASH_BEFORE_JOURNAL_DELETE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
fn crash_before_journal_delete_once() -> bool {
    SIMULATE_CRASH_BEFORE_JOURNAL_DELETE.with(|c| c.replace(false))
}

fn provider_switch(home: &Path, app: &str, id: &str) -> Result<String, String> {
    let lock = home_lock(home);
    let _guard = lock.lock().unwrap_or_else(|p| p.into_inner());
    recover_switch_journal_locked(home)?;
    let tgt = target(app).ok_or_else(|| format!("不支持的配置目标：{app}"))?;
    let mut profiles = load_profiles(home)?;
    let profile = profiles
        .iter()
        .find(|p| p.app == app && p.id == id)
        .cloned()
        .ok_or_else(|| "供应商不存在".to_string())?;
    validate_profile(&profile)?;

    let config_path = home.join(tgt.rel);
    let existing = read_optional(&config_path)?;
    let mut writes: Vec<(PathBuf, Vec<u8>)> = Vec::new();

    match tgt.kind {
        Kind::JsonEnv(base_key, key_key, model_key) => {
            let mut root = parse_json_optional(&existing, "现有配置")?;
            let env = ensure_object_entry(&mut root, "env")?;
            set_string(env, base_key, &profile.base_url)?;
            set_string(env, key_key, &profile.api_key)?;
            set_string(env, model_key, &profile.model)?;
            let text = serialize_json(&root) + "\n";
            parse_json(&text, "生成配置")?;
            writes.push((config_path.clone(), text.into_bytes()));
        }
        Kind::JsonRoot => {
            let mut root = parse_json_optional(&existing, "现有配置")?;
            ensure_root_object(&root)?;
            set_string(&mut root, "base_url", &profile.base_url)?;
            set_string(&mut root, "api_key", &profile.api_key)?;
            set_string(&mut root, "model", &profile.model)?;
            let text = serialize_json(&root) + "\n";
            parse_json(&text, "生成配置")?;
            writes.push((config_path.clone(), text.into_bytes()));
        }
        Kind::CodexToml => {
            validate_toml_optional(&existing, "现有配置")?;
            let merged = merge_codex_toml(&existing, &profile);
            validate_toml(&merged, "生成配置")?;
            writes.push((config_path.clone(), merged.into_bytes()));
            let auth_path = home.join(".codex").join("auth.json");
            let auth_existing = read_optional(&auth_path)?;
            let mut auth = parse_json_optional(&auth_existing, "现有 auth.json")?;
            ensure_root_object(&auth)?;
            set_string(&mut auth, "OPENAI_API_KEY", &profile.api_key)?;
            let auth_text = serialize_json(&auth) + "\n";
            parse_json(&auth_text, "生成 auth.json")?;
            writes.push((auth_path, auth_text.into_bytes()));
        }
        Kind::KimiToml => {
            validate_toml_optional(&existing, "现有配置")?;
            let merged = merge_kimi_toml(&existing, &profile);
            validate_toml(&merged, "生成配置")?;
            writes.push((config_path.clone(), merged.into_bytes()));
        }
    }

    // 配置文件和 profiles（active 状态）纳入同一事务：全部备份、预写、同一 journal，
    // 最后才删除 journal 作为提交点。任何崩溃窗口恢复时都会把二者一起回到旧状态。
    for p in &mut profiles {
        if p.app == app {
            p.active = p.id == id;
        }
    }
    let profiles_path = providers_path(home);
    let profiles_bytes = serialize_profiles(&profiles)?;
    writes.push((profiles_path, profiles_bytes));

    let mut pending = Vec::new();
    let mut backup_notes = Vec::new();
    for (idx, (path, content)) in writes.iter().enumerate() {
        let backup = match backup_file(path) {
            Ok(b) => b,
            Err(e) => {
                let rb = rollback_pending(&pending);
                return Err(match rb {
                    Ok(()) => e,
                    Err(re) => format!("{e}；回滚失败：{re}"),
                });
            }
        };
        // 最后一项是 profiles，只对外报告配置文件的备份路径。
        if let Some(b) = &backup {
            if idx + 1 < writes.len() {
                backup_notes.push(b.to_string_lossy().to_string());
            }
        }
        pending.push(PendingWrite {
            path: path.clone(),
            content: content.clone(),
            backup,
        });
    }
    // 先将全部新文件写入各自同目录临时文件；任何一步失败都不碰旧文件。
    let mut staged: Vec<PathBuf> = Vec::new();
    for w in &pending {
        match stage_write(&w.path, &w.content) {
            Ok(tmp) => staged.push(tmp),
            Err(e) => {
                for t in &staged {
                    let _ = fs::remove_file(t);
                }
                let rb = rollback_pending(&pending);
                return Err(match rb {
                    Ok(()) => format!("预写 {} 失败：{e}", w.path.display()),
                    Err(re) => format!("预写 {} 失败：{e}；回滚失败：{re}", w.path.display()),
                });
            }
        }
    }
    if let Err(e) = write_switch_journal(home, &pending) {
        for t in &staged {
            let _ = fs::remove_file(t);
        }
        return Err(format!("写切换事务日志失败：{e}"));
    }
    // 提交：全部 rename 成功才算成功；任一步失败按备份全量回滚，避免半切换。
    for (i, w) in pending.iter().enumerate() {
        if let Err(e) = commit_staged(&staged[i], &w.path) {
            for rest in staged.iter().skip(i + 1) {
                let _ = fs::remove_file(rest);
            }
            let rb = rollback_pending(&pending);
            let journal_note = match rb {
                Ok(()) => match fs::remove_file(switch_journal_path(home)) {
                    Ok(()) => String::new(),
                    Err(je) => format!("；已回滚但删除 journal 失败（已保留）：{je}"),
                },
                Err(re) => format!("；回滚失败（已保留 journal）：{re}"),
            };
            return Err(format!("写入 {} 失败：{e}{journal_note}", w.path.display()));
        }
    }
    #[cfg(test)]
    if crash_before_journal_delete_once() {
        // 模拟“配置与 profiles 已提交、删除 journal 前进程被杀”：不清理 journal，交给恢复逻辑回滚。
        return Err("simulated crash before journal delete".into());
    }
    if let Err(e) = fs::remove_file(switch_journal_path(home)) {
        let rb = rollback_pending(&pending);
        return match rb {
            Ok(()) => Err(format!("提交后清理事务日志失败（已回滚全部配置与 active 状态，journal 保留待重试）：{e}")),
            Err(re) => Err(format!("提交后清理事务日志失败：{e}；回滚失败（journal 保留）：{re}")),
        };
    }

    let mut out = String::new();
    out.push_str(&format!("written\t{}\n", config_path.display()));
    if backup_notes.is_empty() {
        out.push_str("backup\t-");
    } else {
        for (i, b) in backup_notes.iter().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            out.push_str("backup\t");
            out.push_str(b);
        }
    }
    Ok(out)
}

fn read_optional(path: &Path) -> Result<String, String> {
    if !path.exists() {
        return Ok(String::new());
    }
    if !path.is_file() {
        return Err(format!("{} 不是普通文件", path.display()));
    }
    let bytes = fs::read(path).map_err(|e| format!("读取 {} 失败：{e}", path.display()))?;
    if bytes.len() > MAX_CONFIG_BYTES {
        return Err(format!("{} 超过 2MB 上限", path.display()));
    }
    String::from_utf8(bytes).map_err(|_| format!("{} 不是合法 UTF-8", path.display()))
}

fn timestamp_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

fn backup_file(path: &Path) -> Result<Option<PathBuf>, String> {
    if !path.exists() {
        return Ok(None);
    }
    if !path.is_file() {
        return Err(format!("{} 不是普通文件", path.display()));
    }
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return Err("目标文件名非法".into());
    };
    let stamp = timestamp_nanos();
    let mut candidate = path.with_file_name(format!("{name}.bak.{stamp}"));
    let mut n = 0u32;
    while candidate.exists() {
        n += 1;
        candidate = path.with_file_name(format!("{name}.bak.{stamp}.{n}"));
    }
    fs::copy(path, &candidate).map_err(|e| format!("备份 {} 失败：{e}", path.display()))?;
    Ok(Some(candidate))
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path.parent().ok_or_else(|| "目标路径没有父目录".to_string())?;
    fs::create_dir_all(parent).map_err(|e| format!("创建目录 {} 失败：{e}", parent.display()))?;
    let fname = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "目标文件名非法".to_string())?;
    let tmp = parent.join(format!(
        ".{}.tmp.{}.{}",
        fname,
        std::process::id(),
        timestamp_nanos()
    ));
    let write_res = (|| -> Result<(), String> {
        use std::io::Write;
        let mut f = fs::File::create(&tmp).map_err(|e| format!("创建临时文件失败：{e}"))?;
        f.write_all(bytes).map_err(|e| format!("写临时文件失败：{e}"))?;
        f.sync_all().map_err(|e| format!("同步临时文件失败：{e}"))?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    #[cfg(windows)]
    {
        if path.exists() {
            if let Err(e) = fs::remove_file(path) {
                let _ = fs::remove_file(&tmp);
                return Err(format!("替换旧文件失败：{e}"));
            }
        }
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("原子替换失败：{e}"));
    }
    Ok(())
}

// ── 精简 JSON AST：用于格式校验与保留其它字段的合并 ─────────────────────

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum J {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

struct JParser<'a> {
    chars: Vec<char>,
    _src: &'a str,
    i: usize,
    nodes: usize,
}

impl<'a> JParser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            chars: src.chars().collect(),
            _src: src,
            i: 0,
            nodes: 0,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.i).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.i += 1;
        Some(c)
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t' | '\n' | '\r')) {
            self.i += 1;
        }
    }

    fn parse(mut self) -> Result<J, String> {
        self.skip_ws();
        let v = self.value(0)?;
        self.skip_ws();
        if self.i != self.chars.len() {
            return Err(format!("JSON 末尾有多余内容（位置 {}）", self.i));
        }
        Ok(v)
    }

    fn value(&mut self, depth: usize) -> Result<J, String> {
        if depth > MAX_JSON_DEPTH {
            return Err("JSON 嵌套过深".into());
        }
        self.nodes += 1;
        if self.nodes > MAX_JSON_NODES {
            return Err("JSON 节点过多".into());
        }
        self.skip_ws();
        match self.peek().ok_or("JSON 意外结束")? {
            '"' => self.string().map(J::Str),
            '{' => self.object(depth + 1),
            '[' => self.array(depth + 1),
            't' => self.literal("true", J::Bool(true)),
            'f' => self.literal("false", J::Bool(false)),
            'n' => self.literal("null", J::Null),
            '-' | '0'..='9' => self.number(),
            c => Err(format!("JSON 非法字符：{c:?}")),
        }
    }

    fn literal(&mut self, lit: &str, val: J) -> Result<J, String> {
        for want in lit.chars() {
            if self.bump() != Some(want) {
                return Err(format!("JSON 非法字面量（期望 {lit}）"));
            }
        }
        Ok(val)
    }

    fn string(&mut self) -> Result<String, String> {
        if self.bump() != Some('"') {
            return Err("JSON 字符串未以引号开始".into());
        }
        let mut out = String::new();
        loop {
            let c = self.bump().ok_or("JSON 字符串未闭合")?;
            match c {
                '"' => return Ok(out),
                '\\' => {
                    let e = self.bump().ok_or("JSON 转义未完成")?;
                    match e {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '/' => out.push('/'),
                        'b' => out.push('\u{0008}'),
                        'f' => out.push('\u{000c}'),
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'u' => {
                            let hi = self.hex4()?;
                            let code = if (0xD800..=0xDBFF).contains(&hi) {
                                if self.bump() != Some('\\') || self.bump() != Some('u') {
                                    return Err("JSON 代理对不完整".into());
                                }
                                let lo = self.hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&lo) {
                                    return Err("JSON 低位代理非法".into());
                                }
                                0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00)
                            } else if (0xDC00..=0xDFFF).contains(&hi) {
                                return Err("JSON 孤立低位代理".into());
                            } else {
                                hi
                            };
                            out.push(char::from_u32(code).ok_or("JSON Unicode 转义非法")?);
                        }
                        _ => return Err("JSON 非法转义".into()),
                    }
                }
                c if (c as u32) < 0x20 => return Err("JSON 字符串含未转义控制字符".into()),
                c => out.push(c),
            }
        }
    }

    fn hex4(&mut self) -> Result<u32, String> {
        let mut v = 0u32;
        for _ in 0..4 {
            let c = self.bump().ok_or("JSON \\u 转义不完整")?;
            let d = c.to_digit(16).ok_or("JSON \\u 转义含非十六进制字符")?;
            v = v * 16 + d;
        }
        Ok(v)
    }

    fn number(&mut self) -> Result<J, String> {
        let start = self.i;
        if self.peek() == Some('-') {
            self.i += 1;
        }
        match self.peek() {
            Some('0') => self.i += 1,
            Some('1'..='9') => {
                while matches!(self.peek(), Some('0'..='9')) {
                    self.i += 1;
                }
            }
            _ => return Err("JSON 数字格式非法".into()),
        }
        if self.peek() == Some('.') {
            self.i += 1;
            let mut any = false;
            while matches!(self.peek(), Some('0'..='9')) {
                self.i += 1;
                any = true;
            }
            if !any {
                return Err("JSON 数字小数部分为空".into());
            }
        }
        if matches!(self.peek(), Some('e' | 'E')) {
            self.i += 1;
            if matches!(self.peek(), Some('+' | '-')) {
                self.i += 1;
            }
            let mut any = false;
            while matches!(self.peek(), Some('0'..='9')) {
                self.i += 1;
                any = true;
            }
            if !any {
                return Err("JSON 数字指数部分为空".into());
            }
        }
        let raw: String = self.chars[start..self.i].iter().collect();
        if raw.parse::<f64>().map(|n| !n.is_finite()).unwrap_or(true) {
            return Err("JSON 数字越界".into());
        }
        Ok(J::Num(raw))
    }

    fn object(&mut self, depth: usize) -> Result<J, String> {
        if self.bump() != Some('{') {
            return Err("JSON 对象未以 { 开始".into());
        }
        let mut pairs: Vec<(String, J)> = Vec::new();
        self.skip_ws();
        if self.peek() == Some('}') {
            self.i += 1;
            return Ok(J::Obj(pairs));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some('"') {
                return Err("JSON 对象的键必须是字符串".into());
            }
            let key = self.string()?;
            self.skip_ws();
            if self.bump() != Some(':') {
                return Err("JSON 对象缺少冒号".into());
            }
            let val = self.value(depth)?;
            if let Some(pair) = pairs.iter_mut().find(|(k, _)| k == &key) {
                pair.1 = val;
            } else {
                pairs.push((key, val));
            }
            self.skip_ws();
            match self.bump() {
                Some(',') => continue,
                Some('}') => return Ok(J::Obj(pairs)),
                _ => return Err("JSON 对象缺少逗号或右花括号".into()),
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<J, String> {
        if self.bump() != Some('[') {
            return Err("JSON 数组未以 [ 开始".into());
        }
        let mut list = Vec::new();
        self.skip_ws();
        if self.peek() == Some(']') {
            self.i += 1;
            return Ok(J::Arr(list));
        }
        loop {
            list.push(self.value(depth)?);
            self.skip_ws();
            match self.bump() {
                Some(',') => continue,
                Some(']') => return Ok(J::Arr(list)),
                _ => return Err("JSON 数组缺少逗号或右括号".into()),
            }
        }
    }
}

pub(crate) fn parse_json(text: &str, what: &str) -> Result<J, String> {
    if text.len() > MAX_CONFIG_BYTES {
        return Err(format!("{what}超过 2MB 上限"));
    }
    JParser::new(text)
        .parse()
        .map_err(|e| format!("{what}不是合法 JSON：{e}"))
}

fn parse_json_optional(existing: &str, what: &str) -> Result<J, String> {
    if existing.trim().is_empty() {
        return Ok(J::Obj(Vec::new()));
    }
    let v = parse_json(existing, what)?;
    match v {
        J::Obj(_) => Ok(v),
        _ => Err(format!("{what}根节点必须是 JSON 对象")),
    }
}

pub(crate) fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub(crate) fn serialize_json(v: &J) -> String {
    let mut out = String::new();
    write_json(v, &mut out, 0);
    out
}

fn write_json(v: &J, out: &mut String, indent: usize) {
    match v {
        J::Null => out.push_str("null"),
        J::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        J::Num(n) => out.push_str(n),
        J::Str(s) => out.push_str(&escape_json_str(s)),
        J::Arr(list) => {
            if list.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push_str("[\n");
            for (i, item) in list.iter().enumerate() {
                push_indent(out, indent + 2);
                write_json(item, out, indent + 2);
                if i + 1 < list.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            push_indent(out, indent);
            out.push(']');
        }
        J::Obj(pairs) => {
            if pairs.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push_str("{\n");
            for (i, (k, val)) in pairs.iter().enumerate() {
                push_indent(out, indent + 2);
                out.push_str(&escape_json_str(k));
                out.push_str(": ");
                write_json(val, out, indent + 2);
                if i + 1 < pairs.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            push_indent(out, indent);
            out.push('}');
        }
    }
}

fn push_indent(out: &mut String, n: usize) {
    for _ in 0..n {
        out.push(' ');
    }
}

fn ensure_root_object(v: &J) -> Result<(), String> {
    match v {
        J::Obj(_) => Ok(()),
        _ => Err("配置根节点必须是 JSON 对象".into()),
    }
}

fn ensure_object_entry<'a>(root: &'a mut J, key: &str) -> Result<&'a mut J, String> {
    let J::Obj(pairs) = root else {
        return Err("配置根节点必须是 JSON 对象".into());
    };
    if let Some(idx) = pairs.iter().position(|(k, _)| k == key) {
        if !matches!(pairs[idx].1, J::Obj(_)) {
            return Err(format!("配置字段 {key} 不是对象，拒绝覆盖"));
        }
        return Ok(&mut pairs[idx].1);
    }
    pairs.push((key.to_string(), J::Obj(Vec::new())));
    let idx = pairs.len() - 1;
    Ok(&mut pairs[idx].1)
}

fn set_string(obj: &mut J, key: &str, val: &str) -> Result<(), String> {
    let J::Obj(pairs) = obj else {
        return Err("目标节点不是 JSON 对象".into());
    };
    if let Some(pair) = pairs.iter_mut().find(|(k, _)| k == key) {
        pair.1 = J::Str(val.to_string());
    } else {
        pairs.push((key.to_string(), J::Str(val.to_string())));
    }
    Ok(())
}

// ── TOML 校验与合并（只覆盖本项目会写入的顶层键/托管节） ────────────────

fn validate_toml_optional(existing: &str, what: &str) -> Result<(), String> {
    if existing.trim().is_empty() {
        Ok(())
    } else {
        validate_toml(existing, what)
    }
}

fn validate_toml(text: &str, what: &str) -> Result<(), String> {
    if text.len() > MAX_CONFIG_BYTES {
        return Err(format!("{what}超过 2MB 上限"));
    }
    if text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
        return Err(format!("{what}含非法控制字符"));
    }
    let mut depth = 0i32;
    for (ln, raw) in text.lines().enumerate() {
        let depth_before = depth;
        let mut in_basic = false;
        let mut in_literal = false;
        let mut esc = false;
        let mut saw_eq = false;
        let mut code = String::new();
        for c in raw.chars() {
            if in_basic {
                if esc {
                    esc = false;
                } else if c == '\\' {
                    esc = true;
                } else if c == '"' {
                    in_basic = false;
                }
                continue;
            }
            if in_literal {
                if c == '\'' {
                    in_literal = false;
                }
                continue;
            }
            match c {
                '#' => break,
                '"' => in_basic = true,
                '\'' => in_literal = true,
                '[' | '{' => {
                    depth += 1;
                    code.push(c);
                }
                ']' | '}' => {
                    depth -= 1;
                    if depth < 0 {
                        return Err(format!("{what}第 {} 行括号不匹配", ln + 1));
                    }
                    code.push(c);
                }
                '=' => {
                    saw_eq = true;
                    code.push(c);
                }
                _ => code.push(c),
            }
        }
        if in_basic || in_literal {
            return Err(format!("{what}第 {} 行字符串未闭合", ln + 1));
        }
        if depth_before == 0 {
            let trimmed = code.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.starts_with('[') {
                if !trimmed.ends_with(']') || trimmed.len() < 3 {
                    return Err(format!("{what}第 {} 行节头格式非法", ln + 1));
                }
            } else if !saw_eq {
                return Err(format!("{what}第 {} 行缺少 key = value", ln + 1));
            }
        }
    }
    if depth != 0 {
        return Err(format!("{what}括号/数组未闭合"));
    }
    Ok(())
}

fn toml_quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn line_key(line: &str) -> Option<&str> {
    let stripped = match line.find('#') {
        Some(i) => &line[..i],
        None => line,
    };
    let eq = stripped.find('=')?;
    Some(stripped[..eq].trim())
}

fn merge_codex_toml(existing: &str, p: &Profile) -> String {
    let mut kept = Vec::new();
    let mut in_section = false;
    let mut skip_managed = false;
    for line in existing.lines() {
        let trimmed = line.trim();
        if skip_managed {
            if trimmed.starts_with('[') {
                skip_managed = false;
            } else {
                continue;
            }
        }
        if trimmed.starts_with('[') {
            in_section = true;
            if trimmed == "[model_providers.zhengdao]" {
                skip_managed = true;
                continue;
            }
        } else if !in_section {
            if let Some(k) = line_key(line) {
                if matches!(k, "model" | "model_provider") {
                    continue;
                }
            }
        }
        kept.push(line);
    }
    let rest = kept.join("\n");
    let rest = rest.trim_matches('\n');
    let mut out = String::new();
    out.push_str(&format!(
        "model = {}\nmodel_provider = \"zhengdao\"\n",
        toml_quote(&p.model)
    ));
    if !rest.trim().is_empty() {
        out.push('\n');
        out.push_str(rest);
        out.push('\n');
    }
    out.push_str("\n[model_providers.zhengdao]\n");
    out.push_str("name = \"zhengdao\"\n");
    out.push_str(&format!("base_url = {}\n", toml_quote(&p.base_url)));
    out.push_str("env_key = \"OPENAI_API_KEY\"\n");
    out.push_str("wire_api = \"responses\"\n");
    out
}

fn merge_kimi_toml(existing: &str, p: &Profile) -> String {
    let mut kept = Vec::new();
    let mut in_section = false;
    for line in existing.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_section = true;
        } else if !in_section {
            if let Some(k) = line_key(line) {
                if matches!(k, "provider" | "base_url" | "api_key" | "model") {
                    continue;
                }
            }
        }
        kept.push(line);
    }
    let rest = kept.join("\n");
    let rest = rest.trim_matches('\n');
    let mut out = String::new();
    out.push_str("provider = \"zhengdao\"\n");
    out.push_str(&format!("base_url = {}\n", toml_quote(&p.base_url)));
    out.push_str(&format!("api_key = {}\n", toml_quote(&p.api_key)));
    out.push_str(&format!("model = {}\n", toml_quote(&p.model)));
    if !rest.trim().is_empty() {
        out.push('\n');
        out.push_str(rest);
        out.push('\n');
    }
    out
}

pub fn dispatch(
    op: &str,
    a: Option<&str>,
    b: Option<&str>,
    c: Option<&str>,
    d: Option<&str>,
) -> Option<Result<String, String>> {
    match op {
        "provider.list" => Some((|| {
            let home = a.filter(|s| !s.is_empty()).ok_or("home 为空")?;
            provider_list(Path::new(home))
        })()),
        "provider.put" => Some((|| {
            let home = a.filter(|s| !s.is_empty()).ok_or("home 为空")?;
            let app = b.filter(|s| !s.is_empty()).ok_or("app 为空")?;
            let id = c.filter(|s| !s.is_empty()).ok_or("id 为空")?;
            let payload = d.ok_or("payload 为空")?;
            provider_put(Path::new(home), app, id, payload).map(|_| "ok".to_string())
        })()),
        "provider.switch" => Some((|| {
            let home = a.filter(|s| !s.is_empty()).ok_or("home 为空")?;
            let app = b.filter(|s| !s.is_empty()).ok_or("app 为空")?;
            let id = c.filter(|s| !s.is_empty()).ok_or("id 为空")?;
            let _ = d;
            provider_switch(Path::new(home), app, id)
        })()),
        "provider.delete" => Some((|| {
            let home = a.filter(|s| !s.is_empty()).ok_or("home 为空")?;
            let app = b.filter(|s| !s.is_empty()).ok_or("app 为空")?;
            let id = c.filter(|s| !s.is_empty()).ok_or("id 为空")?;
            provider_delete(Path::new(home), app, id).map(|_| "ok".to_string())
        })()),
        "provider.targets" => Some(Ok(APPS.join("\n"))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let n = timestamp_nanos();
        let p = std::env::temp_dir().join(format!("zd_provider_{name}_{n}"));
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn claude_switch_merges_env_backs_up_and_marks_active() {
        let home = tmp("claude");
        let cfg = home.join(".claude/settings.json");
        fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        let original = "{\"theme\":\"dark\",\"env\":{\"KEEP\":\"1\"},\"foo\":2}";
        fs::write(&cfg, original).unwrap();

        provider_put(
            &home,
            "claude",
            "moonshot",
            "Moonshot\nhttps://api.moonshot.cn/anthropic\nsk-test\nkimi-k2",
        )
        .unwrap();
        let out = provider_switch(&home, "claude", "moonshot").unwrap();
        assert!(out.contains("written\t"));
        assert!(out.contains("backup\t"));

        let text = fs::read_to_string(&cfg).unwrap();
        let parsed = parse_json(&text, "test").unwrap();
        let J::Obj(pairs) = parsed else { panic!() };
        assert!(pairs.iter().any(|(k, v)| k == "theme" && *v == J::Str("dark".into())));
        assert!(pairs.iter().any(|(k, v)| k == "foo" && *v == J::Num("2".into())));
        let env = pairs.iter().find(|(k, _)| k == "env").unwrap();
        let J::Obj(ep) = &env.1 else { panic!() };
        assert!(ep.iter().any(|(k, v)| k == "KEEP" && *v == J::Str("1".into())));
        assert!(ep.iter().any(|(k, v)| k == "ANTHROPIC_BASE_URL" && *v == J::Str("https://api.moonshot.cn/anthropic".into())));
        assert!(ep.iter().any(|(k, v)| k == "ANTHROPIC_MODEL" && *v == J::Str("kimi-k2".into())));

        let backups: Vec<_> = fs::read_dir(cfg.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with("settings.json.bak."))
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read_to_string(backups[0].path()).unwrap(), original);

        let list = provider_list(&home).unwrap();
        assert!(list.contains("claude\tmoonshot\tMoonshot\thttps://api.moonshot.cn/anthropic\t****test\tkimi-k2\t1\t.claude/settings.json\t1"));
        assert!(!list.contains("sk-test"));
    }

    #[test]
    fn codex_switch_writes_toml_auth_json_and_preserves_user_keys() {
        let home = tmp("codex");
        let cfg = home.join(".codex/config.toml");
        fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        fs::write(
            &cfg,
            "# user comment\nmodel = \"old\"\napproval_policy = \"never\"\n\n[profiles.x]\nmodel = \"keep-in-section\"\n",
        )
        .unwrap();
        provider_put(
            &home,
            "codex",
            "relay",
            "Relay\nhttps://relay.example.com/v1\nsk-codex\ncodex-mini",
        )
        .unwrap();
        provider_switch(&home, "codex", "relay").unwrap();
        let text = fs::read_to_string(&cfg).unwrap();
        assert!(text.contains("model = \"codex-mini\""));
        assert!(text.contains("model_provider = \"zhengdao\""));
        assert!(text.contains("approval_policy = \"never\""));
        assert!(text.contains("[model_providers.zhengdao]"));
        assert!(text.contains("base_url = \"https://relay.example.com/v1\""));
        assert!(text.contains("[profiles.x]"));
        assert!(text.contains("model = \"keep-in-section\""));
        assert!(!text.contains("model = \"old\""));
        assert_eq!(text.matches("model = ").count(), 2);
        validate_toml(&text, "test").unwrap();

        let auth = fs::read_to_string(home.join(".codex/auth.json")).unwrap();
        let J::Obj(pairs) = parse_json(&auth, "auth").unwrap() else { panic!() };
        assert!(pairs.iter().any(|(k, v)| k == "OPENAI_API_KEY" && *v == J::Str("sk-codex".into())));

        let backups: Vec<_> = fs::read_dir(cfg.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with("config.toml.bak."))
            .collect();
        assert_eq!(backups.len(), 1);
    }

    #[test]
    fn rejects_bad_url_and_corrupt_existing_config_without_overwriting() {
        let home = tmp("bad");
        assert!(provider_put(&home, "dsh", "p1", "P1\nftp://bad\nk\nm").is_err());
        assert!(provider_put(&home, "dsh", "p2", "P2\nhttps://ok.example/v1\nk\n").is_err());
        assert!(provider_put(&home, "nope", "p1", "P1\nhttps://ok.example/v1\nk\nm").is_err());

        let cfg = home.join(".gemini/settings.json");
        fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        fs::write(&cfg, "not json").unwrap();
        provider_put(&home, "gemini", "g1", "G1\nhttps://g.example.com\nkey\ngemini-2.5").unwrap();
        let err = provider_switch(&home, "gemini", "g1").unwrap_err();
        assert!(err.contains("不是合法 JSON") || err.contains("现有配置"));
        assert_eq!(fs::read_to_string(&cfg).unwrap(), "not json");
    }

    #[test]
    fn delete_refuses_active_and_allows_inactive() {
        let home = tmp("del");
        provider_put(&home, "qwen", "q1", "Q1\nhttps://q1.example.com\nk1\nqwen-max").unwrap();
        provider_put(&home, "qwen", "q2", "Q2\nhttps://q2.example.com\nk2\nqwen-plus").unwrap();
        provider_switch(&home, "qwen", "q1").unwrap();
        assert!(provider_delete(&home, "qwen", "q1").is_err());
        provider_delete(&home, "qwen", "q2").unwrap();
        let list = provider_list(&home).unwrap();
        assert!(list.contains("qwen\tq1"));
        assert!(!list.contains("qwen\tq2"));
        assert!(home.join(".qwen/settings.json").is_file());
    }

    #[test]
    fn provider_list_redacts_api_keys() {
        let home = tmp("mask");
        provider_put(
            &home,
            "codex",
            "secret",
            "Secret\nhttps://relay.example.com/v1\nsk-super-secret-1234\ncodex-mini",
        )
        .unwrap();
        let list = provider_list(&home).unwrap();
        assert!(list.contains("****1234"), "list={list}");
        assert!(!list.contains("sk-super-secret"), "列表不得泄露完整 API Key：{list}");
    }

    #[test]
    fn switch_transaction_rollback_and_journal_recovery_restore_old_config() {
        let home = tmp("rollback");
        let cfg = home.join(".codex/config.toml");
        let auth = home.join(".codex/auth.json");
        fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        fs::write(&cfg, "old-config").unwrap();
        fs::write(&auth, "old-auth").unwrap();
        let b1 = backup_file(&cfg).unwrap().unwrap();
        let b2 = backup_file(&auth).unwrap().unwrap();
        let pending = vec![
            PendingWrite { path: cfg.clone(), content: b"new-config".to_vec(), backup: Some(b1) },
            PendingWrite { path: auth.clone(), content: b"new-auth".to_vec(), backup: Some(b2) },
        ];
        // 模拟第一个文件已原子提交、第二个失败后回滚。
        atomic_write(&cfg, b"new-config").unwrap();
        rollback_pending(&pending).unwrap();
        assert_eq!(fs::read_to_string(&cfg).unwrap(), "old-config");
        assert_eq!(fs::read_to_string(&auth).unwrap(), "old-auth");

        // 模拟进程在提交中途被杀：重启后按事务日志恢复旧内容。
        atomic_write(&cfg, b"half-new").unwrap();
        write_switch_journal(&home, &pending).unwrap();
        recover_switch_journal(&home).unwrap();
        assert_eq!(fs::read_to_string(&cfg).unwrap(), "old-config");
        assert_eq!(fs::read_to_string(&auth).unwrap(), "old-auth");
        assert!(!switch_journal_path(&home).exists());
    }

    #[test]
    fn staged_commit_failure_leaves_no_temp_and_rollback_restores() {
        let home = tmp("stagefail");
        let ok_path = home.join("config.toml");
        let bad_path = home.join("auth-dir");
        fs::write(&ok_path, "old").unwrap();
        fs::create_dir_all(&bad_path).unwrap();
        let backup = backup_file(&ok_path).unwrap();
        let tmp_ok = stage_write(&ok_path, b"new").unwrap();
        let tmp_bad = stage_write(&bad_path, b"new").unwrap();
        commit_staged(&tmp_ok, &ok_path).unwrap();
        assert_eq!(fs::read_to_string(&ok_path).unwrap(), "new");
        // 第二个目标实际是目录，rename 必失败。
        assert!(commit_staged(&tmp_bad, &bad_path).is_err());
        let _ = fs::remove_file(&tmp_bad);
        let pending = vec![PendingWrite { path: ok_path.clone(), content: b"new".to_vec(), backup }];
        rollback_pending(&pending).unwrap();
        assert_eq!(fs::read_to_string(&ok_path).unwrap(), "old");
    }

    #[test]
    fn simulated_crash_after_profiles_commit_restores_config_and_active_together() {
        let home = tmp("crash_profiles");
        provider_put(&home, "qwen", "q1", "Q1\nhttps://q1.example.com\nk1\nqwen-max").unwrap();
        provider_put(&home, "qwen", "q2", "Q2\nhttps://q2.example.com\nk2\nqwen-plus").unwrap();
        provider_switch(&home, "qwen", "q1").unwrap();
        let cfg = home.join(".qwen/settings.json");
        let old_cfg = fs::read_to_string(&cfg).unwrap();
        let old_profiles = fs::read_to_string(providers_path(&home)).unwrap();
        assert!(old_profiles.contains("\tq1\tQ1\t") && old_profiles.contains("\tq1\t") && old_profiles.contains("\t1\n"));
        SIMULATE_CRASH_BEFORE_JOURNAL_DELETE.with(|c| c.set(true));
        let err = provider_switch(&home, "qwen", "q2").unwrap_err();
        assert!(err.contains("simulated crash"), "err={err}");
        // 模拟进程被杀后磁盘状态：配置与 profiles 都已是新值，journal 仍在。
        assert_ne!(fs::read_to_string(&cfg).unwrap(), old_cfg);
        let new_profiles = fs::read_to_string(providers_path(&home)).unwrap();
        assert_ne!(new_profiles, old_profiles);
        assert!(new_profiles.lines().any(|l| l.starts_with("qwen\tq2\t") && l.ends_with("\t1")));
        assert!(switch_journal_path(&home).is_file());
        // 启动恢复必须把配置文件和 active 记录一起回滚到旧状态。
        recover_switch_journal(&home).unwrap();
        assert_eq!(fs::read_to_string(&cfg).unwrap(), old_cfg);
        assert_eq!(fs::read_to_string(providers_path(&home)).unwrap(), old_profiles);
        assert!(fs::read_to_string(providers_path(&home)).unwrap().lines().any(|l| l.starts_with("qwen\tq1\t") && l.ends_with("\t1")));
        assert!(!switch_journal_path(&home).exists());
        // 恢复后仍可正常再次切换并成功清理 journal。
        provider_switch(&home, "qwen", "q2").unwrap();
        assert!(!switch_journal_path(&home).exists());
        assert!(fs::read_to_string(providers_path(&home)).unwrap().lines().any(|l| l.starts_with("qwen\tq2\t") && l.ends_with("\t1")));
    }

    #[test]
    fn failed_journal_recovery_keeps_journal_and_retry_completes() {
        let home = tmp("recovery_retry");
        let target = home.join("config.toml");
        fs::write(&target, "new-state").unwrap();
        let missing_backup = home.join("missing.backup");
        let pending = vec![PendingWrite {
            path: target.clone(),
            content: b"new-state".to_vec(),
            backup: Some(missing_backup.clone()),
        }];
        write_switch_journal(&home, &pending).unwrap();
        let err = recover_switch_journal(&home).unwrap_err();
        assert!(err.contains("已保留"), "err={err}");
        assert!(switch_journal_path(&home).is_file(), "恢复失败不得删除 journal");
        assert_eq!(fs::read_to_string(&target).unwrap(), "new-state");
        // 备份恢复可用后，同一份 journal 可继续恢复并最终清理。
        fs::write(&missing_backup, "old-state").unwrap();
        recover_switch_journal(&home).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "old-state");
        assert!(!switch_journal_path(&home).exists());
    }

    #[test]
    fn malformed_journal_is_preserved_for_manual_recovery() {
        let home = tmp("bad_journal");
        let jp = switch_journal_path(&home);
        fs::create_dir_all(jp.parent().unwrap()).unwrap();
        fs::write(&jp, "phase\trollback\nbroken-line-without-tab\n").unwrap();
        assert!(recover_switch_journal(&home).is_err());
        assert!(jp.is_file(), "损坏的 journal 不得被静默删除");
        assert_eq!(fs::read_to_string(&jp).unwrap(), "phase\trollback\nbroken-line-without-tab\n");
    }

    #[test]
    fn concurrent_put_switch_delete_are_serialized() {
        use std::sync::{Arc, Barrier};
        let home = tmp("concurrent_ops");
        for i in 0..4 {
            provider_put(
                &home,
                "qwen",
                &format!("p{i}"),
                &format!("P{i}\nhttps://p{i}.example.com\nkey{i}\nmodel{i}"),
            )
            .unwrap();
        }
        for i in 0..4 {
            provider_put(
                &home,
                "qwen",
                &format!("temp-{i}"),
                &format!("T{i}\nhttps://t{i}.example.com\ntkey{i}\nmodel{i}"),
            )
            .unwrap();
        }
        provider_switch(&home, "qwen", "p0").unwrap();
        let barrier = Arc::new(Barrier::new(5));
        let mut handles = Vec::new();
        {
            let (home, barrier) = (home.clone(), Arc::clone(&barrier));
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                for i in 0..8 {
                    provider_put(
                        &home,
                        "qwen",
                        &format!("new-{i}"),
                        &format!("N{i}\nhttps://n{i}.example.com\nnkey{i}\nmodel{i}"),
                    )
                    .unwrap();
                }
            }));
        }
        for target in ["p0", "p1", "p2"] {
            let (home, barrier, target) = (home.clone(), Arc::clone(&barrier), target.to_string());
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                for _ in 0..12 {
                    provider_switch(&home, "qwen", &target).unwrap();
                }
            }));
        }
        {
            let (home, barrier) = (home.clone(), Arc::clone(&barrier));
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                for i in 0..4 {
                    provider_delete(&home, "qwen", &format!("temp-{i}")).unwrap();
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        let list = provider_list(&home).unwrap();
        let rows: Vec<Vec<&str>> = list.lines().map(|l| l.split('\t').collect()).collect();
        for i in 0..4 {
            assert!(rows.iter().any(|r| r[1] == format!("p{i}")), "p{i} 丢失");
            assert!(!rows.iter().any(|r| r[1] == format!("temp-{i}")), "temp-{i} 未删除");
        }
        for i in 0..8 {
            assert!(rows.iter().any(|r| r[1] == format!("new-{i}")), "new-{i} 丢更新");
        }
        let active: Vec<&Vec<&str>> = rows.iter().filter(|r| r[6] == "1").collect();
        assert_eq!(active.len(), 1, "同一 app 只能有一个 active: {rows:?}");
        let active_row = active[0];
        assert!(["p0", "p1", "p2"].contains(&active_row[1]));
        let active_url = active_row[3];
        let cfg = fs::read_to_string(home.join(".qwen/settings.json")).unwrap();
        let compact: String = cfg.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(compact.contains(&format!("\"OPENAI_BASE_URL\":\"{active_url}\"")), "配置与 active 不一致：active={active:?} cfg={cfg}");
        assert!(!switch_journal_path(&home).exists());
    }

    #[test]
    fn concurrent_journal_recovery_is_serialized() {
        use std::sync::{Arc, Barrier};
        let home = tmp("concurrent_recover");
        let target = home.join(".qwen/settings.json");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, "old-config").unwrap();
        let backup = backup_file(&target).unwrap().unwrap();
        let pending = vec![PendingWrite {
            path: target.clone(),
            content: b"half-new".to_vec(),
            backup: Some(backup),
        }];
        atomic_write(&target, b"half-new").unwrap();
        write_switch_journal(&home, &pending).unwrap();
        let barrier = Arc::new(Barrier::new(4));
        let mut handles = Vec::new();
        for _ in 0..4 {
            let (home, barrier) = (home.clone(), Arc::clone(&barrier));
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                recover_switch_journal(&home)
            }));
        }
        for h in handles {
            h.join().unwrap().unwrap();
        }
        assert_eq!(fs::read_to_string(&target).unwrap(), "old-config");
        assert!(!switch_journal_path(&home).exists());
    }
}
