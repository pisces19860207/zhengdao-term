// 证道终端第一方原型 · zd_vseat host 进程入口（--suite 探针 / --host 交互）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 第一方 Rust，零第三方 crate；仅用于 T35 A vseat 原型候选验证。
// 注意：本 bin 依赖 `zd_vseat::suite`，Cargo.toml 以 `required-features = ["suite"]` 门控，
// 构建/运行须显式 `--features suite`（默认构建不产出探针 bin，也不把套件编入生产库）。

#[cfg(unix)]
use std::io::Read;
#[cfg(unix)]
use std::io::Write;
#[cfg(unix)]
use std::process::ExitCode;
#[cfg(unix)]
use std::sync::mpsc;
#[cfg(unix)]
use std::time::Duration;

#[cfg(unix)]
fn usage() -> ! {
    eprintln!(
        "usage: zd_vseat_host --launcher PATH --preload PATH --root PATH --binds STR \
         [--host-root PATH] [--seat-file PATH] (--suite | --host GUEST [ARGS...])"
    );
    std::process::exit(2);
}

#[cfg(unix)]
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let mut suite_mode = false;
    let mut host_mode = false;
    let mut launcher = String::new();
    let mut preload = String::new();
    let mut root = String::new();
    let mut binds = String::new();
    let mut host_root = String::new();
    let mut seat_file = "/data/local/tmp/zd_vseat_seat.bin".to_string();
    let mut guest: Option<String> = None;
    let mut guest_args: Vec<String> = Vec::new();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--suite" => {
                suite_mode = true;
                i += 1;
            }
            "--host" => {
                host_mode = true;
                i += 1;
                if i >= args.len() {
                    usage();
                }
                guest = Some(args[i].clone());
                i += 1;
                guest_args = args[i..].to_vec();
                break;
            }
            "--launcher" => {
                launcher = args.get(i + 1).cloned().unwrap_or_default();
                i += 2;
            }
            "--preload" => {
                preload = args.get(i + 1).cloned().unwrap_or_default();
                i += 2;
            }
            "--root" => {
                root = args.get(i + 1).cloned().unwrap_or_default();
                i += 2;
            }
            "--binds" => {
                binds = args.get(i + 1).cloned().unwrap_or_default();
                i += 2;
            }
            "--host-root" => {
                host_root = args.get(i + 1).cloned().unwrap_or_default();
                i += 2;
            }
            "--seat-file" => {
                seat_file = args.get(i + 1).cloned().unwrap_or_default();
                i += 2;
            }
            _ => usage(),
        }
    }
    // M6a：preload 可省略（静态内嵌引擎启动器，无 LD_PRELOAD）。
    if launcher.is_empty() || root.is_empty() || binds.is_empty() {
        usage();
    }
    if suite_mode {
        let base = zd_vseat::suite::BaseConfig {
            launcher,
            preload,
            root,
            binds,
            host_root,
            seat_file,
        };
        let mut s = zd_vseat::suite::Suite::new(base);
        let ok = s.run();
        return if ok {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(1)
        };
    }
    if host_mode {
        let guest = guest.unwrap_or_else(|| usage());
        let cfg = zd_vseat::unix::SessionConfig {
            launcher,
            preload,
            root,
            binds,
            host_root,
            seat_file,
            guest_path: guest,
            guest_args,
            extra_env: Vec::new(),
            cwd: "/".to_string(),
            cell_width: 0,
            cell_height: 0,
        };
        let mut session = match zd_vseat::unix::Session::spawn(&cfg, true) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("zd_vseat_host: spawn failed: {}", e);
                return ExitCode::from(125);
            }
        };
        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        std::thread::spawn(move || {
            let mut stdin = std::io::stdin();
            let mut buf = [0u8; 1024];
            loop {
                match stdin.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if tx.send(buf[..n].to_vec()).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });
        let exit_code = loop {
            while let Ok(chunk) = rx.try_recv() {
                let _ = session.feed(&chunk);
            }
            if let Some(st) = session.wait_exit(Duration::from_millis(20)) {
                break st.code().unwrap_or(128).min(255) as u8;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let _ = session.wait_closed(Duration::from_millis(500));
        let _ = std::io::stdout().flush();
        return ExitCode::from(exit_code);
    }
    usage()
}

#[cfg(not(unix))]
fn main() {
    eprintln!("zd_vseat_host is a Unix/Android-only test host");
    std::process::exit(2);
}
