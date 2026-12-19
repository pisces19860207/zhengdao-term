// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
// PC 侧验证：合成包（zstd+gzip 双壳）端到端解压 + 边界用例。
// 真机端到端由设备侧自检程序对同一真实 rootfs 归档验证。
//
// 2026-12：zstd 编解码改为纯 Rust（ruzstd 只解码），测试里的 zstd 包由下面的
// `zstd_raw_frame` 合成（合法 zstd 帧，Raw block 不经压缩）；另有
// `真实压缩zstd帧_经ruzstd解码` 用一份真压缩帧验证压缩块解码路径。

use crate::extract::{extract_pipeline, extract_pipeline_skip, link_stays_inside, ExtractError};
use std::fs;
use std::path::Path;

// 合成一个 .tar.zst / .tar.gz：目录 + 普通文件 + symlink + 硬链接（后置源，覆盖二阶段补齐）
fn make_archive(dir: &Path, name: &str, gz: bool) -> (PathBuf, String) {
    let tar_path = dir.join(format!("{name}.tar"));
    let mut builder = tar::Builder::new(fs::File::create(&tar_path).unwrap());

    let base = "data";
    fs::create_dir_all(dir.join("src")).unwrap();

    // 目录条目 ./data/
    let mut hdr_dir = tar::Header::new_gnu();
    hdr_dir.set_size(0);
    hdr_dir.set_entry_type(tar::EntryType::Directory);
    hdr_dir.set_mode(0o755);
    hdr_dir.set_cksum();
    builder.append_data(&mut hdr_dir, format!("{base}/"), io::empty()).unwrap();

    // 普通文件 ./data/hello.txt
    let content = b"hello zhengdao extract\n".repeat(100);
    let mut hdr = tar::Header::new_gnu();
    hdr.set_size(content.len() as u64);
    hdr.set_entry_type(tar::EntryType::Regular);
    hdr.set_mode(0o644);
    hdr.set_cksum();
    builder.append_data(&mut hdr, format!("{base}/hello.txt"), &content[..]).unwrap();

    // 大文件（跨多块读）
    let big = vec![0xA5u8; 300_000];
    let mut hdr_big = tar::Header::new_gnu();
    hdr_big.set_size(big.len() as u64);
    hdr_big.set_mode(0o644);
    hdr_big.set_cksum();
    builder.append_data(&mut hdr_big, format!("{base}/big.bin"), &big[..]).unwrap();

    // symlink ./data/link → hello.txt
    // ⚠️ linkname 必须是**相对链接所在目录**的路径（tar 规范如此；GNU tar 也照磁盘原样记录），
    //    所以这里是 "hello.txt"，不是根相对的 "data/hello.txt"。
    //    写成根相对时，Windows host 走"空文件回退"分支、对称链接的断言被 cfg 掉，看不出来；
    //    只有 unix 会现形：symlink 落在 out/data/link、内容 "data/hello.txt"
    //    → 解析到 out/data/data/hello.txt，读穿失败。
    //    （这正是本文件接进 CI 后第一个被抓到的坑——见 docs/ERRATA.md E-028。）
    let mut hdr_link = tar::Header::new_gnu();
    hdr_link.set_size(0);
    hdr_link.set_entry_type(tar::EntryType::Symlink);
    hdr_link.set_link_name("hello.txt").unwrap();
    hdr_link.set_mode(0o777);
    hdr_link.set_cksum();
    builder.append_data(&mut hdr_link, format!("{base}/link"), io::empty()).unwrap();

    // 硬链接 ./data/hardlink → big.bin（后置源已存在，直接复制路径）
    let mut hdr_hard = tar::Header::new_gnu();
    hdr_hard.set_size(big.len() as u64);
    hdr_hard.set_entry_type(tar::EntryType::Link);
    hdr_hard.set_link_name(format!("{base}/big.bin")).unwrap();
    hdr_hard.set_mode(0o644);
    hdr_hard.set_cksum();
    builder.append_data(&mut hdr_hard, format!("{base}/hardlink"), &big[..]).unwrap();

    builder.finish().unwrap();
    drop(builder);

    // 压缩壳
    let (arch_path, sha);
    if gz {
        arch_path = dir.join(format!("{name}.tar.gz"));
        let enc = flate2::write::GzEncoder::new(fs::File::create(&arch_path).unwrap(), flate2::Compression::default());
        let mut enc = enc;
        io::copy(&mut fs::File::open(&tar_path).unwrap(), &mut enc).unwrap();
        enc.finish().unwrap();
    } else {
        arch_path = dir.join(format!("{name}.tar.zst"));
        let raw = fs::read(&tar_path).unwrap();
        fs::write(&arch_path, zstd_raw_frame(&raw)).unwrap();
    }
    // SHA256
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(&fs::read(&arch_path).unwrap());
    sha = crate::hexcodec::encode(h.finalize());
    let _ = tar_path;
    (arch_path, sha)
}

