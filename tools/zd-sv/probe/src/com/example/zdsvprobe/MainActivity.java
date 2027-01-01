// 证道终端第一方原型 · zd_sv App 域验证探针（仅测试用，不进入生产 APK）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 用途：在真实 App 进程域（untrusted_app）内通过 nativeLibraryDir 下可执行的
// libzd_sv_launch.so + LD_PRELOAD=files/libzd_sv.so 启动 guest rootfs 验证套件，
// 结果写入 files/app_result.txt。x86_64 构建的 zd_sv 已 fail-closed，不再运行
// 16KB smoke16/exec16；aarch64 完整 Debian rootfs 存在 /bin/bash 时跑 Debian
// 套件与非 PTY 并发 smoke。
package com.example.zdsvprobe;

import android.app.Activity;
import android.os.Build;
import android.os.Bundle;
import android.system.Os;
import android.system.StructStat;

import java.io.BufferedReader;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.regex.Pattern;
import java.util.concurrent.TimeUnit;

public class MainActivity extends Activity {
    private File filesDir;
    private File rootfs;
    private File resultFile;
    private FileOutputStream resultOut;
    private String launcher;
    private Map<String, String> guestEnv;
    // M6a：true = 静态内嵌引擎启动器（libzd_sv_launch.so 内含 M5 纯 Rust zd_sv，
    // 构造器自装 filter，进程内 SIGSYS；无 LD_PRELOAD、无 files/libzd_sv.so）。
    // false = 历史测试夹具 LD_PRELOAD 通道（仅 oracle/hybrid/pure 夹具模式使用）。
    private boolean staticEngine;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        final String mode = getIntent() != null ? getIntent().getStringExtra("zd_mode") : null;
        staticEngine = getIntent() != null && getIntent().getBooleanExtra("zd_static", false);
        new Thread(new Runnable() {
            @Override
            public void run() {
                if ("bench".equals(mode)) {
                    runBench();
                } else {
                    runProbe();
                }
            }
        }, "zdsv-probe").start();
    }

    private static final String[] BENCH_SCENARIOS = {
            "open_close", "stat", "readlink", "open_read_close",
            "walk_2000", "exec_100", "mt_open_4x"
    };

    // T19 /dev/shm contract for the probe launcher: create a private rootfs
    // directory with 01777 permissions and bind it over /dev/shm (longest
    // guest-prefix bind wins over /dev=/dev).
    private String guestBindsWithShm() throws Exception {
        File shm = new File(rootfs, "run/zd-shm");
        if (!shm.isDirectory() && !shm.mkdirs() && !shm.isDirectory()) {
            throw new IOException("mkdir zd-shm failed: " + shm);
        }
        Os.chmod(shm.getAbsolutePath(), 01777);
        return "/dev=/dev,/proc=/proc,/sys=/sys,/dev/shm=" + shm.getAbsolutePath();
    }

    private Map<String, String> benchGuestEnv() throws IOException {
        Map<String, String> env = new HashMap<String, String>();
        env.put("PATH", "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin");
        env.put("HOME", "/root");
        env.put("ZD_SV_ROOT", rootfs.getAbsolutePath());
        try {
            // Same 01777 + /dev/shm bind precondition as the probe launcher.
            // Never silently benchmark a different filesystem view.
            env.put("ZD_SV_BINDS", guestBindsWithShm());
        } catch (Throwable t) {
            throw new IOException("bench guest bind init failed (refusing to "
                    + "silently drop /dev/shm 01777 bind): " + t, t);
        }
        if (!staticEngine) {
            env.put("LD_PRELOAD", new File(filesDir, "libzd_sv.so").getAbsolutePath());
        }
        return env;
    }

    private String runBenchCommand(String[] cmd, boolean zdMode, boolean stats)
            throws IOException, InterruptedException {
        ProcessBuilder pb = new ProcessBuilder(cmd);
        pb.redirectErrorStream(true);
        pb.environment().clear();
        if (zdMode) {
            pb.environment().putAll(benchGuestEnv());
            if (stats) {
                pb.environment().put("ZD_SV_STATS", "1");
            }
        }
        Process p = pb.start();
        if (!p.waitFor(180, TimeUnit.SECONDS)) {
            p.destroyForcibly();
            throw new IOException("bench timeout: " + String.join(" ", cmd));
        }
        String text;
        try (InputStream in = p.getInputStream()) {
            text = new String(in.readAllBytes(), StandardCharsets.UTF_8);
        }
        int rc = p.exitValue();
        if (rc != 0) {
            throw new IOException("bench rc=" + rc + " cmd=" + String.join(" ", cmd)
                    + " out=" + text.replace('\n', ' '));
        }
        return text;
    }

    private void writeSection(String header, String text) throws IOException {
        write(header + "\n");
        for (String line : text.split("\n")) {
            if (!line.isEmpty()) {
                write(line + "\n");
            }
        }
    }

    private void runBench() {
        int fails = 0;
        int rounds = 5;
        try {
            filesDir = getFilesDir();
            rootfs = new File(filesDir, "rootfs");
            resultOut = new FileOutputStream(new File(filesDir, "bench_result.txt"), false);
            rounds = getIntent().getIntExtra("zd_rounds", 5);
            if (rounds < 1) rounds = 1;
            if (rounds > 20) rounds = 20;

            String abi = Build.SUPPORTED_ABIS.length > 0 ? Build.SUPPORTED_ABIS[0] : "unknown";
            write("BENCH_ABI=" + abi + "\n");
            write("BENCH_PAGE_SIZE=" + android.system.Os.sysconf(
                    android.system.OsConstants._SC_PAGESIZE) + "\n");
            write("BENCH_ROUNDS=" + rounds + "\n");

            launcher = new File(getApplicationInfo().nativeLibraryDir,
                    "libzd_sv_launch.so").getAbsolutePath();
            File nativeBenchFile = new File(getApplicationInfo().nativeLibraryDir, "libzd_bench.so");
            String nativeBench = nativeBenchFile.getAbsolutePath();
            File guestBench = new File(rootfs, "tmp/zd_sv_bench");
            File guestTmp = guestBench.getParentFile();
            if (guestTmp != null && !guestTmp.isDirectory()) {
                guestTmp.mkdirs();
            }
            Files.copy(nativeBenchFile.toPath(), guestBench.toPath(),
                    StandardCopyOption.REPLACE_EXISTING);
            guestBench.setExecutable(true, false);

            File benchRoot = new File(rootfs, "bench");
            if (!benchRoot.isDirectory()) {
                benchRoot.mkdirs();
            }
            String prep = runBenchCommand(new String[]{
                    nativeBench, "--prepare", "--root", benchRoot.getAbsolutePath()
            }, false, false);
            writeSection("BENCH_PREPARE", prep);

            String hostBenchRoot = benchRoot.getAbsolutePath();
            String guestBenchPath = "/tmp/zd_sv_bench";
            String guestBenchRoot = "/bench";

            for (int modeIdx = 0; modeIdx < 2; modeIdx++) {
                boolean zdMode = (modeIdx == 1);
                String mode = zdMode ? "zd_sv" : "native";
                for (String scenario : BENCH_SCENARIOS) {
                    String[] cmd;
                    if (zdMode) {
                        cmd = new String[]{
                                launcher, guestBenchPath, "--root", guestBenchRoot,
                                "--exec", guestBenchPath, "--only", scenario
                        };
                    } else {
                        cmd = new String[]{
                                nativeBench, "--root", hostBenchRoot,
                                "--exec", nativeBench, "--only", scenario
                        };
                    }
                    for (int r = 0; r <= rounds; r++) {
                        boolean warmup = (r == 0);
                        String text = runBenchCommand(cmd, zdMode, false);
                        writeSection("BENCH_SECTION mode=" + mode + " scenario=" + scenario
                                + " round=" + r + " warmup=" + (warmup ? 1 : 0), text);
                    }
                }
            }

            for (String scenario : BENCH_SCENARIOS) {
                String[] cmd = new String[]{
                        launcher, guestBenchPath, "--root", guestBenchRoot,
                        "--exec", guestBenchPath, "--only", scenario
                };
                String text = runBenchCommand(cmd, true, true);
                writeSection("BENCH_STATS_SECTION scenario=" + scenario, text);
            }

            write("BENCH_FAILS=" + fails + "\n");
            write("BENCH_SUITE_DONE=1\n");
        } catch (Throwable t) {
            fails += 1;
            try {
                write("BENCH_ERROR=" + t.toString() + "\n");
                StackTraceElement[] st = t.getStackTrace();
                for (int i = 0; i < st.length && i < 16; i++) {
                    write("  at " + st[i].toString() + "\n");
                }
                write("BENCH_FAILS=" + fails + "\n");
                write("BENCH_SUITE_DONE=1\n");
            } catch (Throwable ignored) {
            }
        } finally {
            if (resultOut != null) {
                try {
                    resultOut.close();
                } catch (Throwable ignored) {
                }
            }
        }
    }

    private void runProbe() {
        int fails = 0;
        try {
            filesDir = getFilesDir();
            rootfs = new File(filesDir, "rootfs");
            resultFile = new File(filesDir, "app_result.txt");
            resultOut = new FileOutputStream(resultFile, false);

            String abi = Build.SUPPORTED_ABIS.length > 0 ? Build.SUPPORTED_ABIS[0] : "unknown";
            write("APP_ABI=" + abi + "\n");
            write("APP_UID=" + android.os.Process.myUid() + "\n");
            write("APP_DOMAIN=" + readTrim("/proc/self/attr/current") + "\n");
            write("APP_SECCOMP=" + readSeccompSummary() + "\n");
            write("APP_ENGINE_MODE=" + (staticEngine ? "embedded-static" : "ld-preload-fixture") + "\n");

            fails += runHost("DIAG", "/system/bin/sh", "-c",
                    "id; cat /proc/self/attr/current; "
                    + "grep -E 'Seccomp|NoNewPrivs' /proc/self/status; getconf PAGE_SIZE")
                    ? 0 : 1;

            launcher = new File(getApplicationInfo().nativeLibraryDir,
                    "libzd_sv_launch.so").getAbsolutePath();
            guestEnv = new HashMap<String, String>();
            guestEnv.put("PATH", "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin");
            guestEnv.put("HOME", "/root");
            guestEnv.put("ZD_SV_ROOT", rootfs.getAbsolutePath());
            guestEnv.put("ZD_SV_BINDS", guestBindsWithShm());
            if (!staticEngine) {
                guestEnv.put("LD_PRELOAD", new File(filesDir, "libzd_sv.so").getAbsolutePath());
            }
            guestEnv.put("ZD_SV_HOST_ROOT", rootfs.getCanonicalPath());

            // P2-E startup rejection of ambiguous bind configs: duplicate
            // guest prefix, duplicate canonical host path, and rootfs alias.
            fails += runGuestBindsReject("BINDS_DUP_GUEST",
                    "/tmp=/dev,/tmp=/bin") ? 0 : 1;
            fails += runGuestBindsReject("BINDS_DUP_HOST",
                    "/a=/dev,/b=/dev") ? 0 : 1;
            fails += runGuestBindsReject("BINDS_ROOTFS_ALIAS",
                    "/x=" + rootfs.getCanonicalPath()) ? 0 : 1;

            File pathfuzzGuard = new File(filesDir, "zd_sv_escape_guard");
            final byte[] pathfuzzGuardBytes =
                    "ZD_SV_HOST_GUARD\n".getBytes(StandardCharsets.UTF_8);
            try {
                Files.write(pathfuzzGuard.toPath(), pathfuzzGuardBytes);
            } catch (Throwable t) {
                write("PATHFUZZ_GUARD_PREP_ERR=" + t + "\n");
                fails += 1;
            }

            fails += runGuest("TRUE", "/bin/true") ? 0 : 1;
            fails += runGuest("ECHO", "/bin/echo", "ECHO_OK") ? 0 : 1;

            boolean hasBash = new File(rootfs, "bin/bash").exists();
            boolean hasSmoke16 = new File(rootfs, "bin/smoke16").exists()
                    && !abi.startsWith("x86");

            if (hasBash) {
                fails += runGuest("BASH_C", "/bin/bash", "--noprofile", "--norc", "-c",
                        "echo BUILTIN_OK; /bin/echo EXT_OK; exit 0") ? 0 : 1;
                fails += runGuest("BUSYBOX", "/bin/busybox", "sh", "-c",
                        "id; echo BB_ECHO_OK; uname -s; ls -l /bin/busybox; "
                        + "echo hello > /tmp/bb.txt; cat /tmp/bb.txt; "
                        + "mkdir -p /tmp/d1/d2; echo x > /tmp/d1/d2/f; "
                        + "cat /tmp/d1/d2/f; rm -rf /tmp/d1 /tmp/bb.txt; "
                        + "echo BUSYBOX_16K_OK") ? 0 : 1;
                fails += runGuest("SMOKE", "/bin/bash", "--noprofile", "--norc",
                        "/tmp/zd_sv_smoke.sh") ? 0 : 1;
                fails += runGuest("SMOKE_FULL", "/bin/bash", "--noprofile", "--norc",
                        "/tmp/zd_sv_smoke_full.sh") ? 0 : 1;
                fails += runGuest("SMOKE_MT", "/bin/bash", "--noprofile", "--norc",
                        "/tmp/zd_sv_smoke_mt.sh") ? 0 : 1;
                fails += runGuest("SMOKE_EXEC", "/bin/bash", "--noprofile", "--norc",
                        "/tmp/zd_sv_smoke_exec.sh") ? 0 : 1;
                fails += runGuest("SMOKE_GAPS", "/bin/bash", "--noprofile", "--norc",
                        "/tmp/zd_sv_smoke_gaps.sh") ? 0 : 1;
                fails += runGuest("SMOKE_INSTALL", "/bin/bash", "--noprofile", "--norc",
                        "/tmp/zd_sv_smoke_install.sh") ? 0 : 1;
                fails += runGuest("SMOKE_PATHS", "/bin/bash", "--noprofile", "--norc",
                        "/tmp/zd_sv_smoke_paths.sh") ? 0 : 1;
                fails += runGuest("SMOKE_PATHFUZZ", "/bin/bash", "--noprofile", "--norc",
                        "/tmp/zd_sv_smoke_pathfuzz.sh") ? 0 : 1;
                fails += runGuest("SMOKE_POLICY", "/bin/bash", "--noprofile", "--norc",
                        "/tmp/zd_sv_smoke_policy.sh") ? 0 : 1;
                if (!abi.startsWith("x86")) {
                    fails += runHotpathGuest() ? 0 : 1;
                    fails += runVseatProbe() ? 0 : 1;
                }
                if (!abi.startsWith("x86")) {
                    boolean idFake = runIdentityGuest("IDENTITY_FAKE", true);
                    boolean idOff = runIdentityGuest("IDENTITY_OFF", false);
                    if (!idFake) fails += 1;
                    if (!idOff) fails += 1;
                    if (idFake && idOff) {
                        write("ZD_SV_IDENTITY_OK\n");
                    } else {
                        write("ZD_SV_IDENTITY_FAIL=1\n");
                        fails += 1;
                    }
                    fails += runGuest("PROC", "/tmp/zd_sv_proc_test") ? 0 : 1;
                    fails += runGuest("ARGV", "/tmp/zd_sv_argv_test",
                            "alpha", "beta", "gamma 0123456789") ? 0 : 1;
                    fails += runVpathProdLaunchProbe() ? 0 : 1;
                }
                try {
                    byte[] guardAfter = Files.readAllBytes(pathfuzzGuard.toPath());
                    if (!java.util.Arrays.equals(guardAfter, pathfuzzGuardBytes)) {
                        write("PATHFUZZ_GUARD_TAMPERED=1\n");
                        fails += 1;
                    }
                } catch (Throwable t) {
                    write("PATHFUZZ_GUARD_CHECK_ERR=" + t + "\n");
                    fails += 1;
                }
                fails += runGuest("APT", "/usr/bin/apt-get", "--version") ? 0 : 1;
                fails += runGuest("DPKG", "/usr/bin/dpkg-query", "--show", "bash") ? 0 : 1;
                fails += runGuest("PYTHON", "/usr/bin/python3", "-c",
                        "import os,sys,tempfile; p=tempfile.mktemp(dir='/tmp'); "
                        + "open(p,'w').write('PY_IO_OK'); "
                        + "print('PY_OK', sys.version.split()[0], "
                        + "os.path.exists('/etc/debian_version'), open(p).read()); "
                        + "os.unlink(p)") ? 0 : 1;
                fails += runGuest("PY_MP", "/usr/bin/python3", "-c",
                        "import multiprocessing as mp, os, stat; "
                        + "assert stat.S_IMODE(os.stat('/dev/shm').st_mode)==0o1777, "
                        + "oct(stat.S_IMODE(os.stat('/dev/shm').st_mode)); "
                        + "ctx=mp.get_context('fork'); q=ctx.Queue(); "
                        + "p=ctx.Process(target=lambda q:q.put('ok'),args=(q,)); "
                        + "p.start(); p.join(5); "
                        + "assert p.exitcode==0 and q.get(timeout=5)=='ok'; "
                        + "from multiprocessing import shared_memory; "
                        + "s=shared_memory.SharedMemory(create=True,size=4096); "
                        + "s.buf[:4]=b'ZDOK'; s.close(); "
                        + "s2=shared_memory.SharedMemory(name=s.name); "
                        + "assert bytes(s2.buf[:4])==b'ZDOK'; s2.close(); s.unlink(); "
                        + "print('PY_MP_OK')") ? 0 : 1;
                fails += runGuest("NODE", "/usr/bin/node", "-e",
                        "console.log('NODE_OK', process.version, "
                        + "require('fs').existsSync('/etc/debian_version'))") ? 0 : 1;
                fails += runGuest("NPM", "/usr/bin/npm", "--version") ? 0 : 1;
                try {
                    File tmp = new File(rootfs, "tmp");
                    if (!tmp.isDirectory()) {
                        tmp.mkdirs();
                    }
                    Files.write(new File(tmp, "zd_sv_py_direct.py").toPath(),
                            "print('PY_DIRECT_OK')\n".getBytes(StandardCharsets.UTF_8));
                } catch (Throwable t) {
                    write("PY_SCRIPT_PREP_ERR=" + t + "\n");
                }
                fails += runGuest("PY_SCRIPT", "/usr/bin/python3",
                        "/tmp/zd_sv_py_direct.py") ? 0 : 1;
                fails += runGuest("UV", "/usr/local/bin/uv", "--version") ? 0 : 1;
            }

            if (hasSmoke16) {
                fails += runGuest("SMOKE16", "/bin/smoke16") ? 0 : 1;
                if (new File(rootfs, "bin/exec16").exists()) {
                    fails += runGuest("TARGET16", "/bin/exec16") ? 0 : 1;
                }
            }

            write("ALL_EXIT_OK=" + (fails == 0 ? "1" : "0") + "\n");
            write("PROBE_DONE=1\n");
        } catch (Throwable t) {
            try {
                write("EXCEPTION=" + t.toString() + "\n");
                StackTraceElement[] st = t.getStackTrace();
                for (int i = 0; i < st.length && i < 32; i++) {
                    write("  at " + st[i].toString() + "\n");
                }
                write("ALL_EXIT_OK=0\n");
                write("PROBE_DONE=1\n");
            } catch (Throwable ignored) {
            }
        } finally {
            if (resultOut != null) {
                try {
                    resultOut.close();
                } catch (Throwable ignored) {
                }
            }
        }
    }

    private void write(String s) throws java.io.IOException {
        if (resultOut != null) {
            resultOut.write(s.getBytes(StandardCharsets.UTF_8));
            resultOut.flush();
        }
    }

    private String readTrim(String path) {
        try (FileInputStream in = new FileInputStream(path);
             BufferedReader r = new BufferedReader(new InputStreamReader(in, StandardCharsets.UTF_8))) {
            String line = r.readLine();
            return line == null ? "" : line.trim();
        } catch (Throwable t) {
            return "ERR:" + t;
        }
    }

    private String readSeccompSummary() {
        StringBuilder sb = new StringBuilder();
        try (FileInputStream in = new FileInputStream("/proc/self/status");
             BufferedReader r = new BufferedReader(new InputStreamReader(in, StandardCharsets.UTF_8))) {
            String line;
            while ((line = r.readLine()) != null) {
                if (line.startsWith("NoNewPrivs:") || line.startsWith("Seccomp:")
                        || line.startsWith("Seccomp_filters:")) {
                    sb.append(line.trim()).append(';');
                }
            }
        } catch (Throwable t) {
            return "ERR:" + t;
        }
        return sb.toString();
    }

    private boolean runHost(String name, String... cmd) throws java.io.IOException, InterruptedException {
        write("--" + name + "--\n");
        ProcessBuilder pb = new ProcessBuilder(cmd);
        pb.redirectErrorStream(true);
        pb.environment().remove("LD_PRELOAD");
        Process p = pb.start();
        copyStream(p, name + "_");
        int rc = p.waitFor();
        write(name + "_EXIT=" + rc + "\n");
        return rc == 0;
    }

    private boolean runGuestBindsReject(String name, String binds)
            throws java.io.IOException, InterruptedException {
        write("--" + name + "--\n");
        ProcessBuilder pb = new ProcessBuilder(launcher, "/bin/true");
        pb.redirectErrorStream(true);
        pb.environment().clear();
        pb.environment().putAll(guestEnv);
        pb.environment().put("ZD_SV_BINDS", binds);
        Process p = pb.start();
        copyStream(p, name + "_");
        int rc = p.waitFor();
        write(name + "_EXIT=" + rc + "\n");
        return rc == 127;
    }

    private boolean runGuest(String name, String... guestArgs) throws java.io.IOException, InterruptedException {
        write("--" + name + "--\n");
        String[] cmd = new String[guestArgs.length + 1];
        cmd[0] = launcher;
        System.arraycopy(guestArgs, 0, cmd, 1, guestArgs.length);
        ProcessBuilder pb = new ProcessBuilder(cmd);
        pb.redirectErrorStream(true);
        pb.environment().clear();
        pb.environment().putAll(guestEnv);
        Process p = pb.start();
        copyStream(p, name + "_");
        int rc = p.waitFor();
        write(name + "_EXIT=" + rc + "\n");
        return rc == 0;
    }

    private boolean runHotpathGuest() throws java.io.IOException, InterruptedException {
        write("--HOTPATH_ADV--\n");
        ProcessBuilder pb = new ProcessBuilder(launcher, "/tmp/zd_sv_hotpath_test");
        pb.redirectErrorStream(true);
        pb.environment().clear();
        pb.environment().putAll(guestEnv);
        Process p = pb.start();
        StringBuilder out = new StringBuilder();
        try (BufferedReader r = new BufferedReader(
                new InputStreamReader(p.getInputStream(), StandardCharsets.UTF_8))) {
            String line;
            while ((line = r.readLine()) != null) {
                write(line + "\n");
                out.append(line).append('\n');
            }
        }
        int rc = p.waitFor();
        write("HOTPATH_ADV_EXIT=" + rc + "\n");
        String text = out.toString();
        boolean ok = rc == 0
                && java.util.regex.Pattern.compile("(?m)^HOTPATH_ADV_OK$").matcher(text).find()
                && java.util.regex.Pattern.compile("(?m)^HOTPATH_ADV_FAILS=0$").matcher(text).find();
        int checks = -1;
        java.util.regex.Matcher m = java.util.regex.Pattern
                .compile("(?m)^HOTPATH_ADV_CHECKS=([0-9]+)\\s*$").matcher(text);
        if (m.find()) {
            try {
                checks = Integer.parseInt(m.group(1));
            } catch (Throwable ignored) {
            }
        }
        int mtChecks = -1;
        java.util.regex.Matcher mt = java.util.regex.Pattern
                .compile("(?m)^HOTPATH_MT checks=([0-9]+) fails=0\\s*$").matcher(text);
        if (mt.find()) {
            try {
                mtChecks = Integer.parseInt(mt.group(1));
            } catch (Throwable ignored) {
            }
        }
        write("HOTPATH_ADV_PARSED_CHECKS=" + checks + "\n");
        write("HOTPATH_ADV_PARSED_MT_CHECKS=" + mtChecks + "\n");
        if (checks < 1019 || mtChecks < 960) {
            ok = false;
        }
        if (ok) {
            write("ZD_SV_HOTPATH_REGRESS_OK\n");
        } else {
            write("ZD_SV_HOTPATH_REGRESS_FAIL=1\n");
        }
        return ok;
    }

    private boolean runVseatProbe() throws java.io.IOException, InterruptedException {
        write("--ZD_VSEAT_T35A_BATCH1--\n");
        write("--ZD_VSEAT_T35A_BATCH2--\n");
        write("--ZD_VSEAT_T35A_BATCH3--\n");
        write("--ZD_VSEAT_T35A_BATCH4--\n");
        write("--ZD_VSEAT_T35A_PARITY_P0--\n");
        write("--ZD_VSEAT_T35A_P0S_SPLIT--\n");
        write("--ZD_VSEAT_T35A_P0S_CLOSEOUT--\n");
        String hostBin = new File(getApplicationInfo().nativeLibraryDir,
                "libzd_vseat_host.so").getAbsolutePath();
        if (!new File(hostBin).exists()) {
            write("ZD_VSEAT_HOST_MISSING=1\n");
            write("ZD_VSEAT_T35A_BATCH1_HARD_GATE_FAIL=1\n");
            write("ZD_VSEAT_T35A_B2_HARD_GATE_FAIL=1\n");
            write("ZD_VSEAT_T35A_B3_HARD_GATE_FAIL=1\n");
            write("ZD_VSEAT_T35A_B4_HARD_GATE_FAIL=1\n");
            write("ZD_VSEAT_T35A_PARITY_P0_HARD_GATE_FAIL=1\n");
            write("ZD_VSEAT_T35A_P0S_SPLIT_HARD_GATE_FAIL=1\n");
            write("ZD_VSEAT_T35A_P0S_CLOSEOUT_HARD_GATE_FAIL=1\n");
            return false;
        }
        File seatFile = new File(filesDir, "zd_vseat_seat.bin");
        try {
            if (seatFile.exists()) {
                seatFile.delete();
            }
        } catch (Throwable ignored) {
        }
        String[] cmd;
        if (staticEngine) {
            cmd = new String[] {
                    hostBin, "--suite",
                    "--launcher", launcher,
                    "--root", rootfs.getAbsolutePath(),
                    "--binds", guestEnv.get("ZD_SV_BINDS"),
                    "--host-root", guestEnv.get("ZD_SV_HOST_ROOT"),
                    "--seat-file", seatFile.getAbsolutePath()
            };
        } else {
            cmd = new String[] {
                    hostBin, "--suite",
                    "--launcher", launcher,
                    "--preload", new File(filesDir, "libzd_sv.so").getAbsolutePath(),
                    "--root", rootfs.getAbsolutePath(),
                    "--binds", guestEnv.get("ZD_SV_BINDS"),
                    "--host-root", guestEnv.get("ZD_SV_HOST_ROOT"),
                    "--seat-file", seatFile.getAbsolutePath()
            };
        }
        ProcessBuilder pb = new ProcessBuilder(cmd);
        pb.redirectErrorStream(true);
        pb.environment().clear();
        pb.environment().put("PATH", "/system/bin:/system/xbin");
        pb.environment().put("HOME", filesDir.getAbsolutePath());
        Process p = pb.start();
        StringBuilder out = new StringBuilder();
        try (BufferedReader r = new BufferedReader(
                new InputStreamReader(p.getInputStream(), StandardCharsets.UTF_8))) {
            String line;
            while ((line = r.readLine()) != null) {
                write(line + "\n");
                out.append(line).append('\n');
            }
        }
        boolean finished = p.waitFor(900, TimeUnit.SECONDS);
        int rc;
        if (!finished) {
            p.destroyForcibly();
            rc = -1;
        } else {
            rc = p.exitValue();
        }
        write("ZD_VSEAT_HOST_EXIT=" + rc + "\n");
        String text = out.toString();
        String[] markers = new String[] {
                "ZD_VSEAT_T35A_BATCH1_OK",
                "ZD_VSEAT_HOST_SURVIVED_OK",
                "ZD_VSEAT_STATIC_RAW_OK",
                "ZD_VSEAT_TTY_IDENTITY_OK",
                "ZD_VSEAT_EXEC_SEAT_OK",
                "ZD_VSEAT_SEAT_LOST_FAIL_CLOSED_OK",
                "ZD_VSEAT_BASH_I_OK",
                "ZD_VSEAT_DASH_I_OK",
                "ZD_VSEAT_INTR_OK",
                "ZD_VSEAT_JOBS_OK",
                "ZD_VSEAT_WINCH_OK",
                "ZD_VSEAT_READ_LINE_OK",
                "ZD_VSEAT_CLOSE_RANGE_EXEC_OK",
                "ZD_VSEAT_PY_SUBPROCESS_OK",
                "ZD_VSEAT_SEAT_FD_HIDDEN_OK",
                "ZD_VSEAT_T35A_B2_OK",
                "ZD_VSEAT_B2_TERMIOS_ROUNDTRIP_OK",
                "ZD_VSEAT_B2_TERMIOS_EDIT_OK",
                "ZD_VSEAT_B2_VMIN_VTIME_OK",
                "ZD_VSEAT_B2_VEOF_OK",
                "ZD_VSEAT_B2_SIGNALS_OK",
                "ZD_VSEAT_B2_JOB_CONTROL_OK",
                "ZD_VSEAT_B2_SIGTTIN_OK",
                "ZD_VSEAT_B2_SIGTTOU_TOSTOP_OK",
                "ZD_VSEAT_B2_BG_TCSETPGRP_OK",
                "ZD_VSEAT_B2_TUI_WATCH_OK",
                "ZD_VSEAT_B2_TUI_LESS_OK",
                "ZD_VSEAT_T35A_B3_OK",
                "ZD_VSEAT_B3_SESSION_CTTY_OK",
                "ZD_VSEAT_B3_VEOF_MULTI_OK",
                "ZD_VSEAT_B3_READV_SEMANTICS_OK",
                "ZD_VSEAT_T35A_B4_OK",
                "ZD_VSEAT_B4_EOF_ACK_FAULT_OK",
                "ZD_VSEAT_B4_SEAT_LOST_RW_OK",
                "ZD_VSEAT_B4_FD900_PASSTHROUGH_OK",
                "ZD_VSEAT_B4_ECHONL_OK",
                "ZD_VSEAT_B4_NOFLSH_OK",
                "ZD_VSEAT_B4_SIGTTIN_IGNORE_BLOCK_OK",
                "ZD_VSEAT_B4_READV_EDGES_OK",
                "ZD_VSEAT_B4_VTIME_RACE_OK",
                "ZD_VSEAT_B4_VTIME_FIRST_BYTE_OK",
                "ZD_VSEAT_B4_SIGNALS_OWNERSHIP_OK",
                "ZD_VSEAT_B4_PREEXEC_PUBLISH_OK",
                "ZD_VSEAT_B4_HOST_EOF_PUBLISH_FAIL_OK",
                "ZD_VSEAT_T35A_PARITY_P0_OK",
                "ZD_VSEAT_P0_TERMIOS_DEFAULT_OK",
                "ZD_VSEAT_P0_TCFLSH_INQ_OK",
                "ZD_VSEAT_P0_TCFLSH_OUT_OK",
                "ZD_VSEAT_P0_TCSBRK_OK",
                "ZD_VSEAT_P0_TCXONC_OK",
                "ZD_VSEAT_P0_NONBLOCK_OK",
                "ZD_VSEAT_P0_POLL_EPOLL_OK",
                "ZD_VSEAT_P0_OUTPUT_QUEUE_OK",
                "ZD_VSEAT_P0_PROCESS_GROUP_OK",
                "ZD_VSEAT_T35A_P0S_SPLIT_OK",
                "ZD_VSEAT_P0S_SPLIT_ISOLATION_OK",
                "ZD_VSEAT_P0S_SPLIT_LIFECYCLE_OK",
                "ZD_VSEAT_P0S_SPLIT_ERRORS_OK",
                "ZD_VSEAT_T35A_P0S_CLOSEOUT_OK",
                "ZD_VSEAT_P0S_CLOSEOUT_GUARDS_OK",
                "ZD_VSEAT_P0S_RESTART_OK"
        };
        boolean ok = finished && rc == 0;
        for (String m : markers) {
            if (!java.util.regex.Pattern.compile("(?m)^" + m + "$").matcher(text).find()) {
                write("ZD_VSEAT_MISSING_MARKER=" + m + "\n");
                ok = false;
            }
        }
        if (ok) {
            write("ZD_VSEAT_T35A_BATCH1_HARD_GATE_OK\n");
            write("ZD_VSEAT_T35A_B2_HARD_GATE_OK\n");
            write("ZD_VSEAT_T35A_B3_HARD_GATE_OK\n");
            write("ZD_VSEAT_T35A_B4_HARD_GATE_OK\n");
            write("ZD_VSEAT_T35A_PARITY_P0_HARD_GATE_OK\n");
            write("ZD_VSEAT_T35A_P0S_SPLIT_HARD_GATE_OK\n");
            write("ZD_VSEAT_T35A_P0S_CLOSEOUT_HARD_GATE_OK\n");
        } else {
            write("ZD_VSEAT_T35A_BATCH1_HARD_GATE_FAIL=1\n");
            write("ZD_VSEAT_T35A_B2_HARD_GATE_FAIL=1\n");
            write("ZD_VSEAT_T35A_B3_HARD_GATE_FAIL=1\n");
            write("ZD_VSEAT_T35A_B4_HARD_GATE_FAIL=1\n");
            write("ZD_VSEAT_T35A_PARITY_P0_HARD_GATE_FAIL=1\n");
            write("ZD_VSEAT_T35A_P0S_SPLIT_HARD_GATE_FAIL=1\n");
            write("ZD_VSEAT_T35A_P0S_CLOSEOUT_HARD_GATE_FAIL=1\n");
        }
        return ok;
    }

    private boolean runIdentityGuest(String name, boolean fakeRoot)
            throws java.io.IOException, InterruptedException {
        write("--" + name + "--\n");
        File ownerFile = new File(rootfs, "tmp/zd_sv_identity_owner.txt");
        File ownerTmp = ownerFile.getParentFile();
        if (ownerTmp != null && !ownerTmp.isDirectory()) {
            ownerTmp.mkdirs();
        }
        StructStat before = null;
        try {
            Files.write(ownerFile.toPath(),
                    "zd_sv_identity_owner\n".getBytes(StandardCharsets.UTF_8));
            before = Os.stat(ownerFile.getAbsolutePath());
            write(name + "_HOST_OWNER_BEFORE_UID=" + before.st_uid + "\n");
            write(name + "_HOST_OWNER_BEFORE_GID=" + before.st_gid + "\n");
        } catch (Throwable t) {
            write(name + "_OWNER_PREP_ERR=" + t + "\n");
        }
        ProcessBuilder pb = new ProcessBuilder(launcher, "/tmp/zd_sv_identity_test",
                fakeRoot ? "fake" : "off",
                String.valueOf(android.os.Process.myUid()));
        pb.redirectErrorStream(true);
        pb.environment().clear();
        pb.environment().putAll(guestEnv);
        if (fakeRoot) {
            pb.environment().put("ZD_SV_FAKE_ROOT", "1");
        }
        Process p = pb.start();
        StringBuilder out = new StringBuilder();
        try (BufferedReader r = new BufferedReader(
                new InputStreamReader(p.getInputStream(), StandardCharsets.UTF_8))) {
            String line;
            while ((line = r.readLine()) != null) {
                write(line + "\n");
                out.append(line).append('\n');
            }
        }
        int rc = p.waitFor();
        write(name + "_EXIT=" + rc + "\n");
        String text = out.toString();
        String want = fakeRoot ? "ZD_SV_IDENTITY_FAKE_OK" : "ZD_SV_IDENTITY_OFF_OK";
        boolean ok = rc == 0
                && java.util.regex.Pattern.compile("(?m)^" + want + "$").matcher(text).find();
        if (fakeRoot) {
            boolean ownerOk = false;
            try {
                StructStat after = Os.stat(ownerFile.getAbsolutePath());
                ownerOk = before != null && after.st_uid == before.st_uid
                        && after.st_gid == before.st_gid;
                write(name + "_HOST_OWNER_AFTER_UID=" + after.st_uid + "\n");
                write(name + "_HOST_OWNER_AFTER_GID=" + after.st_gid + "\n");
            } catch (Throwable t) {
                write(name + "_OWNER_CHECK_ERR=" + t + "\n");
            }
            write(name + "_HOST_OWNER_CHECK=" + (ownerOk ? "OK" : "FAIL") + "\n");
            ok = ok && ownerOk;
        }
        return ok;
    }

    private static class VpathHostRun {
        int rc = -1;
        boolean timedOut = false;
        boolean resultExists = false;
        String output = "";
        String resultRaw = "";
        Map<String, String> kv = new HashMap<String, String>();

        String get(String key) {
            String v = kv.get(key);
            return v == null ? "" : v;
        }
    }

    private static boolean hasExactLine(String text, String marker) {
        return Pattern.compile("(?m)^" + Pattern.quote(marker) + "\\s*$").matcher(text).find();
    }

    private VpathHostRun runVpathHost(String caseName, List<String> tail)
            throws IOException, InterruptedException {
        write("--VPATH_P03_" + caseName + "--\n");
        File host = new File(getApplicationInfo().nativeLibraryDir, "libzd_vpath_host.so");
        File result = new File(filesDir,
                "vpath_p03_" + caseName.toLowerCase(java.util.Locale.ROOT) + ".txt");
        try {
            Files.deleteIfExists(result.toPath());
        } catch (Throwable ignored) {
        }
        List<String> cmd = new ArrayList<String>();
        cmd.add(host.getAbsolutePath());
        cmd.add("run");
        cmd.add("--rootfs");
        cmd.add(rootfs.getAbsolutePath());
        cmd.add("--home");
        cmd.add(new File(filesDir, "home").getAbsolutePath());
        cmd.add("--workspace");
        cmd.add(new File(filesDir, "workspace").getAbsolutePath());
        cmd.add("--store-root");
        cmd.add(new File(filesDir, "store").getAbsolutePath());
        cmd.add("--launcher");
        cmd.add(launcher);
        if (!staticEngine) {
            cmd.add("--preload");
            cmd.add(new File(filesDir, "libzd_sv.so").getAbsolutePath());
        }
        cmd.add("--cols");
        cmd.add("80");
        cmd.add("--rows");
        cmd.add("24");
        cmd.add("--cell-w");
        cmd.add("10");
        cmd.add("--cell-h");
        cmd.add("20");
        cmd.add("--timeout-ms");
        cmd.add("120000");
        cmd.add("--result");
        cmd.add(result.getAbsolutePath());
        cmd.addAll(tail);

        VpathHostRun run = new VpathHostRun();
        ProcessBuilder pb = new ProcessBuilder(cmd);
        pb.redirectErrorStream(true);
        pb.environment().clear();
        pb.environment().put("PATH", "/system/bin:/system/xbin");
        pb.environment().put("HOME", filesDir.getAbsolutePath());
        Process p = pb.start();
        StringBuilder sb = new StringBuilder();
        try (BufferedReader r = new BufferedReader(
                new InputStreamReader(p.getInputStream(), StandardCharsets.UTF_8))) {
            String line;
            while ((line = r.readLine()) != null) {
                write(line + "\n");
                sb.append(line).append('\n');
            }
        }
        boolean finished = p.waitFor(180, TimeUnit.SECONDS);
        if (!finished) {
            run.timedOut = true;
            p.destroyForcibly();
            p.waitFor(5, TimeUnit.SECONDS);
            write("VPATH_P03_" + caseName + "_HOST_WAIT_TIMEOUT=1\n");
        }
        try {
            run.rc = p.exitValue();
        } catch (Throwable t) {
            run.rc = -1;
        }
        run.output = sb.toString();
        write("VPATH_P03_" + caseName + "_HOST_EXIT=" + run.rc + "\n");
        if (result.isFile()) {
            run.resultExists = true;
            run.resultRaw = new String(Files.readAllBytes(result.toPath()),
                    StandardCharsets.UTF_8);
            write("VPATH_P03_" + caseName + "_RESULT_BEGIN\n");
            for (String line : run.resultRaw.split("\n")) {
                if (!line.isEmpty()) {
                    write(line + "\n");
                }
            }
            write("VPATH_P03_" + caseName + "_RESULT_END\n");
            for (String line : run.resultRaw.split("\n")) {
                int eq = line.indexOf('=');
                if (eq > 0) {
                    run.kv.put(line.substring(0, eq), line.substring(eq + 1));
                }
            }
        }
        return run;
    }

    private static boolean vpathHostPlanSpawnOk(VpathHostRun r) {
        return r.resultExists
                && "1".equals(r.get("ZD_VPATH_HOST_RESULT"))
                && "1".equals(r.get("ZD_VPATH_HOST_PLAN_OK"))
                && "1".equals(r.get("ZD_VPATH_HOST_SPAWN_OK"));
    }

    private static boolean vpathHostNormal(VpathHostRun r, int hostRc) {
        return vpathHostPlanSpawnOk(r)
                && r.rc == hostRc
                && "1".equals(r.get("ZD_VPATH_HOST_OK"))
                && "0".equals(r.get("ZD_VPATH_HOST_WAIT_FAILED"))
                && "0".equals(r.get("ZD_VPATH_HOST_SIGNAL"))
                && "0".equals(r.get("ZD_VPATH_HOST_TIMED_OUT"))
                && String.valueOf(hostRc).equals(r.get("ZD_VPATH_HOST_EXIT_CODE"));
    }

    private static String readProcCmdline(int pid) {
        try {
            byte[] b = Files.readAllBytes(java.nio.file.Paths.get(
                    "/proc/" + pid + "/cmdline"));
            StringBuilder sb = new StringBuilder();
            for (byte x : b) {
                sb.append(x == 0 ? ' ' : (char) (x & 0xff));
            }
            return sb.toString().trim();
        } catch (Throwable t) {
            return "";
        }
    }

    private boolean runVpathProdLaunchProbe() throws IOException, InterruptedException {
        write("--ZDSV_VPATH_P0_3_PROD_LAUNCH--\n");
        boolean allOk = true;
        File host = new File(getApplicationInfo().nativeLibraryDir, "libzd_vpath_host.so");
        if (!host.isFile()) {
            write("ZD_VPATH_P0_3_HOST_MISSING=1\n");
            write("ZD_VPATH_P0_3_HARD_GATE_FAIL=1\n");
            return false;
        }
        File home = new File(filesDir, "home");
        File ws = new File(filesDir, "workspace");
        File store = new File(filesDir, "store");
        home.mkdirs();
        ws.mkdirs();
        store.mkdirs();
        File suite = new File(rootfs, "tmp/zd_sv_vpath_prod_suite.sh");
        if (!suite.isFile()) {
            write("ZD_VPATH_P0_3_SUITE_MISSING=1\n");
            write("ZD_VPATH_P0_3_HARD_GATE_FAIL=1\n");
            return false;
        }

        // 1) 生产等价登录/直接启动规划 + 真实 Debian 工具链套件。
        List<String> suiteTail = new ArrayList<String>();
        suiteTail.add("--");
        suiteTail.add("/bin/bash");
        suiteTail.add("/tmp/zd_sv_vpath_prod_suite.sh");
        VpathHostRun suiteRun = runVpathHost("SUITE", suiteTail);
        boolean suiteOk = vpathHostNormal(suiteRun, 0)
                && "/root".equals(suiteRun.get("ZD_VPATH_HOST_GUEST_CWD"))
                && "/bin/bash".equals(suiteRun.get("ZD_VPATH_HOST_GUEST_PROGRAM"))
                && (staticEngine ? "17" : "18").equals(suiteRun.get("ZD_VPATH_HOST_ENV_COUNT"))
                && "7".equals(suiteRun.get("ZD_VPATH_HOST_BINDS_COUNT"))
                && "1".equals(suiteRun.get("ZD_VPATH_HOST_FAKE_ROOT"))
                && "0".equals(suiteRun.get("ZD_VPATH_HOST_SHELL_LOGIN"));
        String[] suiteMarkers = {
                "ZD_SV_VPATH_PROD_SUITE_OK",
                "ZD_VPATH_P0_3_PWD=/root",
                "ZD_VPATH_P0_3_HOME=/root",
                "ZD_VPATH_P0_3_UID=0",
                "ZD_VPATH_P0_3_HOSTNAME_ENV=zhengdao",
                "ZD_VPATH_P0_3_ETC_HOSTNAME=zhengdao",
                "ZD_VPATH_P0_3_PTY_SIZE=24 80",
                "ZD_VPATH_P0_3_DEV_SHM_MODE=1777",
                "ZD_VPATH_P0_3_TMP_MODE=1777",
                "ZD_VPATH_P0_3_WORKSPACE_STORE_DIRS_OK",
                "ZD_VPATH_P0_3_HOME_BIND_OK",
                "ZD_VPATH_P0_3_BASH_OK",
                "ZD_VPATH_P0_3_DASH_OK",
                "ZD_VPATH_P0_3_COREUTILS_OK",
                "ZD_VPATH_P0_3_NODE24_TITLE_OK",
                "ZD_VPATH_P0_3_NODE24_NPM_OK",
                "ZD_VPATH_P0_3_NODE24_NPX_OK",
                "ZD_VPATH_P0_3_NODE26_TITLE_OK",
                "ZD_VPATH_P0_3_NODE26_NPM_OK",
                "ZD_VPATH_P0_3_NODE26_NPX_OK",
                "ZD_VPATH_P0_3_NPM_INSTALL_OK",
                "ZD_VPATH_P0_3_PYTHON_OK",
                "ZD_VPATH_P0_3_UV_OK",
                "ZD_VPATH_P0_3_GIT_OK",
                "ZD_VPATH_P0_3_DPKG_DATA_INSTALL_OK",
                "ZD_VPATH_P0_3_APT_SIM_OK"
        };
        for (String m : suiteMarkers) {
            if (!hasExactLine(suiteRun.output, m)) {
                suiteOk = false;
            }
        }
        boolean suiteVersions = Pattern.compile("(?m)^ZD_VPATH_P0_3_NODE24_VERSION=v24\\.")
                .matcher(suiteRun.output).find()
                && Pattern.compile("(?m)^ZD_VPATH_P0_3_NODE26_VERSION=v26\\.")
                .matcher(suiteRun.output).find()
                && Pattern.compile("(?m)^ZD_VPATH_P0_3_PYTHON_VERSION=Python 3\\.(1[3-9]|[2-9][0-9])\\.")
                .matcher(suiteRun.output).find();
        String warnings = suiteRun.get("ZD_VPATH_HOST_PLAN_WARNINGS");
        boolean gapsOk = warnings.contains("guest_identity_proc_binds=unavailable")
                && warnings.contains("guest_identity_uname=host_view")
                && warnings.contains("tmp_stale_cleanup=not_implemented");
        write("ZD_VPATH_P0_3_PLAN_ENV_COUNT=" + suiteRun.get("ZD_VPATH_HOST_ENV_COUNT") + "\n");
        write("ZD_VPATH_P0_3_PLAN_BINDS_COUNT=" + suiteRun.get("ZD_VPATH_HOST_BINDS_COUNT") + "\n");
        write("ZD_VPATH_P0_3_PLAN_BINDS_SPEC=" + suiteRun.get("ZD_VPATH_HOST_BINDS_SPEC") + "\n");
        write("ZD_VPATH_P0_3_PLAN_MEM_LIMIT_MB=" + suiteRun.get("ZD_VPATH_HOST_MEM_LIMIT_MB") + "\n");
        write("ZD_VPATH_P0_3_PLAN_WARNINGS=" + warnings + "\n");
        if (suiteOk && suiteVersions && gapsOk) {
            write("ZD_VPATH_P0_3_GAPS_RECORDED=1\n");
            write("ZD_VPATH_P0_3_PLAN_OK\n");
            write("ZD_VPATH_P0_3_SUITE_OK\n");
            write("ZD_VPATH_P0_3_TOOLCHAIN_OK\n");
        } else {
            write("ZD_VPATH_P0_3_PLAN_FAIL=1\n");
            write("ZD_VPATH_P0_3_TOOLCHAIN_FAIL=1\n");
            allOk = false;
        }

        // 2) Node 24 LTS / Node 26 真实二进制 process.title 与 npx 直接回归。
        List<String> n24title = new ArrayList<String>();
        n24title.add("--");
        n24title.add("/opt/zd-node24/bin/node");
        n24title.add("-e");
        n24title.add("process.title='npm'; console.log('ZD_VPATH_NODE_TITLE_READ=' + process.title + ' ' + process.version)");
        VpathHostRun r24t = runVpathHost("NODE24_TITLE_DIRECT", n24title);
        boolean ok24t = vpathHostNormal(r24t, 0)
                && r24t.output.contains("ZD_VPATH_NODE_TITLE_READ=npm v24.");
        write(ok24t ? "ZD_VPATH_P0_3_NODE24_PROCESS_TITLE_OK\n"
                : "ZD_VPATH_P0_3_NODE24_PROCESS_TITLE_FAIL=1\n");
        allOk &= ok24t;

        List<String> n26title = new ArrayList<String>();
        n26title.add("--");
        n26title.add("/usr/bin/node");
        n26title.add("-e");
        n26title.add("process.title='npm'; console.log('ZD_VPATH_NODE_TITLE_READ=' + process.title + ' ' + process.version)");
        VpathHostRun r26t = runVpathHost("NODE26_TITLE_DIRECT", n26title);
        boolean ok26t = vpathHostNormal(r26t, 0)
                && r26t.output.contains("ZD_VPATH_NODE_TITLE_READ=npm v26.");
        write(ok26t ? "ZD_VPATH_P0_3_NODE26_PROCESS_TITLE_OK\n"
                : "ZD_VPATH_P0_3_NODE26_PROCESS_TITLE_FAIL=1\n");
        allOk &= ok26t;

        List<String> n24npx = new ArrayList<String>();
        n24npx.add("--env");
        n24npx.add("PATH=/opt/zd-node24/bin:/root/.local/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin");
        n24npx.add("--");
        n24npx.add("/opt/zd-node24/bin/npx");
        n24npx.add("--version");
        VpathHostRun r24npx = runVpathHost("NODE24_NPX_DIRECT", n24npx);
        boolean ok24npx = vpathHostNormal(r24npx, 0)
                && Pattern.compile("(?m)^[0-9]+\\.[0-9]+\\.[0-9]+\\s*$")
                .matcher(r24npx.output).find();
        write(ok24npx ? "ZD_VPATH_P0_3_NODE24_DIRECT_NPX_OK\n"
                : "ZD_VPATH_P0_3_NODE24_DIRECT_NPX_FAIL=1\n");
        allOk &= ok24npx;

        List<String> n26npx = new ArrayList<String>();
        n26npx.add("--");
        n26npx.add("/usr/bin/npx");
        n26npx.add("--version");
        VpathHostRun r26npx = runVpathHost("NODE26_NPX_DIRECT", n26npx);
        boolean ok26npx = vpathHostNormal(r26npx, 0)
                && Pattern.compile("(?m)^[0-9]+\\.[0-9]+\\.[0-9]+\\s*$")
                .matcher(r26npx.output).find();
        write(ok26npx ? "ZD_VPATH_P0_3_NODE26_DIRECT_NPX_OK\n"
                : "ZD_VPATH_P0_3_NODE26_DIRECT_NPX_FAIL=1\n");
        allOk &= ok26npx;

        // 3) 退出码 / 信号 / 后台组清理 / 超时回收 / 持久化 / 登录 shell。
        List<String> exitTail = new ArrayList<String>();
        exitTail.add("--");
        exitTail.add("/bin/bash");
        exitTail.add("-c");
        exitTail.add("exit 42");
        VpathHostRun exitRun = runVpathHost("EXIT42", exitTail);
        boolean okExit = vpathHostPlanSpawnOk(exitRun)
                && exitRun.rc == 42
                && "1".equals(exitRun.get("ZD_VPATH_HOST_OK"))
                && "42".equals(exitRun.get("ZD_VPATH_HOST_WAIT_STATUS"))
                && "42".equals(exitRun.get("ZD_VPATH_HOST_EXIT_CODE"))
                && "0".equals(exitRun.get("ZD_VPATH_HOST_SIGNAL"))
                && "0".equals(exitRun.get("ZD_VPATH_HOST_TIMED_OUT"));
        write(okExit ? "ZD_VPATH_P0_3_EXIT_CODE_OK\n"
                : "ZD_VPATH_P0_3_EXIT_CODE_FAIL=1\n");
        allOk &= okExit;

        List<String> sigTail = new ArrayList<String>();
        sigTail.add("--");
        sigTail.add("/bin/bash");
        sigTail.add("-c");
        sigTail.add("kill -SEGV $$");
        VpathHostRun sigRun = runVpathHost("SIGSEGV", sigTail);
        boolean okSig = vpathHostPlanSpawnOk(sigRun)
                && sigRun.rc == 139
                && "1".equals(sigRun.get("ZD_VPATH_HOST_OK"))
                && "-11".equals(sigRun.get("ZD_VPATH_HOST_WAIT_STATUS"))
                && "139".equals(sigRun.get("ZD_VPATH_HOST_EXIT_CODE"))
                && "11".equals(sigRun.get("ZD_VPATH_HOST_SIGNAL"));
        write(okSig ? "ZD_VPATH_P0_3_SIGNAL_OK\n"
                : "ZD_VPATH_P0_3_SIGNAL_FAIL=1\n");
        allOk &= okSig;

        List<String> bgTail = new ArrayList<String>();
        bgTail.add("--");
        bgTail.add("/bin/bash");
        bgTail.add("-c");
        bgTail.add("sleep 300 & echo ZD_VPATH_BG_PID=$!; exit 0");
        VpathHostRun bgRun = runVpathHost("BG_CLEANUP", bgTail);
        boolean okBg = vpathHostNormal(bgRun, 0);
        int bgPid = -1;
        java.util.regex.Matcher bgm = Pattern.compile("ZD_VPATH_BG_PID=([0-9]+)")
                .matcher(bgRun.output);
        if (bgm.find()) {
            try {
                bgPid = Integer.parseInt(bgm.group(1));
            } catch (Throwable ignored) {
            }
        }
        if (bgPid <= 0) {
            okBg = false;
        } else {
            boolean stopped = false;
            for (int i = 0; i < 60; i++) {
                String cl = readProcCmdline(bgPid);
                if (cl.isEmpty() || !cl.contains("sleep")) {
                    stopped = true;
                    break;
                }
                Thread.sleep(50);
            }
            if (!stopped) {
                okBg = false;
            }
            write("ZD_VPATH_P0_3_BG_PID=" + bgPid + "\n");
            write("ZD_VPATH_P0_3_BG_STOPPED=" + (stopped ? "1" : "0") + "\n");
        }
        write(okBg ? "ZD_VPATH_P0_3_CLEANUP_OK\n"
                : "ZD_VPATH_P0_3_CLEANUP_FAIL=1\n");
        allOk &= okBg;

        List<String> timeoutTail = new ArrayList<String>();
        timeoutTail.add("--timeout-ms");
        timeoutTail.add("1500");
        timeoutTail.add("--");
        timeoutTail.add("/bin/bash");
        timeoutTail.add("-c");
        timeoutTail.add("sleep 30");
        VpathHostRun timeoutRun = runVpathHost("TIMEOUT", timeoutTail);
        boolean okTimeout = timeoutRun.resultExists
                && timeoutRun.rc == 124
                && "1".equals(timeoutRun.get("ZD_VPATH_HOST_TIMED_OUT"))
                && "0".equals(timeoutRun.get("ZD_VPATH_HOST_OK"));
        write(okTimeout ? "ZD_VPATH_P0_3_TIMEOUT_OK\n"
                : "ZD_VPATH_P0_3_TIMEOUT_FAIL=1\n");
        allOk &= okTimeout;

        String token = "ZD_VPATH_P0_3_PERSIST_TOKEN_7f3a";
        File persistHost = new File(home, ".zd_vpath_p03_persist");
        try {
            Files.deleteIfExists(persistHost.toPath());
        } catch (Throwable ignored) {
        }
        List<String> p1 = new ArrayList<String>();
        p1.add("--");
        p1.add("/bin/bash");
        p1.add("-c");
        p1.add("printf %s " + token + " > /root/.zd_vpath_p03_persist");
        VpathHostRun p1Run = runVpathHost("PERSIST_WRITE", p1);
        boolean okPersist = vpathHostNormal(p1Run, 0) && persistHost.isFile();
        if (okPersist) {
            String hostText = new String(Files.readAllBytes(persistHost.toPath()),
                    StandardCharsets.UTF_8);
            okPersist = token.equals(hostText);
        }
        List<String> p2 = new ArrayList<String>();
        p2.add("--");
        p2.add("/bin/bash");
        p2.add("-c");
        p2.add("cat /root/.zd_vpath_p03_persist; rm -f /root/.zd_vpath_p03_persist");
        VpathHostRun p2Run = runVpathHost("PERSIST_READ", p2);
        okPersist = okPersist && vpathHostNormal(p2Run, 0)
                && p2Run.output.contains(token)
                && !persistHost.exists();
        write(okPersist ? "ZD_VPATH_P0_3_PERSIST_OK\n"
                : "ZD_VPATH_P0_3_PERSIST_FAIL=1\n");
        allOk &= okPersist;

        File loginInput = new File(filesDir, "vpath_p03_login_input.txt");
        Files.write(loginInput.toPath(),
                "pwd\nstty size\necho ZD_VPATH_P0_3_LOGIN_OK\nexit\n"
                        .getBytes(StandardCharsets.UTF_8));
        List<String> loginTail = new ArrayList<String>();
        loginTail.add("--shell-login");
        loginTail.add("--input-file");
        loginTail.add(loginInput.getAbsolutePath());
        VpathHostRun loginRun = runVpathHost("LOGIN_SHELL", loginTail);
        boolean okLogin = vpathHostNormal(loginRun, 0)
                && "1".equals(loginRun.get("ZD_VPATH_HOST_SHELL_LOGIN"))
                && "/bin/bash".equals(loginRun.get("ZD_VPATH_HOST_GUEST_PROGRAM"))
                && Pattern.compile("(?m)^ZD_VPATH_HOST_INPUT_BYTES=[1-9][0-9]*\\s*$")
                .matcher(loginRun.resultRaw).find()
                && hasExactLine(loginRun.output, "ZD_VPATH_P0_3_LOGIN_OK")
                && Pattern.compile("(?m)^/root\\s*$").matcher(loginRun.output).find()
                && Pattern.compile("(?m)^24 80\\s*$").matcher(loginRun.output).find();
        write(okLogin ? "ZD_VPATH_P0_3_LOGIN_SHELL_OK\n"
                : "ZD_VPATH_P0_3_LOGIN_SHELL_FAIL=1\n");
        allOk &= okLogin;

        if (allOk) {
            write("ZD_VPATH_P0_3_HARD_GATE_OK\n");
            write("ZD_VPATH_P0_3_ALL_OK\n");
        } else {
            write("ZD_VPATH_P0_3_HARD_GATE_FAIL=1\n");
        }
        return allOk;
    }

    private void copyStream(Process p, String errPrefix) throws java.io.IOException {
        try (BufferedReader r = new BufferedReader(
                new InputStreamReader(p.getInputStream(), StandardCharsets.UTF_8))) {
            String line;
            while ((line = r.readLine()) != null) {
                write(line + "\n");
            }
        }
    }
}