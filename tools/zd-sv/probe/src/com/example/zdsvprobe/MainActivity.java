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
import java.util.HashMap;
import java.util.Map;
import java.util.concurrent.TimeUnit;

public class MainActivity extends Activity {
    private File filesDir;
    private File rootfs;
    private File resultFile;
    private FileOutputStream resultOut;
    private String launcher;
    private Map<String, String> guestEnv;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        final String mode = getIntent() != null ? getIntent().getStringExtra("zd_mode") : null;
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
        env.put("LD_PRELOAD", new File(filesDir, "libzd_sv.so").getAbsolutePath());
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
            guestEnv.put("LD_PRELOAD", new File(filesDir, "libzd_sv.so").getAbsolutePath());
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
        String[] cmd = new String[] {
                hostBin, "--suite",
                "--launcher", launcher,
                "--preload", new File(filesDir, "libzd_sv.so").getAbsolutePath(),
                "--root", rootfs.getAbsolutePath(),
                "--binds", guestEnv.get("ZD_SV_BINDS"),
                "--host-root", guestEnv.get("ZD_SV_HOST_ROOT"),
                "--seat-file", seatFile.getAbsolutePath()
        };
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