use std::io;

/// 合成一个合法 zstd 帧（RFC 8878）：单段帧 + 若干 Raw block（不经压缩）。
/// 只用于测试构造动态内容的归档；压缩块解码另见 `真实压缩zstd帧_经ruzstd解码`。
fn zstd_raw_frame(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x28, 0xB5, 0x2F, 0xFD];
    out.push(0x80 | 0x20); // FHD: FCS_field_size=4 字节 | Single_Segment_flag=1
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    let chunks: Vec<&[u8]> = data.chunks(64 * 1024).collect();
    if chunks.is_empty() {
        out.extend_from_slice(&[1, 0, 0]); // last=1, Raw, size=0
    } else {
        for (i, chunk) in chunks.iter().enumerate() {
            let last = if i + 1 == chunks.len() { 1u32 } else { 0 };
            let hdr: u32 = last | (0 << 1) | ((chunk.len() as u32) << 3);
            out.extend_from_slice(&hdr.to_le_bytes()[..3]);
            out.extend_from_slice(chunk);
        }
    }
    out
}

use std::path::PathBuf;

#[test]
fn 端到端_zstd包解压_文件树完整() {
    let dir = std::env::temp_dir().join(format!("zext_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let (arch, sha) = make_archive(&dir, "test_zstd", false);
    let out = dir.join("out");

    let mut progress_seen = 0u64;
    let report = extract_pipeline(
        &arch, &out, Some(&sha),
        &mut |p| { progress_seen = p.entries; },
    ).unwrap();

    assert_eq!(report.entries, 5, "条目数异常: {}", report.entries);
    assert!(report.bytes_written >= 600_000);
    assert!(progress_seen > 0);
    assert!(out.join("data/hello.txt").is_file());
    assert!(out.join("data/big.bin").is_file());
    assert!(out.join("data/link").exists());       // symlink 落位
    assert!(out.join("data/hardlink").is_file());  // 硬链接复制落地
    #[cfg(unix)]
    {
        // unix：真 symlink —— 先断言 linkname 原样落盘，再断言 read 穿透到同目录的 hello.txt。
        // 这一段**只在 Linux 上真正跑过**（Windows 走下面的空文件回退、整块被 cfg 掉），
        // 所以它是"把 cargo test 接进 CI"的直接收益：linkname 一旦被改成根相对，
        // 这里立刻会以 out/data/data/hello.txt 不存在而失败。
        assert_eq!(
            fs::read_link(out.join("data/link")).unwrap(),
            Path::new("hello.txt")
        );
        assert_eq!(
            fs::read(out.join("data/link")).unwrap(),
            fs::read(out.join("data/hello.txt")).unwrap()
        );
        assert_eq!(report.semantics.symlinks_preserved, 1);
        assert_eq!(report.semantics.symlinks_degraded, 0);
        assert!(report.semantics.hardlinks_preserved >= 1, "Unix 上应尝试真正保留硬链接");
        use std::os::unix::fs::MetadataExt;
        let a = fs::metadata(out.join("data/big.bin")).unwrap();
        let b = fs::metadata(out.join("data/hardlink")).unwrap();
        assert_eq!((a.dev(), a.ino()), (b.dev(), b.ino()), "硬链接关系应保留为同一 inode");
    }
    // windows host：symlink 走空文件回退（提取器语义），存在即可
    #[cfg(not(unix))]
    {
        assert_eq!(fs::metadata(out.join("data/link")).unwrap().len(), 0);
        assert_eq!(report.semantics.symlinks_degraded, 1);
        assert!(report.semantics.hardlinks_copied >= 1);
    }
    // 语义报告必须显式反映降级，不能把“解包成功”伪装成全属性无损。
    assert!(!report.semantics.is_lossless());
    let sj = report.semantics.to_json();
    assert!(sj.contains("\"symlinksPreserved\"") && sj.contains("\"lossless\":false"), "{sj}");
    assert_eq!(report.archive_sha256, sha);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn 端到端_gzip包_兜底壳() {
    let dir = std::env::temp_dir().join(format!("zext_gz_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let (arch, sha) = make_archive(&dir, "test_gz", true);
    let out = dir.join("out");
    extract_pipeline(&arch, &out, Some(&sha), &mut |_| {}).unwrap();
    assert!(out.join("data/hello.txt").is_file());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn sha不匹配_报错且不落盘内容() {
    let dir = std::env::temp_dir().join(format!("zext_bad_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let (arch, _real_sha) = make_archive(&dir, "test_bad", false);
    let out = dir.join("out");
    let err = extract_pipeline(&arch, &out, Some(&"0".repeat(64)), &mut |_| {}).unwrap_err();
    match err {
        ExtractError::ShaMismatch { actual, .. } => assert_eq!(actual.len(), 64),
        e => panic!("应为 ShaMismatch，实际 {e:?}"),
    }
    // 校验在解压前——失败时目标目录不应有任何内容落盘
    let landed = fs::read_dir(&out).map(|rd| rd.count()).unwrap_or(0);
    assert_eq!(landed, 0, "SHA 失败不应落盘");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn 路径穿越_拒绝() {
    let dir = std::env::temp_dir().join(format!("zext_trav_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    // 手工构造 USTAR 头（tar crate 在 append 阶段就拒绝 .. 路径——
    // 必须绕过它才能测到我们管线的穿越防御）
    fn evil_entry() -> Vec<u8> {
        let mut hdr = [0u8; 512];
        let name = b"../evil.txt";
        hdr[..name.len()].copy_from_slice(name);
        hdr[100..108].copy_from_slice(b"0000644\0");        // mode
        hdr[108..116].copy_from_slice(b"0000000\0");    // uid
        hdr[116..124].copy_from_slice(b"0000000\0");    // gid
        hdr[124..136].copy_from_slice(b"00000000004\0");    // size = 4 (octal)
        hdr[136..148].copy_from_slice(b"00000000000\0");    // mtime
        hdr[148..156].copy_from_slice(b"        ");         // chksum 占位（空格）
        hdr[156] = b'0';                                     // typeflag: 普通文件
        hdr[257..263].copy_from_slice(b"ustar\0");
        hdr[263..265].copy_from_slice(b"00");
        let sum: u32 = hdr.iter().map(|&b| b as u32).sum();
        hdr[148..156].copy_from_slice(format!("{:06o}\0 ", sum).as_bytes());
        let mut out = hdr.to_vec();
        out.extend_from_slice(b"evil");
        out.extend(std::iter::repeat(0u8).take(508));       // 补齐 block
        out
    }
    let zst = dir.join("evil.tar.zst");
    fs::write(&zst, zstd_raw_frame(&evil_entry())).unwrap();

    let out = dir.join("out");
    // 安全属性本身：解压必须失败，且 ../evil.txt 绝不落到 out 目录之外
    assert!(extract_pipeline(&zst, &out, None, &mut |_| {}).is_err());
    assert!(!dir.join("evil.txt").exists(), "穿越文件落到了目标目录外");
    assert!(!out.join("evil.txt").exists());
    fs::remove_dir_all(&dir).ok();
}

// ── 补丁路径（E-050）：纯 tar 壳 + 跳过成员 ────────────────────────────────

#[test]
fn 纯tar包_无压缩壳_直接解压() {
    let dir = std::env::temp_dir().join(format!("zext_plain_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    // make_archive 先写 <name>.tar 再套压缩壳 —— 那个 .tar 就是纯 tar，直接拿来用。
    // 补丁包（androidTest 用 commons-compress 直写）正是这个形状：没有 zstd/gzip 魔数。
    let (_arch, _sha) = make_archive(&dir, "test_plain", false);
    let tar_path = dir.join("test_plain.tar");
    assert!(tar_path.is_file(), "合成 tar 不在: {}", tar_path.display());
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(&fs::read(&tar_path).unwrap());
    let tar_sha = crate::hexcodec::encode(h.finalize());

    let out = dir.join("out");
    let report = extract_pipeline(&tar_path, &out, Some(&tar_sha), &mut |_| {}).unwrap();

    assert_eq!(report.entries, 5, "条目数异常: {}", report.entries);
    assert_eq!(report.skipped, 0);
    assert_eq!(report.archive_sha256, tar_sha, "纯 tar 的 SHA 也要前置校验");
    assert!(out.join("data/hello.txt").is_file());
    assert!(out.join("data/big.bin").is_file());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn 跳过成员_不落盘且计入skipped() {
    let dir = std::env::temp_dir().join(format!("zext_skip_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    // 用 zstd 包（生产形状：压缩壳 + SHA 对账 + 跳过清单一起走）
    let (arch, sha) = make_archive(&dir, "test_skip", false);
    let out = dir.join("out");
    let skip = vec!["data/hello.txt".to_string()];

    let report = extract_pipeline_skip(&arch, &out, Some(&sha), &skip, &mut |_| {}).unwrap();

    assert_eq!(report.skipped, 1, "跳过计数");
    assert_eq!(report.entries, 4, "被跳过的成员不该计入 entries");
    assert!(
        !out.join("data/hello.txt").exists(),
        "被跳过的成员不该落盘（补丁元数据就是这么处理的）"
    );
    assert!(out.join("data/big.bin").is_file(), "其余成员照常落盘");
    assert_eq!(report.archive_sha256, sha, "跳过成员不影响归档整体 SHA");
    fs::remove_dir_all(&dir).ok();
}

// ── 空归档兜底（BUG-1）：0 条目 = 错误，不是成功 ──────────────────────────

#[test]
fn 空tar_报错而不是当成装成功() {
    let dir = std::env::temp_dir().join(format!("zext_empty_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    // 合法但**一条成员都没有**的 tar：1024 个 0 字节 = 两个结束块（USTAR 的空归档）。
    // 这正是"能通过 tar 解析、但什么都没解出来"的形状 —— 以前 Rust 路径会 Ok(entries=0)。
    let tar_path = dir.join("empty.tar");
    fs::write(&tar_path, vec![0u8; 1024]).unwrap();
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(&fs::read(&tar_path).unwrap());
    let tar_sha = crate::hexcodec::encode(h.finalize());

    let out = dir.join("out");
    let err = extract_pipeline(&tar_path, &out, Some(&tar_sha), &mut |_| {}).unwrap_err();
    match err {
        ExtractError::EmptyArchive { skipped } => assert_eq!(skipped, 0),
        e => panic!("应为 EmptyArchive，实际 {e:?}"),
    }
    // 消息里必须带 Kotlin 侧认的那句话（EMPTY_ARCHIVE_MARK = "归档不含任何条目"）
    let msg = ExtractError::EmptyArchive { skipped: 0 }.to_string();
    assert!(
        msg.contains("归档不含任何条目"),
        "Kotlin 靠这句话分流，不能改: {msg}"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn 成员全被跳过_同样报空归档() {
    let dir = std::env::temp_dir().join(format!("zext_allskip_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let (arch, sha) = make_archive(&dir, "test_allskip", false);
    let out = dir.join("out");
    // make_archive 的 5 个成员全进 skip_names ⇒ 可落盘 0 条
    let skip: Vec<String> = ["data/", "data/hello.txt", "data/big.bin", "data/link", "data/hardlink"]
        .iter()
        .map(|s| s.to_string())
        .collect();

    let err = extract_pipeline_skip(&arch, &out, Some(&sha), &skip, &mut |_| {}).unwrap_err();
    match err {
        ExtractError::EmptyArchive { skipped } => {
            assert_eq!(skipped, 5, "被跳过的成员数应如实报出")
        }
        e => panic!("应为 EmptyArchive，实际 {e:?}"),
    }
    fs::remove_dir_all(&dir).ok();
}

/// 加固-1（E-085）：软链 linkname 的边界判定 —— 纯词法，与 Kotlin 版
/// `PathGuard.linkStaysInside` 同判据、同用例（两版必须一起漂）。
#[test]
fn 软链目标必须落在解压根内() {
    let root = Path::new("/tmp/zd-link-guard/rootfs");
    let link = root.join("usr/lib/aarch64-linux-gnu/libfoo.so");

    // Debian 里绝大多数软链就是这个形状：相对链接所在目录
    assert!(link_stays_inside(root, &link, Path::new("libfoo.so.1.2.3")));
    // 用 .. 走回根内其它目录：合法（基础镜像里常见）
    assert!(link_stays_inside(
        root,
        &link,
        Path::new("../../../lib/libfoo.so.1")
    ));
    // 一路 .. 出去：拒（链接所在目录在根下 3 层，6 个 .. 已经翻到 /）
    assert!(!link_stays_inside(
        root,
        &link,
        Path::new("../../../../../../etc/passwd")
    ));
    // 空 linkname 没有合法语义
    assert!(!link_stays_inside(root, &link, Path::new("")));
}

/// 绝对形式的 linkname 按 **guest 根**（= 解压根）解释。
/// 只跑 unix：Windows 上 `Path::is_absolute()` 对 `/lib/x` 返回 false（没有盘符），
/// 那是宿主差异、不是判据本身；Kotlin 侧同判据用 `startsWith("/")` 判绝对，
/// 与 Android/unix 的语义一致。
#[cfg(unix)]
#[test]
fn 绝对形式的软链按解压根解释() {
    let root = Path::new("/tmp/zd-link-guard/rootfs");
    let link = root.join("lib64/ld-linux-aarch64.so.1");
    assert!(link_stays_inside(
        root,
        &link,
        Path::new("/lib/aarch64-linux-gnu/ld-linux-aarch64.so.1")
    ));
    assert!(!link_stays_inside(root, &link, Path::new("/../../etc/passwd")));
}

/// 手工构造 USTAR 头：tar crate 在 append 阶段会自己拒绝含 `..` 或绝对路径的
/// linkname，必须绕过它才能测到管线的防御（同 `路径穿越_拒绝` 的做法）。
fn ustar_entry(name: &str, typeflag: u8, linkname: &str, content: &[u8]) -> Vec<u8> {
    let mut hdr = [0u8; 512];
    hdr[..name.len()].copy_from_slice(name.as_bytes());
    // 目录项也要带可进入的权限：Linux 非 root 下 0644 的目录没法在里面创建子项（CI #106）。
    hdr[100..108].copy_from_slice(if typeflag == b'5' { b"0000755\0" } else { b"0000644\0" }); // mode
    hdr[108..116].copy_from_slice(b"0000000\0"); // uid
    hdr[116..124].copy_from_slice(b"0000000\0"); // gid
    hdr[124..136].copy_from_slice(format!("{:011o}\0", content.len()).as_bytes());
    hdr[136..148].copy_from_slice(b"00000000000\0"); // mtime
    hdr[148..156].copy_from_slice(b"        "); // chksum 占位
    hdr[156] = typeflag;
    hdr[157..157 + linkname.len()].copy_from_slice(linkname.as_bytes());
    hdr[257..263].copy_from_slice(b"ustar\0");
    hdr[263..265].copy_from_slice(b"00");
    let sum: u32 = hdr.iter().map(|&b| b as u32).sum();
    hdr[148..156].copy_from_slice(format!("{:06o}\0 ", sum).as_bytes());
    let mut out = hdr.to_vec();
    out.extend_from_slice(content);
    let pad = (512 - content.len() % 512) % 512;
    out.extend(std::iter::repeat(0u8).take(pad));
    out
}

/// §B 顺序 20（2026-10-12）：`EntryType::Link` 的**源路径**也必须落在解压根内。
///
/// 成员名一直有 `check_path_inside`（见 `路径穿越_拒绝`），但硬链接的 `linkName` 没有；
/// 而落盘走的是 `fs::copy`（不是真硬链）⇒ 越界的源 = 「把树外文件的内容复制进环境目录」。
/// 与 Kotlin 版 `RootfsInstaller` 同一判据、同一用例（两版必须一起漂）。
#[test]
fn 硬链接源越界_不落盘() {
    let dir = std::env::temp_dir().join(format!("zext_hardlink_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    // 解压根**之外**的"机密"：data/leak.txt 的 `../../../secret.txt` 正好翻到它
    fs::write(dir.join("secret.txt"), b"TOP-SECRET").unwrap();

    let zst = dir.join("hl.tar.zst");
    let mut raw = Vec::new();
    raw.extend(ustar_entry("data/ok.txt", b'0', "", b"ok"));
    raw.extend(ustar_entry("data/leak.txt", b'1', "../../../secret.txt", b""));
    raw.extend(std::iter::repeat(0u8).take(1024)); // 归档结束块
    fs::write(&zst, zstd_raw_frame(&raw)).unwrap();

    let out = dir.join("out");
    extract_pipeline(&zst, &out, None, &mut |_| {}).unwrap();

    assert!(out.join("data/ok.txt").is_file(), "正常成员应照常解出");
    assert!(
        !out.join("data/leak.txt").exists(),
        "硬链接源越界，却把树外内容复制了进来"
    );
    assert!(!out.join("secret.txt").exists(), "树外机密不得进入解压根");
    fs::remove_dir_all(&dir).ok();
}

/// A1：硬链 linkname 相对归档根，不能用软链语义（相对链接所在目录）判。
/// 形状：entry name = x/link，linkname = ../evil；树外存在 ../evil 文件。
/// 旧判据 base=root/x 吸收 .. 得 root/evil（放行），实际 src=root/../evil（树外）→ 复制泄漏。
#[test]
fn 硬链接_linkname相对归档根_不能借软链语义穿越() {
    let dir = std::env::temp_dir().join(format!("zext_hardlink_a1_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("evil"), b"SECRET-OUTSIDE").unwrap();

    let zst = dir.join("hl.tar");
    let mut raw = Vec::new();
    raw.extend(ustar_entry("x/ok.txt", b'0', "", b"ok"));
    raw.extend(ustar_entry("x/link", b'1', "../evil", b""));
    raw.extend(std::iter::repeat(0u8).take(1024));
    fs::write(&zst, &raw).unwrap();

    let out = dir.join("out");
    extract_pipeline(&zst, &out, None, &mut |_| {}).unwrap();
    assert!(out.join("x/ok.txt").is_file());
    assert!(!out.join("x/link").exists(), "借 ../ 逃出解压根的硬链不得落盘");
    assert_eq!(fs::read(dir.join("evil")).unwrap(), b"SECRET-OUTSIDE");
    let _ = fs::remove_dir_all(&dir);
}

/// B6：越界软链必须显式报错，不能静默放空普通文件占位。
#[test]
fn 越界软链_整包报错不静默占位() {
    let dir = std::env::temp_dir().join(format!("zext_symlink_b6_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let tar_path = dir.join("sym.tar");
    let mut raw = Vec::new();
    raw.extend(ustar_entry("data/ok.txt", b'0', "", b"ok"));
    raw.extend(ustar_entry("data/esc", b'2', "../../../etc/passwd", b""));
    raw.extend(std::iter::repeat(0u8).take(1024));
    fs::write(&tar_path, &raw).unwrap();

    let out = dir.join("out");
    let err = extract_pipeline(&tar_path, &out, None, &mut |_| {}).unwrap_err();
    match err {
        ExtractError::BadArchive(msg) => assert!(msg.contains("越界符号链接"), "{msg}"),
        e => panic!("应为 BadArchive，实际 {e:?}"),
    }
    let _ = fs::remove_dir_all(&dir);
}

/// 第⑬刀 R-04：EmptyArchive 兜底必须按「实际写出的成员数」判，不能按「解析到的成员数」。
///
/// 归档里唯一成员是被拒的越界硬链时：entries=1（解析到了）但 written=0（什么都没落盘）。
/// 旧代码用 entries 判 ⇒ 兜底失效，空环境被当成"装好了"。这正是 BUG-1/E-083 想拦的事。
#[test]
fn 越界硬链不算写出_空归档兜底不失效() {
    let dir = std::env::temp_dir().join(format!("zext_r04_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();

    let zst = dir.join("r04.tar.zst");
    let mut raw = Vec::new();
    // 唯一成员：硬链，linkname 越界（data/ 下翻 3 层出根）⇒ 主循环 continue
    raw.extend(ustar_entry("data/leak.txt", b'1', "../../../secret.txt", b""));
    raw.extend(std::iter::repeat_n(0u8, 1024)); // 归档结束块
    fs::write(&zst, zstd_raw_frame(&raw)).unwrap();

    let out = dir.join("out");
    let result = extract_pipeline(&zst, &out, None, &mut |_| {});

    assert!(
        matches!(result, Err(ExtractError::EmptyArchive { .. })),
        "只含被拒硬链的归档应报 EmptyArchive，实际: {:?}",
        result
    );
    assert!(!out.join("data/leak.txt").exists(), "越界硬链不得落盘");
    fs::remove_dir_all(&dir).ok();
}

/// 第⑬刀 R-02：写前先删目标 —— 目标若已是硬链接（与树外原件共享 inode），
/// `File::create`/`fs::copy` 是"写穿"语义，改的是共享 inode，树外原件跟着被改。
/// 用真硬链复现：预置 out/victim.txt 与树外原件同 inode，再解包同名成员。
#[test]
fn 同名覆写_不写穿已有的硬链接目标() {
    let dir = std::env::temp_dir().join(format!("zext_r02_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let outside = dir.join("outside_original.txt");
    fs::write(&outside, b"OUTSIDE-ORIGINAL").unwrap();

    let out = dir.join("out");
    fs::create_dir_all(&out).unwrap();
    // 预置：out/victim.txt 与树外原件是同一 inode（真硬链，NTFS/ext4 都支持）
    fs::hard_link(&outside, out.join("victim.txt")).unwrap();

    // 构造 tar：一个普通成员 victim.txt（覆盖写），内容 NEW-CONTENT
    let zst = dir.join("r02.tar.zst");
    let mut raw = Vec::new();
    raw.extend(ustar_entry("victim.txt", b'0', "", b"NEW-CONTENT"));
    raw.extend(std::iter::repeat_n(0u8, 1024)); // 归档结束块
    fs::write(&zst, zstd_raw_frame(&raw)).unwrap();

    extract_pipeline(&zst, &out, None, &mut |_| {}).unwrap();

    assert_eq!(
        fs::read(out.join("victim.txt")).unwrap(),
        b"NEW-CONTENT",
        "同名成员应正常覆写"
    );
    assert_eq!(
        fs::read(&outside).unwrap(),
        b"OUTSIDE-ORIGINAL",
        "树外原件被写穿 —— 与 victim.txt 共享的 inode 被改了"
    );
    fs::remove_dir_all(&dir).ok();
}

/// RootfsDelta 专项：覆盖更新/新增/删除清单/元数据跳过四类操作组合。
#[test]
fn 增量补丁_更新新增与删除清单组合() {
    let dir = std::env::temp_dir().join(format!("zext_delta_matrix_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let out = dir.join("out");
    fs::create_dir_all(out.join("etc")).unwrap();
    fs::create_dir_all(out.join("usr/bin")).unwrap();
    fs::write(out.join("etc/old.conf"), b"old-content").unwrap();
    fs::write(out.join("usr/bin/remove-me"), b"bye").unwrap();

    let zst = dir.join("patch.tar.zst");
    let mut raw = Vec::new();
    raw.extend(ustar_entry(
        ".zhengdao-patch-info",
        b'0',
        "",
        b"zhengdao-patch v1\nbase=0123456789abcdef\nnew=fedcba9876543210\ndeletes=1\nusr/bin/remove-me\n",
    ));
    raw.extend(ustar_entry("etc/old.conf", b'0', "", b"new-content"));
    raw.extend(ustar_entry("usr/share/new.txt", b'0', "", b"added"));
    raw.extend(std::iter::repeat_n(0u8, 1024));
    fs::write(&zst, zstd_raw_frame(&raw)).unwrap();

    let skip = vec![".zhengdao-patch-info".to_string()];
    let report = extract_pipeline_skip(&zst, &out, None, &skip, &mut |_| {}).unwrap();
    assert_eq!(report.entries, 2);
    assert_eq!(report.skipped, 1);
    assert!(!out.join(".zhengdao-patch-info").exists());

    assert_eq!(fs::read(out.join("etc/old.conf")).unwrap(), b"new-content");
    assert_eq!(fs::read(out.join("usr/share/new.txt")).unwrap(), b"added");

    crate::ops::dispatch(
        "fs.delete_relative",
        Some(out.to_string_lossy().as_ref()),
        Some("usr/bin/remove-me"),
        None,
        None,
    )
    .unwrap();
    // Windows 宿主的 POSIX 延迟删除会等进程退出才释放目录项，无法在进程内用 exists() 复验；
    // Android/Linux 上必须立即可见地删掉。
    #[cfg(not(windows))]
    assert!(!out.join("usr/bin/remove-me").exists());
    assert!(out.join("etc/old.conf").exists());
    fs::remove_dir_all(&dir).ok();
}

/// 增量补丁同路径类型转换：文件→目录、目录→文件都必须能成功覆盖。
#[cfg(unix)]
#[test]
fn 同路径类型转换_文件目录互换() {
    let dir = std::env::temp_dir().join(format!("zext_typechange_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let out = dir.join("out");
    fs::create_dir_all(out.join("olddir")).unwrap();
    fs::write(out.join("olddir/stale.txt"), b"old").unwrap();
    fs::write(out.join("oldfile"), b"old-file").unwrap();

    let zst = dir.join("typechange.tar.zst");
    let mut raw = Vec::new();
    raw.extend(ustar_entry("oldfile/", b'5', "", b""));
    raw.extend(ustar_entry("oldfile/new.txt", b'0', "", b"new-inside"));
    raw.extend(ustar_entry("olddir", b'0', "", b"now-a-file"));
    raw.extend(std::iter::repeat_n(0u8, 1024));
    fs::write(&zst, zstd_raw_frame(&raw)).unwrap();

    extract_pipeline(&zst, &out, None, &mut |_| {}).unwrap();
    assert!(out.join("oldfile").is_dir(), "文件应被目录替换");
    assert_eq!(fs::read(out.join("oldfile/new.txt")).unwrap(), b"new-inside");
    assert_eq!(fs::read(out.join("olddir")).unwrap(), b"now-a-file", "目录应被文件替换");
    fs::remove_dir_all(&dir).ok();
}

/// 第⑬刀 R-03 端到端：绝对 linkname 的硬链必须按 guest 根（= 解压根）解释。
///
/// 为什么必须走完整通路：谓词用例（`link_stays_inside` 判据）绿了不等于通路绿 ——
/// 判据过了之后 join 一步照样能把基底换掉、读到宿主文件（E-128 同款"谓词绿通路红"坑）。
/// 这里造一个含「绝对 linkname 硬链」的真 tar 跑完整 extract，断言：
///   1. 树内绝对 linkname 按解压根解释（内容来自树内文件）—— 旧代码 join 换基底
///      后取不到，本断言在 Windows/Unix 上都红；
///   2. 指向树外的绝对 linkname 读不到树外内容 —— unix 上旧代码 join 后正好
///      命中宿主哨兵、必红；Windows 上 join 落到盘符根通常命中不了（平台差异，
///      此条在 Windows 允许通过，真机 Android 是 unix 语义）；
///   3. 树外哨兵原封不动、解压根外无任何新增文件。
#[test]
fn 端到端_绝对linkname硬链_按解压根解释且不出树() {
    let dir = std::env::temp_dir().join(format!("zext_r03_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    // 树外哨兵：旧代码会把绝对 linkname join 成宿主路径、把它的内容读进树里
    let outside = dir.join("outside_secret.txt");
    fs::write(&outside, b"OUTSIDE-SECRET-CONTENT").unwrap();

    let zst = dir.join("r03.tar.zst");
    let mut raw = Vec::new();
    raw.extend(ustar_entry("inner.txt", b'0', "", b"inner-bytes"));
    // 绝对 linkname、树内合法：按 guest 根（= 解压根）解释 → out/inner.txt
    raw.extend(ustar_entry("abs_link", b'1', "/inner.txt", b""));
    // 绝对 linkname 指向树外哨兵（绝对路径写成 tar 里的 posix 形状）
    let outside_linkname = {
        #[cfg(unix)]
        {
            format!("/{}", outside.to_string_lossy())
        }
        #[cfg(not(unix))]
        {
            format!("/{}", outside.to_string_lossy().replace('\\', "/"))
        }
    };
    raw.extend(ustar_entry("leak", b'1', &outside_linkname, b""));
    raw.extend(std::iter::repeat_n(0u8, 1024)); // 归档结束块
    fs::write(&zst, zstd_raw_frame(&raw)).unwrap();

    let out = dir.join("out");
    let report = extract_pipeline(&zst, &out, None, &mut |_| {}).unwrap();
    assert_eq!(report.entries, 3);

    assert_eq!(
        fs::read(out.join("inner.txt")).unwrap(),
        b"inner-bytes",
        "普通成员应照常解出"
    );
    assert_eq!(
        fs::read(out.join("abs_link")).unwrap(),
        b"inner-bytes",
        "绝对 linkname 应按解压根解释、从树内 inner.txt 取内容"
    );
    let leak = fs::read(out.join("leak")).unwrap_or_default();
    assert!(
        !leak.windows(21).any(|w| w == b"OUTSIDE-SECRET-CONTENT"),
        "树外哨兵内容被复制进了解压根（绝对 linkname 读到了宿主文件）"
    );
    assert_eq!(
        fs::read(&outside).unwrap(),
        b"OUTSIDE-SECRET-CONTENT",
        "树外哨兵被改动"
    );
    let mut names: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    assert_eq!(
        names,
        vec![
            "out".to_string(),
            "outside_secret.txt".to_string(),
            "r03.tar.zst".to_string()
        ],
        "解压根之外出现了新文件"
    );
    fs::remove_dir_all(&dir).ok();
}

/// 真实压缩 zstd 帧（由 bsdtar --zstd 生成，内含 `a.txt` = "hello zhengdao zstd fixture"）：
/// 验证 ruzstd 压缩块解码路径本身，而不只是测试合成的 Raw block 帧。
#[test]
fn 真实压缩zstd帧_经ruzstd解码() {
    const FIXTURE: &[u8] = &[
        40,181,47,253,4,88,77,3,0,146,196,15,22,160,165,26,3,112,43,118,255,249,239,127,199,255,
        0,196,136,150,252,250,63,167,12,103,181,117,2,64,154,101,47,85,49,129,193,65,47,85,74,7,
        229,227,42,203,218,137,19,93,87,178,138,65,83,136,127,204,49,198,143,235,86,40,1,15,0,40,
        129,31,60,128,2,131,101,2,200,12,76,225,234,115,88,35,135,92,9,192,98,200,130,102,204,28,
        68,181,191,130,1,92,103,39,80,4,164,89,114,138,
    ];
    let dir = std::env::temp_dir().join(format!("zext_real_zst_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let arch = dir.join("fixture.tar.zst");
    fs::write(&arch, FIXTURE).unwrap();
    let out = dir.join("out");
    extract_pipeline(&arch, &out, None, &mut |_| {}).unwrap();
    assert_eq!(
        fs::read_to_string(out.join("a.txt")).unwrap(),
        "hello zhengdao zstd fixture"
    );
    fs::remove_dir_all(&dir).ok();
}
