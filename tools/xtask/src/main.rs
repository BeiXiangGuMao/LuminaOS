//! xtask —— Lumina OS 构建编排与 CI 门禁。
//!
//! 依据《系统开发指南》第三章（经 CHANGELOG v0.2.0 扩展，M24 起再度扩容）：
//! 宿主面 S1 格式检查、S2 clippy、S3 构建、S4 单元测试、S5 文档 +
//! S5b IDL 生成物一致性闸（idl-check，M24-M2 起）+ S5c lint-deps/unsafe
//! 台账机检（lint，M24-X1 起）；内核三阶段
//! S6 clippy（自定义目标）、S7 构建、S8 裸机冒烟（QEMU multiboot1 自检）；
//! 最后 S9 写入报告。另有 S10-longrun 长稳双面板可选阶段（M33-R1，
//! `longrun` 子命令——不在 ci 门禁内）。每个阶段的输出追加写入日志目录
//! （源码树外），失败即中断并返回非零码（fail-fast）。
//!
//! 用法：`cargo run -p xtask -- <ci|smoke|check|test|report|lint|idl-gen|idl-check|longrun|doctor|image|iso|attribute>`；
//! 无参数默认 `ci`。

mod attr;
mod idl;
mod lint;
mod toml_min;

use std::fmt::Write as _;
use std::fs::OpenOptions;
use std::io::{Read, Write as _};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::Stdio;
use std::process::{Command, ExitCode};
use std::time::Instant;

/// 源码树根（M65 续批通用化收口——xtask 常量绝对路径域退役）：由
/// CARGO_MANIFEST_DIR 相对回溯（<root>/tools/xtask → <root>）——任意
/// 克隆位置可用（image_repo_root 同谱推导）；LUMINA_REPO_ROOT 显式
/// 覆盖位随行（置位即跳过回溯——CI 挂载域重定根）。
fn workspace_root() -> &'static str {
    static ROOT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        if let Ok(v) = std::env::var("LUMINA_REPO_ROOT") {
            if !v.trim().is_empty() {
                return v;
            }
        }
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| ".".to_string())
    })
    .as_str()
}

/// 编译产物与日志根目录（源码树外，三分离约定；M65 续批通用化收口）：
/// LUMINA_BUILD_DIR 显式覆盖位 > 克隆位置同级 lumina-build——与
/// .cargo/config.toml 相对 target-dir（../lumina-build）同域推导，
/// image_build_root 同谱；产物与源码树分离纪律恒在。
fn build_root() -> &'static str {
    static ROOT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        if let Ok(v) = std::env::var("LUMINA_BUILD_DIR") {
            if !v.trim().is_empty() {
                return v;
            }
        }
        std::path::Path::new(workspace_root())
            .parent()
            .map(|p| format!("{}/lumina-build", p.display()))
            .unwrap_or_else(|| "/tmp/lumina-build".to_string())
    })
    .as_str()
}

/// 一个 CI 阶段的执行结果。
struct StageResult {
    name: &'static str,
    passed: bool,
    elapsed_ms: u128,
}

fn log_file(name: &str) -> PathBuf {
    PathBuf::from(format!("{}/logs/{name}.log", build_root()))
}

/// 运行一条命令：stdout/stderr 全量追加到阶段日志；返回退出码。
fn run_logged(stage: &str, program: &str, args: &[&str]) -> Option<i32> {
    let mut log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_file(stage))
        .ok()?;
    let header = format!("\n$ {program} {}\n", args.join(" "));
    let _ = log.write_all(header.as_bytes());
    let out = Command::new(program)
        .args(args)
        .current_dir(workspace_root())
        .output();
    match out {
        Ok(o) => {
            let _ = log.write_all(&o.stdout);
            let _ = log.write_all(&o.stderr);
            o.status.code()
        }
        Err(e) => {
            let _ = writeln!(log, "spawn failed: {e}");
            None
        }
    }
}

/// 宿主五阶段（S1–S5）：阶段名 → cargo 子命令与参数。
const HOST_STAGES: &[(&str, &str, &[&str])] = &[
    ("S1-fmt", "cargo", &["fmt", "--all", "--", "--check"]),
    (
        "S2-clippy",
        "cargo",
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    ),
    ("S3-build", "cargo", &["build", "--workspace"]),
    ("S4-test", "cargo", &["test", "--workspace"]),
    ("S5-doc", "cargo", &["doc", "--no-deps", "--quiet"]),
];

/// 内核两阶段（S6–S7）：自定义目标语义。
const KERNEL_STAGES: &[(&str, &str, &[&str])] = &[
    (
        "S6-kernel-lint",
        "cargo",
        &[
            "clippy",
            "-p",
            "lumina-kernel",
            "--features",
            "boot",
            "--target",
            "x86_64-unknown-none",
            "--",
            "-D",
            "warnings",
        ],
    ),
    (
        "S7-kernel-build",
        "cargo",
        &[
            "build",
            "-p",
            "lumina-kernel",
            "--features",
            "boot",
            "--release",
            "--target",
            "x86_64-unknown-none",
        ],
    ),
];

fn stage_log_header(stage: &str) {
    let _ = std::fs::create_dir_all(format!("{}/logs", build_root()));
    let _ = std::fs::create_dir_all(format!("{}/reports", build_root()));
    if let Ok(mut log) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_file(stage))
    {
        let _ = writeln!(log, "========== {stage} @ {} ==========", timestamp());
    }
}

fn timestamp() -> String {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    match since {
        Ok(d) => format!("epoch-{}", d.as_secs()),
        Err(_) => "epoch-unknown".into(),
    }
}

/// 执行指定阶段切片；返回结果列表（报告由调用方写）。
fn run_stages(
    stages: &[(&'static str, &'static str, &'static [&'static str])],
) -> Vec<StageResult> {
    let mut results = Vec::new();
    for (stage, program, args) in stages {
        stage_log_header(stage);
        let t0 = Instant::now();
        let code = run_logged(stage, program, args);
        results.push(StageResult {
            name: stage,
            passed: code == Some(0),
            elapsed_ms: t0.elapsed().as_millis(),
        });
        if code != Some(0) {
            eprintln!("[FAIL] {stage}：详见 {}/logs/{stage}.log", build_root());
            break;
        }
        println!("[PASS] {stage} ({} ms)", t0.elapsed().as_millis());
    }
    results
}

/// 运行内建函数阶段（不经 cargo 子进程；IDL 一致性闸等）。
fn run_fn_stage(name: &'static str, f: impl FnOnce() -> bool) -> StageResult {
    stage_log_header(name);
    let t0 = Instant::now();
    let passed = f();
    println!(
        "[{}] {name} ({} ms)",
        if passed { "PASS" } else { "FAIL" },
        t0.elapsed().as_millis()
    );
    StageResult {
        name,
        passed,
        elapsed_ms: t0.elapsed().as_millis(),
    }
}

/// S5b-idl 闸：契约 → 生成器重算 → 与落盘生成物字节级比对（M24-M2）。
fn idl_gate() -> bool {
    match idl::cmd_check(workspace_root()) {
        Ok(()) => {
            println!("[S5b-idl] 生成物与契约一致（字节级比对通过）");
            true
        }
        Err(e) => {
            eprintln!("[S5b-idl] {e}");
            if let Ok(mut f) = OpenOptions::new()
                .create(true)
                .append(true)
                .open(log_file("S5b-idl"))
            {
                let _ = writeln!(f, "DRIFT: {e}");
            }
            false
        }
    }
}

/// S5c-lint 闸：依赖矩阵对照 + unsafe 台账扫描（M24-X1；违规即拒）。
fn lint_gate() -> bool {
    let violations = lint::run(workspace_root());
    if violations > 0 {
        if let Ok(mut f) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_file("S5c-lint"))
        {
            let _ = writeln!(f, "VIOLATIONS: {violations}");
        }
    }
    violations == 0
}

/// QEMU 运行时（用户态解包，见 lumina-build/runtime/qemu-root/README；
/// M65 续批通用化收口——build_root() 派生，任意克隆位置可用）。
fn qemu_bin() -> String {
    format!(
        "{}/runtime/qemu-root/extracted/usr/bin/qemu-system-x86_64",
        build_root()
    )
}
fn qemu_lib() -> String {
    format!(
        "{}/runtime/qemu-root/extracted/usr/lib/x86_64-linux-gnu",
        build_root()
    )
}

/// QEMU 设备模块目录（M82-VGPU 揭雷实录：QEMU 10 模块化构建把
/// virtio-gpu 系设备编为运行时模块 hw-display-virtio-gpu-pci.so——
/// 双 -L data-dir 组合下重定位模块查找失效 → "not a valid device
/// model name"；QEMU_MODULE_DIR 官方显式覆盖位注入即稳定）。
fn qemu_module_dir() -> String {
    format!(
        "{}/runtime/qemu-root/extracted/usr/lib/x86_64-linux-gnu/qemu",
        build_root()
    )
}
fn qemu_bios_seabios() -> String {
    format!(
        "{}/runtime/qemu-root/extracted/usr/share/seabios",
        build_root()
    )
}
fn qemu_bios_data() -> String {
    format!(
        "{}/runtime/qemu-root/extracted/usr/share/qemu",
        build_root()
    )
}
/// M55-XHIDEV98：QMP socket 路径（宿主注入臂——真件报告字节源）。
const QMP_SOCK: &str = "/tmp/lumina-qmp.sock";

/// M55-XHIDEV98 注入臂（S8/longrun 同谱）：QMP unix socket 连接（重试
/// 窗 2 s）→ qmp_capabilities → input-send-event 'a' 按下（800 ms 持
/// 域）→ 释放——真件报告字节源（t179 RECV 段击发域；连接耗尽则
/// t179 fail-visible）。
fn spawn_qmp_injector() {
    let sock = QMP_SOCK.to_string();
    std::thread::spawn(move || {
        for _ in 0..50 {
            if let Ok(mut s) = UnixStream::connect(&sock) {
                let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(500)));
                let mut b2 = [0u8; 8192];
                let _ = s.read(&mut b2); // QMP greeting
                let _ = s.write_all(b"{\"execute\":\"qmp_capabilities\"}\n");
                let _ = s.read(&mut b2);
                let _ = s.write_all(
                    b"{\"execute\":\"input-send-event\",\"arguments\":{\"events\":[{\"type\":\"key\",\"data\":{\"down\":true,\"key\":{\"type\":\"qcode\",\"data\":\"a\"}}}]}}\n",
                );
                let _ = s.read(&mut b2);
                std::thread::sleep(std::time::Duration::from_millis(800));
                let _ = s.write_all(
                    b"{\"execute\":\"input-send-event\",\"arguments\":{\"events\":[{\"type\":\"key\",\"data\":{\"down\":false,\"key\":{\"type\":\"qcode\",\"data\":\"a\"}}}]}}\n",
                );
                let _ = s.read(&mut b2);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        eprintln!("[S8-smoke] QMP 注入失败：socket 连接窗耗尽（t179 将 fail-visible）");
    });
}

/// M58-XHCIIRQ 注入臂 B（t184 击发域）：QMP unix socket 连接 →
/// qmp_capabilities → input-send-event 'b' 按下（800 ms 持域）→ 释放
/// ——真件报告中断交付域字节源（T184-ARM 显形触发；耗尽则 t184
/// fail-visible）。
fn spawn_qmp_injector_b() {
    let sock = QMP_SOCK.to_string();
    std::thread::spawn(move || {
        for _ in 0..50 {
            if let Ok(mut s) = UnixStream::connect(&sock) {
                let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(500)));
                let mut b2 = [0u8; 8192];
                let _ = s.read(&mut b2); // QMP greeting
                let _ = s.write_all(b"{\"execute\":\"qmp_capabilities\"}\n");
                let _ = s.read(&mut b2);
                let _ = s.write_all(
                    b"{\"execute\":\"input-send-event\",\"arguments\":{\"events\":[{\"type\":\"key\",\"data\":{\"down\":true,\"key\":{\"type\":\"qcode\",\"data\":\"b\"}}}]}}\n",
                );
                let _ = s.read(&mut b2);
                std::thread::sleep(std::time::Duration::from_millis(800));
                let _ = s.write_all(
                    b"{\"execute\":\"input-send-event\",\"arguments\":{\"events\":[{\"type\":\"key\",\"data\":{\"down\":false,\"key\":{\"type\":\"qcode\",\"data\":\"b\"}}}]}}\n",
                );
                let _ = s.read(&mut b2);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        eprintln!("[S8-smoke] QMP 注入臂 B 失败：socket 连接窗耗尽（t184 将 fail-visible）");
    });
}

/// M62-MOUSEEP1 注入臂 C（t211 击发域）：QMP unix socket 连接 →
/// qmp_capabilities → input-send-event rel x+10 / rel y+20 / 左键按下
/// 单指令三事件——usb-mouse 真件报告字节源（T211-ARM 显形触发；耗尽
/// 则 t211 fail-visible）。
fn spawn_qmp_injector_c() {
    let sock = QMP_SOCK.to_string();
    std::thread::spawn(move || {
        for _ in 0..50 {
            if let Ok(mut s) = UnixStream::connect(&sock) {
                let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(500)));
                let mut b2 = [0u8; 8192];
                let _ = s.read(&mut b2); // QMP greeting
                let _ = s.write_all(b"{\"execute\":\"qmp_capabilities\"}\n");
                let _ = s.read(&mut b2);
                let _ = s.write_all(
                    b"{\"execute\":\"input-send-event\",\"arguments\":{\"events\":[{\"type\":\"rel\",\"data\":{\"axis\":\"x\",\"value\":10}},{\"type\":\"rel\",\"data\":{\"axis\":\"y\",\"value\":20}},{\"type\":\"btn\",\"data\":{\"down\":true,\"button\":\"left\"}}]}}\n",
                );
                let _ = s.read(&mut b2);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        eprintln!("[S8-smoke] QMP 注入臂 C 失败：socket 连接窗耗尽（t211 将 fail-visible）");
    });
}

/// M62-MOUSEEP1 注入臂 C 释放拍（t211 ARM2 触发域）：左键释放——
/// 释放沿真件域（按下/释放双沿字节源第二拍）。
fn spawn_qmp_injector_c2() {
    let sock = QMP_SOCK.to_string();
    std::thread::spawn(move || {
        for _ in 0..50 {
            if let Ok(mut s) = UnixStream::connect(&sock) {
                let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(500)));
                let mut b2 = [0u8; 8192];
                let _ = s.read(&mut b2); // QMP greeting
                let _ = s.write_all(b"{\"execute\":\"qmp_capabilities\"}\n");
                let _ = s.read(&mut b2);
                let _ = s.write_all(
                    b"{\"execute\":\"input-send-event\",\"arguments\":{\"events\":[{\"type\":\"btn\",\"data\":{\"down\":false,\"button\":\"left\"}}]}}\n",
                );
                let _ = s.read(&mut b2);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        eprintln!("[S8-smoke] QMP 注入臂 C2 失败：socket 连接窗耗尽（t211 将 fail-visible）");
    });
}

/// M74-USBPTR 注入臂 D（t224 击发域）：QMP unix socket 连接 →
/// qmp_capabilities → input-send-event **abs** x=0x4000 / y=0x2000 /
/// 左键按下单指令三事件——usb-tablet 真件报告字节源（T224-ARM 显形
/// 触发；耗尽则 t224 fail-visible）。abs 轴值域 0..32767（QEMU console
/// 域——与 tablet 报告 Logical Max 0x7FFF 同谱）。
fn spawn_qmp_injector_d() {
    let sock = QMP_SOCK.to_string();
    std::thread::spawn(move || {
        for _ in 0..50 {
            if let Ok(mut s) = UnixStream::connect(&sock) {
                let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(500)));
                let mut b2 = [0u8; 8192];
                let _ = s.read(&mut b2); // QMP greeting
                let _ = s.write_all(b"{\"execute\":\"qmp_capabilities\"}\n");
                let _ = s.read(&mut b2);
                let _ = s.write_all(
                    b"{\"execute\":\"input-send-event\",\"arguments\":{\"events\":[{\"type\":\"abs\",\"data\":{\"axis\":\"x\",\"value\":16384}},{\"type\":\"abs\",\"data\":{\"axis\":\"y\",\"value\":8192}},{\"type\":\"btn\",\"data\":{\"down\":true,\"button\":\"left\"}}]}}\n",
                );
                let _ = s.read(&mut b2);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        eprintln!("[S8-smoke] QMP 注入臂 D 失败：socket 连接窗耗尽（t224 将 fail-visible）");
    });
}

/// M74-USBPTR 注入臂 D 释放拍（t224 ARM2 触发域）：abs 移位 + 左键
/// 释放——绝对域第二拍（释放沿 + 移位真件域）。
fn spawn_qmp_injector_d2() {
    let sock = QMP_SOCK.to_string();
    std::thread::spawn(move || {
        for _ in 0..50 {
            if let Ok(mut s) = UnixStream::connect(&sock) {
                let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(500)));
                let mut b2 = [0u8; 8192];
                let _ = s.read(&mut b2); // QMP greeting
                let _ = s.write_all(b"{\"execute\":\"qmp_capabilities\"}\n");
                let _ = s.read(&mut b2);
                let _ = s.write_all(
                    b"{\"execute\":\"input-send-event\",\"arguments\":{\"events\":[{\"type\":\"abs\",\"data\":{\"axis\":\"x\",\"value\":24576}},{\"type\":\"abs\",\"data\":{\"axis\":\"y\",\"value\":20480}},{\"type\":\"btn\",\"data\":{\"down\":false,\"button\":\"left\"}}]}}\n",
                );
                let _ = s.read(&mut b2);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        eprintln!("[S8-smoke] QMP 注入臂 D2 失败：socket 连接窗耗尽（t224 将 fail-visible）");
    });
}

/// S8：裸机冒烟 —— objcopy 产出 32 位可装载映像，QEMU multiboot1 启动，
/// 驱动 TLV 宿主-客户机联测，断言退出码 33 与全套串口自检标记（M4：15 项）。
fn run_smoke() -> StageResult {
    stage_log_header("S8-smoke");
    let t0 = Instant::now();
    let passed = smoke_inner();
    println!(
        "[{}] S8-smoke ({} ms)",
        if passed { "PASS" } else { "FAIL" },
        t0.elapsed().as_millis()
    );
    StageResult {
        name: "S8-smoke",
        passed,
        elapsed_ms: t0.elapsed().as_millis(),
    }
}

/// 内核映像（ELF）与裸映像（bin）路径（M65 续批通用化收口——
/// build_root() 派生，与 .cargo/config.toml target-dir 同域）。
fn kernel_elf() -> String {
    format!(
        "{}/target/x86_64-unknown-none/release/lumina-kernel",
        build_root()
    )
}
fn kernel_bin() -> String {
    format!(
        "{}/target/x86_64-unknown-none/release/lumina-kernel.bin",
        build_root()
    )
}

/// 自检标记总数（与内核 SELFTEST_TOTAL 同步；M12 完成态 = 43，M13-② 起 46，M15 起 52，M16 起 55，M17 起 58，M18 起 62，M21-③ 起 63，M23 起 65，M23-B 起 67，M23-C1 起 68，M23-C2 起 69，M23-C3 起 71，M24-S1 起 72，M24-C1 起 73，M25-T1 起 75，M26-T1 起 76，M28-T1 起 77，M27-N2 起 78，M31-T1 起 80，M32-T1 起 81，M33-T1 起 82，M34-B2 起 83，M35-BBa 起 84，M35-BBb 起 85，M36-N1 起 86，M36-BB3b 起 87，M37-A1b 起 88，M37-N1 起 89，M38-SP1 起 90，M38-TCP1 起 91，M39-BBLS 起 92，M39-MU 起 93，M39-DPMS 起 94；M40-ASH2 t95 备置撤闸空缺跳号如实登记；M40-CRYSTAL t96 起 95；M40-CAT t97 起 96；M41-笔① t95 转正（栈 grow 缺陷族修复落域）起 97；M41-笔② t98（块层字节域取证矩阵）起 98；M41-笔③ t99（saved-set+补充组矩阵）起 99；M41-笔④ t100（ash 交互面）起 100；M42-FBDEV1 t101（用户态 fb 驱动进程移交链）起 101；M42-FBSVC2 t102（常驻 fbdev 服务活体）起 102；M42-UNIX3 t103（unix socket 域 + Wayland wire 语义面活体）起 103；M42-COMP4 t104（合成器进程面：常驻 waycomp 合流电气面 + 阻塞 accept/EOF 对端终结面 + cascade 仲裁策略承接）起 104；M42-ELF5 t105（用户态 ELF 播种 lane：ring3 编译进程承接）+ t106（桌面链 wl_shm/fd 传递活体）起 106；M42-GEOM6 t107（重排改写面）+ t108（fbdev 驱动进程 ELF 化迁移活体）起 108；M42-INPUT7 t109（waycomp 主体迁移前置：输入链活体）起 109；M42-WAYCOMP8 t110（waycomp 主体 ELF 化迁移活体）起 110；M42-WAYCOMP9 笔⑨ t110 环内升级（客户端全谱 walk + 畸形拒收探针——WIRE 标记 +1，t 号/总数不变，双面板 65）；M42-WAYCOMP10 t111（内核 ISR/抢占路径寄存器契约面标本活体）起 111；M42-WAYCOMP11 笔⑪ t112（卫生批次活体：argv 真消费 + shm 池回收 + 服务重启面）起 112；M42-WAYCOMP12 笔⑫ t113（输入守护 + 阻塞等待双域活体）起 113；M42-WAYCOMP13 笔⑬ t114（evdev 键码映射 + keymap 内容面活体）起 114；M42-WAYCOMP14 笔⑭ t115（wl_pointer axis 族/frame 活体）起 115；M42-WAYCOMP15 笔⑮ t116（wl_keyboard modifiers 语义活体）起 116；M42-WAYCOMP16 笔⑯ t117（输入队列多产者域活体）起 117；M42-WAYCOMP17 笔⑰ t118（kbd→waycomp ISR 转接臂活体）起 118；M42-WAYCOMP18 笔⑱ t119（display.sync/wl_callback 多注册表面活体）起 119；M42-WAYCOMP19 笔⑲ t120（毫秒时间源活体）起 120；M42-DMG20 笔⑳ t121（damage 联合域 SYNC 矩形活体）起 121；M42-DMGC21 笔㉑ t122（commit 发布域批量化活体）起 122；M42-DMGC22 笔㉒ t123（frame callback delete_id 复用面活体）起 123；M42-DMGI24 笔㉔ t124（kbd→waycomp ISR 臂指针/轴域扩展活体）起 124；M42-AUX25 笔㉕ t125（PS/2 aux IRQ12 电气源接线活体）起 125；M42-RDTSC26 笔㉖ t126（rdtsc lfence 序列化读活体）起 126；M42-DMG27 笔㉗ t127（联合域上限细化活体）起 127；M42-DMG28 笔㉘ t128（指针 16px 粗粒度域联动活体）起 128；M42-SPRITE29 笔㉙ t129（光标 sprite 渲染面活体）起 129；M42-AUXR3 笔㉚ t130（ring3 aux 驱动进程活体）起 130；M42-PTRLINK 笔㉛ t131（Enter/Leave 域联动活体）起 131；M42-WHEEL32 笔㉜ t132（IntelliMouse 轮询命令链 + wl_pointer axis 电气源活体：标记五件——T132-ANCHOR/KNOCK/AXIS/SIGN/OK，双面板 130→135）起 132；M42-CLICKF33 笔㉝ t133（click-to-focus 焦点迁移联动面活体：标记五件——T133-BASE/CLICK/MIGRATE/IDEMP/OK，双面板 135→140）起 133；M42-KBREP34 笔㉞ t134（wl_keyboard.repeat_info 键重复公告面活体：标记四件——T134-ANCHOR/REPEAT/NEG/OK，双面板 140→144）起 134；M43-AV12036 笔㊱ t135（wl_pointer.axis_value120 离散步进语义活体：标记四件——T135-ANCHOR/V120/SIGN/OK，双面板 144→148）起 135；M43-KBREP37 笔㊷ t136（键重复生产域 + set_cursor 请求域活体：标记四件——T136-REPEATINFO/REPS/SETCUR/OK，双面板 148→152）起 136；M43-PRIO38 笔电解 t137（产者优先级域活体：标记四件——T137-ANCHOR/BOOT/SEMANTIC/OK，双面板 152→156）起 137；M43-TSC39 笔㊹ t138（TSC deadline one-shot 定时器活体：标记四件——T138-FEATURE/ENABLE/ONESHOT/OK，双面板 156→160）起 138；M43-HWDW40 笔㊺ t139（Explorer 型别链 + IMEX 族谱解码活体：标记五件——T139-ANCHOR/EXPLORER/HWDW/SIGN/OK，双面板 160→165）起 139；M43-CURSOR41 笔㊻ t140（光标直迁域活体：标记四件——T140-BASE/RELINK/IDEMP/OK，双面板 165→169）起 140；M44-MAP42 笔㊼ t141（创建期/map 域直迁活体：标记五件——T141-OPEN/IDEMP/CROSS/BACK/OK，双面板 169→174）起 141；M44-AUXW43 笔㊽ t142（boot wheel/explorer 接线切换活体：标记四件——T142-BOOT/FAMILY/V0/OK + boot 取证行 LUMINA-AUX-BOOT-EXPLORER 双面入列，双面板 174→179）起 142；M44-TSCRG44 笔㊾ t143（真机窗口 TSC deadline 全谱对账活体：标记四件——T143-FEATURE/ONESHOT/REARM/OK，双面板 179→183）起 143；M45-BIT245 笔㊿ t144（真机窗口 bit24=1 CPUID 逐位对账活体：标记四件——T144-AUTH/BITS/JUDGE/OK，双面板 183→187）起 144；M45-MPMC46 笔51 t145（MPMC 环替换 SpinLock 串行化活体：标记四件——T145-STRUCT/MPMC/ISR/OK，双面板 187→191）起 145；M45-RECON47 笔52 t146（真机窗口 bit24=1 实测对账活体：标记四件——T146-WINDOW/PLAN/ROUTE/OK，双面板 191→195）起 146；M46-LDEXEC49 笔55 t147（harbor 机械执行面 ld-lumina.so 交付批活体：ET_DYN 结构判读 + 装载映射/分级缓冲 + GNU 哈希决议链 + 重定位四类写面 + TLS Variant II 布点 + init/fini 互逆序 + dlopen 族 + H-P03 四段打点——标记六件——T147-MAP/RELOC/TLS/INIT/BUDGET/OK，双面板 195→201）起 147；M47-LDCONS53 笔60 t148（装载计划消费面 + ld-lumina.so 本体交付批活体：本体真件机械链 + exec_plan 消费动作序列 + ring3 消费活体〔SYS_MMAP(46)/SYS_MPROTECT(47) 双车道 + 映射页代码 call + 负例三目〕+ 登记面——标记六件——T148-SO/LIVE/REG/OK + 探针面 PROBE/ELEC，双面板 201→207）起 148；M47-DLOPEN54 笔61 t149（dlopen 真消费面活体：DT_NEEDED 装载序真消费链 + ring3 自装载链〔SYS_MMAP(46) 四窗 + rep movsb 拷贝 + ring3 重定位写面 + RX 终旗×2 + call ldlumina_boot + GOT[2] 间呼 core_fn + COPY 读回 + BSS 尾零 + 负例二目 → EXIT(89)〕+ 登记面四行——标记四件 T149-CHAIN/LIVE/REG/OK + 探针面 PROBE/ELEC，双面板 207→213）起 149）；M48-PLTGOT55 笔63 t150（PLT/GOT 惰性绑定电气执行活体——标记四件 T150-PLT/LIVE/REG/OK + 探针面 PROBE/ELEC，双面板 213→219）起 150）；M48-DLSYM56 笔64 t151（dlsym 跨模块查找电气面活体——标记四件 T151-SYM/LIVE/REG/OK + 探针面 PROBE/ELEC，双面板 219→225）起 151）；M48-INIT57 笔65 t152（init_array 执行域活体——标记四件 T152-SO/INIT/LEDGER/OK，双面板 225→229）起 152）；M49-DLCLOSE58 笔67 t153（dlclose 真消费链执行域活体——链卸载序真消费〔依赖先卸 + Kept 幂等 + 末次出册〕+ 单件链 fini 执行台账金值〔读回原值域 + 直取域 + 互逆〕+ 三负例——标记四件 T153-CLOSE/FINI/NEG/OK，双面板 229→233）起 153）；M49-FINI59 笔68 t154（.fini_array 终局执行域活体——终局 fini 台账 + 终局清算 + 两负例——标记四件 T154-EXIT/CLEAR/NEG/OK，双面板 233→237）起 154）；M49-TLS60 笔69 t155（TLS 执行域活体——四模型写面 + DTV 扩展真做 + 三负例——标记四件 T155-WRITE/DTV/NEG/OK，双面板 237→241）起 155）；M49-PGRP62 笔71 t156（进程组/会话域活体——语义核矩阵 + 真车道 + 新码首用——标记四件 T156-MATRIX/LIVE/NEG/OK，双面板 241→245）起 156）；M50-EEXEC65 笔75 t157（EACCES exec 记账域活体——语义核 EACCES 维度 e1..e4 + 真车道 ERR_ACCES(16) 新码首用 + 清位对照放行 + err_to_errno 映射核验——标记四件 T157-MATRIX/LIVE/NEG/OK，双面板 245→249）起 157）；M50-TEXT69 笔79 t158（文本渲染消费面活体——FONT8X16 两域 1520 B 直对账 + title_bar_px 全谱 + render_text 画布对账——标记三件 T158-ANCHOR/RENDER/OK，双面板 249→252）起 158）；M50-XDGSHELL67 笔77 t159（xdg_shell 电气闭环活体——真车道全生命周期 + 标题带动态域 + 会话面负例五目——标记四件 T159-LOOP/TITLE/NEG/OK，双面板 252→256）起 159）；M50-IOPB71 笔81 t160（IOPB 挂 TSS 硬件面活体——挂载取证三元组 + 位域全谱 + ring3 端口电气探针直呼 in/out GP 零显形收割 + 重建面负例——标记四件 T160-IOPB/LIVE/NEG/OK，双面板 256→260）起 160）；M50-MUSLRUN72 笔82 t161（musl 动态全链真件 ring3 真执行活体——双真件页域装载 + 解释器真车道 + 静态/损件双 NEG fail-visible——标记五件 T161-DYN/DYN-OK〔内容面〕/LIVE/NEG/OK，双面板 260→265）起 161）；M51-EXECDYN73 笔84 t162（ring3 SYS_EXEC 动态分流活体——动态分流臂 + 同任务 CR3 替换 musl 真执行 + NEG 三目——标记四件 T162-EXEC/LIVE/NEG/OK，双面板 265→269）起 162）；M51-VECFONT74 笔85 t163（矢量字体栅格化活体——真件语义锚 + python 同源金值对账 + NEG 三目——标记四件 T163-ANCHOR/RENDER/NEG/OK，双面板 269→273）起 163）；M51-XDGPOP75 笔86 t164（xdg_popup 尺寸交互族活体——真车道 popup/size 双车道〔size-configure(1904,944) 单窗盒金值 + placement(14,28) 官方定位公式金值 + min/max 双向钳 (1000,900) + 父窗收场 popup_done 派生域〕+ clamp_minmax 语义核全谱 + 会话面 NEG 七目——标记五件 T164-LOOP/POPUP/SIZE/NEG/OK，双面板 273→278）起 164）；M51-NIC76 笔87 t165（真实 NIC 驱动 Intel 82540EM 活体——PCI 8086:100E 探针 + BAR0 MMIO + CTRL.SLU/STATUS.LU 链路面 + MAC 双车道〔EERD 寄存器车道先行 + RAL/RAH 自动车道回退——车道戳实录〕+ TX/RX 描述符环装配 + ARP 电气回环〔slirp n1 独立网段 who-has 10.0.2.2 应答 spa 断言〕+ NEG 三目〔NotUp/BadLen/idle〕——标记四件 T165-BRINGUP/LIVE/NEG/OK，双面板 278→282）起 165）；M52-E1KIRQ77 笔89 t166（e1000 中断面活体——IOAPIC 路由基础设施〔0xFEC00000 恒等映射 + VERSION/entries 读出 + 全表 mask 收敛〕+ PCI int pin/line 读出 + route〔ISA line → 0x44，BSP LAPIC，level+low〕+ 写后读回五位域对账 + IMS 武装（TXDW|RXT0）+ ARP 二轮通知域计数推进 + NEG 三目〔屏蔽零送达/再武装推进/ICR 净域〕——标记四件 T166-IRQ/LIVE/NEG/OK，双面板 282→286）起 166；M52-POPCON78 笔90 t167（popup 约束域收口活体——place_in_bounds 官方施策序〔flip→slide→resize 逐轴 + 屏域裁剪〕+ v3 reposition 面〔repositioned→configure 官方序双事件〕+ 嵌套父域 + popup_done 传递闭包 + NEG 六目——标记五件 T167-LOOP/REPOS/NEST/NEG/OK，双面板 286→291）起 167）；M52-VULK79 笔91 t168（GPU 加速车道活体——prism::gfx 命令缓冲/队列语义面消费〔Vulkan vkCmd* 同构三域——Fill 行块加速 + Blit 行块/forward-copy + Blend Q8 定点混合〕+ 屏域裁剪 + fence 账户面 + 确定性感锚逐位一致——标记四件 T168-CMD/LIVE/NEG/OK，双面板 291→295）起 168）；M52-HWVULK80 笔92 t169（硬件 Vulkan 队列活体——标记四件 T169-QFAM/ICD/HW/OK）起 169；M52-PCIQLR81 笔93 t170（真机 PCI level+low 口径复评面活体——标记四件 T170-PROF/READBACK/NEG/OK，双面板 295→303〔T169/T170 八件入 required/longrun 双面〕）起 170）；M53-E1KNET82 笔95 t171（e1000↔pulse 接线活体——TX 组帧车道〔pulse::udp/pulse::tcp 官方编码核 + 伪头校验和〕+ RX 分派闸〔ARP 族 + ICMP 三目 + UDP/TCP 解析核 + 校验和 fail-visible〕+ CORE 合成帧语义核七目 + 三相电气回环〔ICMP echo 反射 + DHCP offer 真消费 + TCP SYN→RST——slirp n1 零宿主监听依赖〕——标记五件 T171-CORE/ICMP/UDP/TCP/OK，双面板 303→308）起 171；M53-XDGSTAT83 笔96 t172（xdg_toplevel 状态族消费面活体——标记四件 T172-CORE/WIRE/SESS/OK，双面板 308→312）起 172；M53-CONN84 笔97 t173（e1k↔pulse ConnTable 连接表驱动纵深活体——pulse::tcp 五面承接 + 三相回环之上的 TCP 全握手八拍 + tap 全闸 + NEG 三目——标记五件 T173-TAP/HS/DATA/TEARDOWN/OK，双面板 312→317）起 173；M53-XDGACT85 笔98 t174（状态族 activated/tiled 枚举域扩展活体——决策核扩域谱 + wire 扩域编组 + 会话域 kb_focus 联动/set_tiled 政策域真车道 + 域外 NEG——标记四件 T174-CORE/WIRE/SESS/OK，双面板 317→321）起 174；M55-XHCIRE97 笔102 t178（USB 栈重建批·xHCI bring-up 电气链活体——标记四件 T178-SCAN/LIVE/NEG/OK，双面板 332→336）起 178；M55-XHIDEV98 笔103 t179（EP1 真件字节流车道活体——标记四件 T179-RECV/LIVE/NEG/OK，双面板 336→340）起 179；M56-DNSDEEP99 笔105 t180（DNS 解析面纵深活体——pulse::dns RFC 1035 解析面 + CNAME 跟进链 + 应答缓存域——标记四件 T180-PKT/LIVE/NEG/OK，双面板 340→344）起 180；M57-AHCIRW 笔106 t181（AHCI 读/写扇区真车道纵深活体——WRITE DMA EXT (0x35) → READ DMA EXT (0x25) 真件盘面 4 KiB 数据域回环〔8 扇区单 PRDT 目 + LBA 1000 中段锚回环幂等 + 每命令单生命周期：停车道清窗→命令表重写→PxIS 全清→FRE|ST 上升沿重映射→CI 击发→DHRS/CI 清位有界轮询→收尾停车道〕+ LBA48 CFIS 五双字打包/回解语义核 + 命令头 W 位分道 + 图样发生器单事实源——标记五件 T181-WRITE/READ/COMPARE/NEG/OK，双面板 344→349）起 181；M58 开工批三笔（笔107 AHCIMPRD t182 multi-PRDT 分段车道活体——8 目混合异宽分段 4K/2K/1K/512B 18944 B=37 扇区回环 + 分段算术语义核——标记五件 T182-WRITE/READ/COMPARE/NEG/OK；笔108 AHCIFLUSH t183 FLUSH CACHE EXT (0xEA) 真车道活体——无数据段命令域 + write→flush 持久化序 + flush 后只读回读对账——标记四件 T183-FLUSH/VERIFY/NEG/OK；笔109 XHCIIRQ t184 xHCI 中断化活体——PCI INTx LevelLow 路由 + IMAN/IMOD/USBCMD.INTE 三条件武装 + 桥钩子 IP 清位计数 + QMP 注入臂 B 'b' 真件报告中断交付域——标记五件 T184-ROUTE/ARM/IRQ/NEG/OK，双面板 349→363）起 184）；M59 开工批三笔（笔110 AHCINCQ t185 AHCI NCQ/FPDMA 队列域活体——双 FPDMA 同拍在飞 + SACT 队列域 + SDB FIS 取证——标记五件 T185-QUEUE/DATA/SDB/NEG/OK；笔111 XHICHD t186 xHCI 链式 TRB TD 活体——34 B 跨缓冲双 TRB 数据段 + 单目对照臂——标记四件 T186-CHAIN/DESC/NEG/OK；笔112 USBHUB t187 USB 集线器域开工活体——RouteString 承载第二槽 + 端口域 + 位图拉取——标记四件 T187-HUB/PORT/KBD/OK，双面板 363→376（S8 required 316→329 + longrun 324→337——十三件双面入列）+ SELFTEST_EXPECTED 197/197）起 197）；M59 续批三笔（笔113 AHCINCQ2 t188 NCQ 深度扩域活体——8 tag 深队列双拍写读 + SDB finished 位图取证——标记五件 T188-DEEPW/DEEPR/SDB8/NEG/OK；笔114 XHCWRAP t189 链式 TD 跨环回绕活体——命令环 NOOP 填充回绕 + EP0 链式 TD Link 嵌域穿透 + post 自动回绕基础设施——标记五件 T189-FILL/WRAP/TDWRAP/NEG/OK；笔115 USBHUB2 t190 集线器多端口域活体——8 端口全谱扫描矩阵 + 空口复位臂 + 清域二次扫描幂等域——标记四件 T190-SCAN/CLEAR/NEG/OK，双面板 376→390（S8 required 329→343 + longrun 337→351——十四件双面入列）+ SELFTEST_EXPECTED 211/211）起 211）；M59 三线批三笔（笔116 AHCINCQERR t191 NCQ 错误恢复活体——NCQ NON-DATA 0x63 错误拍 + SDB FIS Error 域 0x04 ABRT + TFES/SACT 粘滞 + PxSERR RWC 净域 + 停车道/COMRESET 恢复拍——标记五件 T191-ERR/SERR/RECOV/NEG/OK；笔117 XHCEP1W t192 EP1 环跨回绕活体——hub EP1 位图拉取填充零 NAK 车道 + Link@63 toggle flip 穿透环首 + 回绕后对照臂——标记五件 T192-FILL/WRAP/AFTER/NEG/OK；笔118 USBHUB3 t193 hub 多层级联活体——hub1 slot3 RouteString 0x2 + kbd2 slot4 tier3 RouteString 0x12 双阶 + 级联端口域/位图拉取/kbd2 环健康——标记五件 T193-CASCADE/TIER3/STS/NEG/OK，双面板 390→405（S8 required 343→358 + longrun 351→366——十五件双面入列）+ SELFTEST_EXPECTED 214/214）起 214）；**M59 三线批暗账翻账**：SELFTEST_EXPECTED 钉回 193/193（census 实测调用数单事实源——声明总数基线漂移 +21 对账实录随批）；M60 开工批三笔（笔119 TCPCON t194 三会话并发真车道活体——tap 全闸九拍交错 + 数据回显交错 + A 臂 tick 穿插零扰隔离 + FIN 对称拆交错 + close_key 三槽归零——标记五件 T194-CONC/SCHED/ISOL/NEG/OK；笔120 TCPZWP t195 零窗探测活体车道——tap 五闸真车道承接〔8B 数据段 + 窗零宣告 + ZWP 1 B 击发段出环字节级对账 + tap 重注 + 窗重开 WindowUpdate + 数据续传〕——标记五件 T195-ZEROWIN/ARM/PROBE/WUP/OK；笔121 TCPPASS t196 被动关闭收尾活体——pulse 十态机扩域〔CloseWait/LastAck〕+ passive 三原语 + tap 真车道三步拍——标记五件 T196-PASSIVE/CLOSEWAIT/LASTACK/NEG/OK，双面板 405→420（S8 required 358→373 + longrun 366→381——十五件双面入列）+ SELFTEST 193→196/196）；M60 续批三笔（笔123 FASTRTX t197 快速重传真车道消费活体——TcpConn.frtx 接入 + e1k tap 三段丢失域三重 dup ACK → EnterRecovery → una 定点重传「RTXC」出环对账 → 出恢复 + cwnd 膨胀/收缩四元金值〔2920/7300→2920〕——标记五件 T197-TRIG/RTX/EXIT/NEG/OK；笔124 SACKBIDIR t198 SACK 双向真车道消费活体——encode_opts/parse_with_opts 选项域扩面 + on_sack_blocks 记账 + sack_una_covered 裸洞判读 → 洞位定点重传 seg1 → InOrder 补齐 8 B drain 对账收口——标记五件 T198-GEN/CONS/HOLE/NEG/OK；笔125 SLIRPEXT t199 slirp 外部真会话承接活体——内核回显服务 4242 真承接域 + 外部域段〔src=10.0.2.2〕tap 注入 + TX 取证戳五元对账 + multiboot1 cmdline「netecho」引导旗标消费面——标记五件 T199-LSTN/ECHO/FIN/NEG/OK，双面板 420→435（S8 required 373→388 + longrun 381→396——十五件双面入列）；**M60 收尾批两笔**（笔126 CONNFRTX t200 ConnTable 槽位快速重传纵深活体——vnet 全局连接表驱动域全谱拍序〔tcp_conn_frtx_dup 槽内 CcState 快速恢复拍自动随行〕+ frtx_state 五元取证 + cwnd 四元金值〔2920/7300→8760→2920〕+ 跨槽隔离 + 越界槽 NEG——标记五件 T200-DUP/INFL/EXIT/NEG/OK；笔127 CONNSACK t201 ConnTable 槽位 SACK 记账纵深活体——sack_apply 记账推进 + sack_gap 裸洞判读 → 洞位定点重传 seg2 → 洞闭合收口 + NEG 五目——标记五件 T201-APPLY/GAP/HOLE/NEG/OK，双面板 435→445（S8 required 388→398 + longrun 396→406——十件双面入列）；**M61 开工批五笔**（笔128 ECHOBIG t202 回显大载荷承接〔CAP 2048 扩容 + 600 B 整段 + 分段交错〕——标记五件 T202-BIG/SEG/NEG/FIN/OK；笔129 ECHORTX t203 回显段 RTO 重传臂〔随行武装 + 合成时刻击发 + 退避耗尽〕——标记五件 T203-ARM/ZERO/FIRE/EXHAUST/OK；笔130 USBMOUSE t204 HID mouse 语义核内核侧消费〔gold/neg 矩阵 + EP1 管线预埋〕——标记五件 T204-FEED/GOLD/NEG/PIPE/OK；笔131 AHCI2P t205 第二端口并行车道〔端口 1 IDENTIFY + 读写回环 + 空口 NEG〕——标记五件 T205-PI/IDENT/RW/NEG/OK；笔132 LAYOUT t206 布局政策域〔layout_plan 金值 + 裁剪 + apply_layout〕——标记五件 T206-PLAN/GOLD/CLIP/NEG/OK，双面板 445→470（S8 required 398→423 + longrun 406→431——廿五件双面入列）+ SELFTEST 201→206/206）。**随行暗账翻账**：SELFTEST_EXPECTED 漏改修正（v0.47.0 定版轮面板 398/406 已扩但 EXPECTED 停留 199/199——若冒烟全绿将误判 FAIL 的潜伏偏差，本批修正 206/206 对账实录随批）。。**M63 开工批三笔**（笔138 ZORDER t212 + 笔139 HIDDESC t213 + 笔140 LOGARC t214，双面板 495→510〔S8 required 448→463 + longrun 456→471〕+ SELFTEST 211→214/214）。**M63 收尾批两笔**（笔141 DRAWSEQ t215 绘制序消费接线〔draw_order_z 环域 z 秩单事实源 + 创建期挂顶 + 销毁域摘除〕+ 笔142 HIDUSE t216 descriptor usage 精判〔parse_report_desc_usage usage 键控 X@1/Y@2/Wheel@3 + 真件 52 B 精判对账〕——标记十件 T215-REG/RAISE/NEG/OK + T216-USE/REAL/LIVE/NEG/OK，双面板 510→519〔S8 required 463→472 + longrun 471→480〕+ SELFTEST 214→216/216）。**M64 开工批三笔**（笔144 STACKAPI t217 堆叠序 API 客户端域〔lumina_window v1 三请求 wire 真车道 + zorder 环同源核消费〕+ 笔145 AHCIBATCH t218 齐宽满额批车道〔64 扇区单命令 DMA 回环 + OOB 探针〕+ 笔146 KLOG t219 结构化日志环形账面〔等级/域/时戳/环覆写/楼层过滤〕——标记十三件 T217-BIND/RAISE/LOWER/ACT/NEG/OK + T218-BATCH/NEG/OK + T219-KLOG/FILT/WRAP/OK，双面板 519→532〔S8 required 472→485 + longrun 480→493〕+ SELFTEST 216→219/219）。**M64 续批一笔**（笔147 ANNOUNCE t220 lumina_window 常驻公告面翻账 + 真客户端 bind 车道——常驻公告 156→192 B 六目〔内核 40+ 处字节账 + WC_SVC/INPUT 双 ELF gen 同源随行〕——标记五件 T220-ANN/BIND/STACK/NEG/OK，双面板 532→537〔S8 required 485→490 + longrun 493→498〕+ SELFTEST 219→220/220）。**M65 开工批两笔**（笔148 PMWIN t221 物理机专属窗六项〔R1/R3/R1′/R4/R6/R8——真机窗成像/锚窗全缺专属语义 + boot 闸 + boot 行 LUMINA-PMWIN-BOOT〕+ 笔149 KLOGOUT t222 klog 出域消费面〔SYS_KLOG_SNAPSHOT(52)/SYS_KLOG_CLOCK(53)——ABI v0.27〕——标记十一件 T221-LANE/GATE/MATER/NEG/OK〔+boot 行〕+ T222-LINE/CONS/TSMS/NEG/OK，双面板 537→548〔S8 required 490→501 + longrun 498→509——十一标记双面入列〕+ SELFTEST 220→222/222）。**M65 续批一笔**（笔150 PXWIN t223 像素级渲染接线——pmwin 窗槽 → fb 合成执行器窗格五标记双面入列〔T223-PLAN/PAINT/WIRE/NEG/OK〕，双面板 548→558〔S8 required 501→506 + longrun 509→514〕；随行笔151 ATTRDX 归因器 DX——attr 模块单事实源 + attribute 子命令 + 宿主测试五件无 census 项）+ SELFTEST 222→223/223。
const SELFTEST_EXPECTED: &str = "257/257";

/// TLV 请求帧：tag 0x0007，value = b"lumina-m5"。
const TLV_REQ: &[u8] = &[
    0x07, 0x00, // tag = 0x0007（LE）
    0x09, 0x00, // len = 9（LE）
    b'l', b'u', b'm', b'i', b'n', b'a', b'-', b'm', b'5',
];
/// 应答 value 长度（"lumina-m5-ACK" = 13）。
const TLV_RESP_VALUE_LEN: usize = 13;

/// swap scratch 盘（M7-B：1 MiB 全零，挂从通道主盘 index=2；
/// 位于 lumina-build 产物区，不入源码树；M65 续批通用化收口——
/// build_root() 派生）。
fn swap_img() -> String {
    format!("{}/runtime/swap.img", build_root())
}

/// LFS1 数据盘（M17-①：1 MiB 全零，挂主通道从盘 index=1；空白盘首次
/// 挂载即格式化，产物区纪律同 swap 盘）。全零重建 = 每轮冒烟从空白
/// 介质起步（格式化路径确定性覆盖；持久化断言在盘内跨卸载重挂）。
fn disk_img() -> String {
    format!("{}/runtime/disk.img", build_root())
}

/// SATA 试验盘（t176 IDENTIFY 金值域——4 MiB = 8192 扇区，文件缺失
/// 即建：raw 零填域，扇区数 = 尺寸/512 恒定）。
fn sata_img() -> String {
    format!("{}/runtime/sata-test.img", build_root())
}
/// M61-AHCI2P（笔131）第二盘面（AHCI 端口 1——双盘并行车道域）。
fn sata2_img() -> String {
    format!("{}/runtime/sata-test2.img", build_root())
}
/// SATA 试验盘扇区数（4 MiB / 512 B——t176 sectors 金值）。
const SATA_SECTORS: u64 = 8192;

/// 确保 SATA 试验盘在位（缺失即建 + 定长截断——幂等域）。
fn ensure_sata_img() {
    use std::io::Write as _;
    let sata = sata_img();
    let path = std::path::Path::new(&sata);
    let want = SATA_SECTORS * 512;
    let exists = path.metadata().map(|m| m.len() == want).unwrap_or(false);
    if exists {
        return;
    }
    if let Ok(mut f) = std::fs::File::create(path) {
        let _ = f.set_len(want);
        let _ = f.flush();
    }
}

/// 确保 AHCI 第二试验盘在位（M61-AHCI2P 笔131——缺失即建 + 定长截断，
/// [`ensure_sata_img`] 幂等域同谱）。
fn ensure_sata2_img() {
    use std::io::Write as _;
    let sata = sata2_img();
    let path = std::path::Path::new(&sata);
    let want = SATA_SECTORS * 512;
    let exists = path.metadata().map(|m| m.len() == want).unwrap_or(false);
    if exists {
        return;
    }
    if let Ok(mut f) = std::fs::File::create(path) {
        let _ = f.set_len(want);
        let _ = f.flush();
    }
}

/// M33-F1：busybox 介质路径（multiboot module 通道 = QEMU `-initrd`）。
/// 缺位时 S8 fail-visible（制备证据链必修；一次性获取 =
/// scripts/busybox-fetch.sh；M65 续批通用化收口——build_root() 派生）。
fn busybox_media() -> String {
    format!("{}/runtime/busybox/busybox", build_root())
}

/// M50-MUSLRUN72 笔82：动态链真件介质路径（multiboot module 1/2 通道 =
/// `-initrd` 逗号多模块；在库真件 artifacts/musl——Alpine v3.19 musl
/// 1.2.4 ld-musl-x86_64.so.1 + busybox 1.36.1 动态 PIE，笔80 MUSL70
/// 入库）。缺位时 S8 fail-visible（M65 续批通用化收口——
/// workspace_root() 派生，任意克隆位置可用）。
fn musl_dyn_media() -> String {
    format!("{}/artifacts/musl/busybox-dynamic", workspace_root())
}
fn musl_interp_media() -> String {
    format!("{}/artifacts/musl/ld-musl-x86_64.so.1", workspace_root())
}

/// M51-VECFONT74 笔85：矢量字体真件介质路径（multiboot module 3 通道；
/// 在库真件 artifacts/fonts——DejaVu Sans Mono 1.16，笔85 入库）。
/// 缺位时 S8 fail-visible（workspace_root() 派生）。
fn vecfont_media() -> String {
    format!("{}/artifacts/fonts/DejaVuSansMono.ttf", workspace_root())
}

/// 四模块 initrd 参数（busybox 静态 + busybox-dynamic + ld-musl +
/// DejaVuSansMono.ttf——逗号多模块 = multiboot module 0/1/2/3 顺序
/// 注入，boot staging 四件媒体通道同步）。
fn initrd_media() -> String {
    format!(
        "{},{},{},{}",
        busybox_media(),
        musl_dyn_media(),
        musl_interp_media(),
        vecfont_media()
    )
}

/// S8 批跑域实体（smoke_inner_ex None 域委托——判据 exit 33 + 面板）。
fn smoke_inner() -> bool {
    smoke_inner_ex(None, None)
}

/// S8/ISO 引导实测统一实体（M67 boot 源参数化）：`iso_boot = None` =
/// S8 `-kernel`/`-initrd` 批跑域（判据 exit 33 + required 面板）；
/// `Some(iso)` = ISO `-cdrom` 引导实测域（S8 拓扑全复刻 + 判据三阶
/// census/BOOTPERF/BEAT×2——桌面常驻域抵达即收，QEMU 杀进程零孤儿）；
/// `fw` = UEFI 域固件注入（OVMF 单件 -bios / 配对 pflash）。
fn smoke_inner_ex(iso_boot: Option<&str>, fw: Option<&BootDomain>) -> bool {
    // 0) swap 盘就位（M7-B 自检 27 的 ATA PIO 探测/读写对象；每次重建）
    let swap = swap_img();
    let disk = disk_img();
    let busybox = busybox_media();
    if let Some(dir) = std::path::Path::new(&swap).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::write(&swap, vec![0u8; 1024 * 1024]).is_err() {
        eprintln!("[FAIL] S8-smoke：swap scratch 盘创建失败：{swap}");
        return false;
    }
    // 0b) LFS1 数据盘就位（M17-① 自检 56 的 ATA PIO 挂载对象；每次重建）
    if std::fs::write(&disk, vec![0u8; 1024 * 1024]).is_err() {
        eprintln!("[FAIL] S8-smoke：LFS1 数据盘创建失败：{disk}");
        return false;
    }
    // 0c) M33-F1 busybox 介质就位检查（fail-visible：S8 起制备链必修）
    let busybox_ok = std::path::Path::new(&busybox)
        .metadata()
        .map(|m| m.len() > 0)
        .unwrap_or(false);
    if !busybox_ok {
        eprintln!(
            "[FAIL] S8-smoke：busybox 介质缺位：{busybox}（一次性获取：sh scripts/busybox-fetch.sh）"
        );
        return false;
    }
    eprintln!("[S8-smoke] busybox 介质在位：{busybox}");
    // 0c-2) M50-MUSLRUN72 笔82 动态链真件介质就位检查（fail-visible）
    // + M51-VECFONT74 笔85 矢量字体真件随行（module 3 通道）
    for (name, path) in [
        ("busybox-dynamic", musl_dyn_media()),
        ("ld-musl-x86_64.so.1", musl_interp_media()),
        ("DejaVuSansMono.ttf", vecfont_media()),
    ] {
        let ok = std::path::Path::new(&path)
            .metadata()
            .map(|m| m.len() > 0)
            .unwrap_or(false);
        if !ok {
            eprintln!("[FAIL] S8-smoke：真件介质缺位：{name}：{path}（在库 artifacts）");
            return false;
        }
        eprintln!("[S8-smoke] 真件介质在位：{name}：{path}");
    }
    // 1) objcopy 产出裸映像（QEMU multiboot1 仅接受 32 位可装载映像）
    let kelf = kernel_elf();
    let kbin = kernel_bin();
    let code = run_logged(
        "S8-smoke",
        "objcopy",
        &["-O", "binary", kelf.as_str(), kbin.as_str()],
    );
    if code != Some(0) {
        eprintln!("[FAIL] S8-smoke：objcopy 产出映像失败，详见 S8-smoke.log");
        return false;
    }
    // 2) QEMU 无头启动：串口走 stdio（双向管道）+ isa-debug-exit 自动退出；
    //    超时由下方看门狗直接杀 QEMU 本体（timeout 包裹会漏杀孤儿进程）
    // M55-XHIDEV98：QMP socket 陈旧件清域（server,nowait 建立前置——
    // 残留 socket 文件会让绑定冲突 fail-visible）。
    let _ = std::fs::remove_file(QMP_SOCK);
    let swap_drive = format!("file={},format=raw,if=ide,index=2,media=disk", swap_img());
    let disk_drive = format!("file={},format=raw,if=ide,index=1,media=disk", disk_img());
    // M54-AHCIE95 笔100：AHCI 电气域真车道设备（ich9-ahci HBA + 试验盘
    // 挂总线 0 口——t176 IDENTIFY 0xEC 击发域；参数面增量，既有 IDE
    // 双盘零扰）。
    ensure_sata_img();
    ensure_sata2_img();
    let sata_drive = format!(
        "file={},format=raw,if=none,id=drvsata,media=disk",
        sata_img()
    );
    let sata_dev = "ide-hd,drive=drvsata,bus=ahci0.0,cyls=8192,heads=1,secs=1";
    // M61-AHCI2P（笔131）：第二盘挂 AHCI 端口 1（双盘并行车道域——
    // 加法不扰既有车道：2/3/4/5 口仍空，t176/t190 空口金值守恒）。
    let sata2_drive = format!(
        "file={},format=raw,if=none,id=drvsata2,media=disk",
        sata2_img()
    );
    let sata2_dev = "ide-hd,drive=drvsata2,bus=ahci0.1,cyls=8192,heads=1,secs=1";
    let initrd = initrd_media();
    // M30-X1 t73 取证升级（滤波升级）：LUMINA_S8_PCAP 环境门控 filter-dump
    // 全账捕获——"1" 用默认路径，其余值为显式路径；unset 时零行为变化
    // （默认参数面不变）。捕获层在 netdev 侧，客户机 RX 通路设备级死亡
    // （M27-R1 实证「used 回写 ≠ 交付 netdev」B 面）与 A 面回声窗都在账。
    let pcap_path = match std::env::var("LUMINA_S8_PCAP") {
        Ok(v) if v == "1" => Some(format!("{}/logs/t73-hunt.pcap", build_root())),
        Ok(v) if !v.is_empty() => Some(v),
        _ => None,
    };
    // M53-E1KNET82 诊断门控：LUMINA_S8_PCAP1 置位 → n1 线包捕获（临时
    // 取证域——车道实录零虚构；定版前回撤或保留随裁决）。
    let pcap1_path = match std::env::var("LUMINA_S8_PCAP1") {
        Ok(v) if v == "1" => Some(format!("{}/logs/t171-e1k.pcap", build_root())),
        Ok(v) if !v.is_empty() => Some(v),
        _ => None,
    };
    // M54-AHCIE95 取证门控：LUMINA_S8_AHCITRACE=1 → QEMU ahci trace
    // 落盘（t176 真车道击发域取证——零虚构纪律；默认面零行为变化）。
    let ahci_trace = std::env::var("LUMINA_S8_AHCITRACE").as_deref() == Ok("1");
    let seabios = qemu_bios_seabios();
    let qbios = qemu_bios_data();
    let mut qemu_args: Vec<String> = vec![("-L", seabios.as_str()), ("-L", qbios.as_str())]
        .into_iter()
        .flat_map(|(a, b)| [a.to_string(), b.to_string()])
        .collect();
    // M67 boot 源参数化：S8 批跑域 = -kernel/-initrd；ISO 引导实测域 =
    // -cdrom/-boot d（S8 拓扑全复刻——223 件自检拓扑依赖域同谱）。
    match iso_boot {
        Some(iso) => {
            // M67 翻账：`-cdrom` 速记形态 = if=ide,index=2 域——与 S8 swap
            // 盘 index=2 冲突（QEMU exit=1「drive with bus=1 unit=0 exists」
            // 首割揭雷）；显式 drive 域改挂 index=0（主通道主盘——S8 拓扑
            // 空槽）+ -boot d 首光驱引导。
            qemu_args.push("-drive".into());
            qemu_args.push(format!(
                "file={iso},format=raw,if=ide,index=0,media=cdrom,readonly=on"
            ));
            qemu_args.push("-boot".into());
            qemu_args.push("d".into());
        }
        None => {
            qemu_args.push("-kernel".into());
            qemu_args.push(kbin.clone());
            qemu_args.push("-initrd".into());
            qemu_args.push(initrd.clone());
        }
    }
    // M67 显示门控：LUMINA_DISPLAY=sdl/gtk/... 时显示窗随行（用户眼见
    // 桌面域——ISO desktop 旗标引导绿轮窗亲见 GUI；缺省 none 保持 CI
    // 无头判据域零扰——串口判据三阶/TLV 宿主驱动/QMP 注入臂均不依赖
    // 显示域，行为面零变化）。
    let display_mode = std::env::var("LUMINA_DISPLAY").unwrap_or_else(|_| "none".to_string());
    // M68 单核域实测位：LUMINA_ISO_SMP=1 → ISO 引导域 -smp 1（拓扑其余
    // 面不变——单核引导/桌面可达性实测域）；缺省 2（发布级判据域——S8
    // 批跑域固定 2 零接触）。
    let iso_smp = std::env::var("LUMINA_ISO_SMP").unwrap_or_else(|_| "2".to_string());
    qemu_args.extend(
        [
            "-drive",
            disk_drive.as_str(),
            "-drive",
            swap_drive.as_str(),
            "-device",
            "ich9-ahci,id=ahci0",
            "-drive",
            sata_drive.as_str(),
            "-device",
            sata_dev,
            // M61-AHCI2P：第二盘（AHCI 端口 1——加法不扰既有车道）。
            "-drive",
            &sata2_drive,
            "-device",
            sata2_dev,
            "-m",
            "256M",
            "-cpu",
            "qemu64,+tsc-deadline", // M43-TSC39 笔㊹：TSC-Deadline 特性位（CPUID.01H:ECX bit24）
            "-smp",
            iso_smp.as_str(), // M68：单核域实测位 LUMINA_ISO_SMP（缺省 2）
            "-display",
            display_mode.as_str(),
            "-no-reboot",
            "-serial",
            "stdio",
            "-device",
            "isa-debug-exit,iobase=0xf4,iosize=0x04",
            // M24-⓪ 对账：网络面自检（t68-t71）需 virtio-net-pci 在场，
            // 参数与 demo_m23b_driver.py 批跑面对齐；缺设备时 net 三项恒
            // FAIL，ci 门禁面失真（本先例 71/71 全绿后才可提交）。
            "-device",
            "virtio-net-pci,netdev=n0,disable-legacy=on",
            "-netdev",
            "user,id=n0",
            // M51-NIC76 笔87：真实 NIC 驱动面自检（t165）需 e1000 在场——
            // Intel 82540EM 真硬件件（第二 netdev 独立 slirp 网段），
            // mac=52:54:00:ab:cd:e1 定值金值锚（E1K_MAC_GOLD 同源）。
            "-device",
            "e1000,netdev=n1,mac=52:54:00:ab:cd:e1",
            "-netdev",
            "user,id=n1",
            // M82-VGPU 笔1：virtio-gpu 硬件加速通道自检（t245）需
            // virtio-gpu-pci 在场——modern-only 传输（disable-legacy=on 与
            // vnet 同谱：vendor 0x1AF4 + device 0x1050；裸缺省 transitional
            // 为 0x1010 legacy 域——探针不中实录），xres/yres 对齐 VBE fb 1920×1080 几何
            // （fb 零拷贝直通域全幅对账）。缺设备域（真机 VBE/TCG 谱）
            // t245 走 absent 软核退让谱判据（双域判读）。
            "-device",
            "virtio-gpu-pci,xres=1920,yres=1080,disable-legacy=on",
            // M55-XHCIRE97 笔102：xHCI 电气域真车道设备（nec-usb-xhci 主控
            // + usb-kbd 挂根口 1——t178/t179 真件字节流击发域；参数面增
            // 量，既有 IDE/SATA/网卡域零扰）。QMP socket：宿主侧注入臂
            // （input-send-event 'a' 按下/释放——真件报告字节源）。
        ]
        .into_iter()
        .map(String::from),
    );
    // M55-XHIDEV98 参数面补全（回收事故揭雷实录——半成品提交 44e301d
    // 缺参数域：注释在案而设备缺席，T178-SCAN hits=0 → SELFTEST 175/179
    // FAIL）：xHCI 真车道三件——主控 / 器件 / QMP 注入 socket
    // （server,nowait——宿主注入臂建立前置；陈旧 socket 文件 411 行
    // 已清域）。参数面增量，既有 IDE/SATA/网卡域零扰。
    qemu_args.push("-device".into());
    qemu_args.push("nec-usb-xhci,id=xhci0".into());
    // M59-USBHUB 笔112：USB 集线器域拓扑（usb-hub 挂根口 1 + usb-kbd
    // 挂 hub 下行口 0〔path "1.1"——QEMU usb_port_location i+1 实录
    // 口径〕——t187 集线器域开工 + t179/t184 真件车道经集线器路由域；
    // 创建序 = 命令行序：hub 先建占根口，kbd port=1.1 精确布点）。
    qemu_args.push("-device".into());
    qemu_args.push("usb-hub,id=hub0".into());
    qemu_args.push("-device".into());
    qemu_args.push("usb-kbd,port=1.1".into());
    // M59 三线批 USBHUB3 笔118：hub 多层级联拓扑（usb-hub 挂 hub0 口
    // 2〔path "1.2"——QEMU usb_port_location 链式构串 + usb_claim_port
    // strcmp 精确匹配实录〕+ usb-kbd 挂 hub1 口 1〔path "1.2.1"——
    // **tier3 双阶嵌套布点**〕——t193 级联域 + RouteString 0x12 承载
    // 域；创建序 = 命令行序：hub1 先建占口，kbd2 port=1.2.1 精确布点）。
    // M59 三线批 USBHUB3 笔118（M59-DX 揭雷翻账）：tier3 = **第三级
    // 集线器**（usb-hub 挂 hub1 口 1 path "1.2.1"——双阶 nibble 域）。
    // **kbd2 撤域实录**：第二 usb-kbd 在场即 t179/t184 EP1 真件字节流
    // 车道全灭（三轮 recv=0 实录 + 旧拓扑 recv=2 对照轮收口——QEMU
    // input handler 多键盘路由域与 S8 注入臂语义域互斥，tier3 器件
    // 域改由纯集线器纵深承载，输入层零扰动）。
    qemu_args.push("-device".into());
    qemu_args.push("usb-hub,id=hub1,port=1.2".into());
    qemu_args.push("-device".into());
    qemu_args.push("usb-hub,id=hub2,port=1.2.1".into());
    // M61 收尾批 笔134 USBMOUSE-TRI：usb-mouse 真件挂 xhci0 根口 2
    // （path "2"——根口 1 已占 hub0，根口 2 空闲布点——usb_port_location
    // 根口直挂域）。真件拓扑批次裁决域：mouse 类与 S8 键盘注入臂路由
    // 域互斥（kbd2 撤域实录同谱判读——键盘事件路由零扰判据），t204
    // EP1 管线预埋的真件在场零干扰裁决 + t190 扫描矩阵连锁金值对账
    // 随实录归因（裁决通过判据 = USB 域全谱 T178-T193/T204 恒绿 +
    // T179/T184 真件字节流 recv 计数不衰减）。
    // [对照臂裁决收口] 笔134：对照臂（撤鼠三轮 199-205/206——run17 199/206 七残窗 /
    // run18 205/206 单残窗 / run19 201/206 五残窗）与带鼠臂（16 轮 200-205/206）谱型
    // 同域〔mpmc 67%≈69% + 网络族同带宽——失败频率与拓扑无关，宿主负载时段漂移域〕
    // ——裁决通过，usb-mouse 真件拓扑恢复保持入库。
    qemu_args.push("-device".into());
    qemu_args.push("usb-mouse,id=mouse0,port=2".into());
    // M74-USBPTR：usb-tablet 真件挂 xhci0 根口 3（path "3"——根口 1
    // hub0 / 根口 2 usb-mouse 既占后续布点；QEMU usb-tablet = 绝对指针
    // 器件〔report 协议 6 B：btn + X16LE + Y16LE + wheel，无 boot 协议〕
    // ——t224 真件字节流击发域 + 桌面 USB 指针车道消费面。QEMU 输入
    // 路由域：abs 事件 → tablet 处理器 / rel 事件 → mouse 处理器（
    // INPUT_EVENT_MASK_ABS/REL 分域——双器件零争用；btn 双达互不干扰）。
    qemu_args.push("-device".into());
    qemu_args.push("usb-tablet,id=tablet0,port=3".into());
    qemu_args.push("-qmp".into());
    qemu_args.push(format!("unix:{QMP_SOCK},server,nowait"));
    // M33-T1 取证门控：LUMINA_QEMU_INT=1 → QEMU -d int 异常级 trace
    // （QEMU 视角的 #PF err/cr2/walk 落盘，页表层取证对账用；unset 零行为）
    if ahci_trace {
        qemu_args.push("-trace".into());
        qemu_args.push("enable=ahci*".into());
        qemu_args.push("-trace".into());
        qemu_args.push("enable=ide*=on".into());
        qemu_args.push("-D".into());
        qemu_args.push(format!("{}/logs/t176-ahci-trace.log", build_root()));
    }
    // M55-XHCIRE97 取证门控：LUMINA_S8_XHCITRACE=1 → QEMU usb_xhci
    // trace 落盘（t178 真车道击发域取证——零虚构纪律；默认面零行为变化）。
    if std::env::var("LUMINA_S8_XHCITRACE").as_deref() == Ok("1") {
        qemu_args.push("-trace".into());
        qemu_args.push("enable=usb_xhci*".into());
        qemu_args.push("-D".into());
        qemu_args.push(format!("{}/logs/t178-xhci-trace.log", build_root()));
    }
    if std::env::var("LUMINA_QEMU_INT").as_deref() == Ok("1") {
        qemu_args.push("-d".into());
        qemu_args.push("int".into());
        qemu_args.push("-D".into());
        qemu_args.push(format!("{}/logs/qemu-int.log", build_root()));
    }
    if let Some(path) = &pcap_path {
        qemu_args.push("-object".into());
        qemu_args.push(format!("filter-dump,id=pcapf0,netdev=n0,file={path}"));
        println!("[S8-smoke] pcap 滤波捕获在案：{path}");
    }
    if let Some(path) = &pcap1_path {
        qemu_args.push("-object".into());
        qemu_args.push(format!("filter-dump,id=pcapf1,netdev=n1,file={path}"));
        println!("[S8-smoke] n1 pcap 滤波捕获在案：{path}");
    }
    // M67 UEFI 域固件注入（OVMF——单件 -bios / 配对 pflash，VARS 可写
    // 副本落构建区随行；BIOS 域 SeaBIOS 缺省零注入）。
    if iso_boot.is_some() {
        if let Some(BootDomain::Efi { code, vars }) = fw {
            if let Some(vt) = vars {
                let vars_copy = format!("{}/ovmf-vars-efi.fd", build_root());
                let _ = std::fs::copy(vt, &vars_copy);
                qemu_args.push("-drive".into());
                qemu_args.push(format!("if=pflash,format=raw,readonly=on,file={code}"));
                qemu_args.push("-drive".into());
                qemu_args.push(format!("if=pflash,format=raw,file={vars_copy}"));
            } else {
                qemu_args.push("-bios".into());
                qemu_args.push(code.clone());
            }
        }
    }
    let mut child = match Command::new(qemu_bin())
        .args(&qemu_args)
        .env("LD_LIBRARY_PATH", qemu_lib())
        .env("QEMU_MODULE_DIR", qemu_module_dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[FAIL] S8-smoke：QEMU 启动失败：{e}");
            return false;
        }
    };
    // 看门狗：480 s 后强杀（步进睡眠，进程先退出则提前收工）。
    // M59 扩容依据：集线器域枚举链 soft 确认窗（无数据段请求事件缺席
    // 怪癖域 3 s/目 ×3）+ t185/t186/t187 三相位预算窗 + 沙箱慢速域漂
    // 移 2-3× 窗——M58 300 s 门实测触顶（T184-ARM 后看门狗击杀实录，
    // 非内核挂死——serial 终止线与杀窗对账翻账）。
    // M10 扩容依据：新增三自检（t34 双核 ring3 抢占窗口 + t35 八次盘 I/O
    // 的阻塞化换入链 + t36 等待/收割），TCG 下全程实测 ~80 s（v0.9 =
    // ~50 s @55s 门），余量取整 150 s；M42-DMGL22/23 随行扩容（t122/t123
    // 活体 + t110 round3 多 registry 批会话轮——每轮含 REGISTER paint +
    // teardown 全 pane compose 全屏域，S8 全程实测 ~56-91 s @ 宿主负载
    // 漂移 2-3× 窗——300 s 门给全谱余量）。
    // M68 单核域实测位：LUMINA_ISO_WATCHDOG_SECS 覆盖（单核 TCG 全谱
    // ~2× 双核窗——单核验证轮扩窗用；缺省 480 双核判据域零变化）。
    let watchdog_secs: u64 = std::env::var("LUMINA_ISO_WATCHDOG_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(480);
    let pid = child.id();
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let wd = std::sync::Arc::clone(&done);
    let watchdog = std::thread::spawn(move || {
        for _ in 0..watchdog_secs {
            if wd.load(std::sync::atomic::Ordering::Relaxed) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        let _ = Command::new("kill").args(["-9", &pid.to_string()]).output();
    });

    let Some(mut stdout) = child.stdout.take() else {
        eprintln!("[FAIL] S8-smoke：stdout 管道缺失");
        return false;
    };
    let Some(mut stdin) = child.stdin.take() else {
        eprintln!("[FAIL] S8-smoke：stdin 管道缺失");
        return false;
    };
    let Some(mut stderr) = child.stderr.take() else {
        eprintln!("[FAIL] S8-smoke：stderr 管道缺失");
        return false;
    };
    let mut all: Vec<u8> = Vec::new();
    let mut buf = [0u8; 512];
    let mut tlv_ok = false;

    // 阶段 1：等 READY → 发请求帧
    let mut sent = false;
    // 阶段 2：等 RESP 前缀 → 读 4+len 字节验证
    let mut resp_checked = false;
    // M55-XHIDEV98 注入臂旗：T178-OK 显形 → QMP 注入一次。
    let mut qmp_inject = false;
    // M58-XHCIIRQ 注入臂 B 旗：T184-ARM 显形 → QMP 注入 'b' 一次。
    let mut qmp_inject_b = false;
    // M62-MOUSEEP1 注入臂 C/C2 旗：T211-ARM/ARM2 显形 → rel/btn 注入。
    let mut qmp_inject_c = false;
    let mut qmp_inject_c2 = false;
    // M74-USBPTR 注入臂 D/D2 旗：T224-ARM/ARM2 显形 → abs/btn 注入。
    let mut qmp_inject_d = false;
    let mut qmp_inject_d2 = false;
    // M67 ISO 引导实测域判据三阶跟踪（census 首行 + BOOTPERF + BEAT×2
    // ——宿主墙钟相位首见戳；S8 域零消费零扰动）。
    let iso_mode = iso_boot.is_some();
    let iso_t0 = Instant::now();
    let mut bootperf_ms: Option<u128> = None;
    let mut beats = 0usize;
    // M69 引导菜单键选旗（ISO 缺省翻案 Fast Desktop 后，boot-test 需要
    // 主动选全谱自检入口：BIOS 域 boot: 提示符键入 lumina\r；EFI 域
    // GRUB 菜单下移+回车选第二项——串口 stdin 车道，单次注入）。
    let mut menu_sent = false;

    loop {
        match stdout.read(&mut buf) {
            Ok(0) => break, // EOF（进程退出）
            Ok(n) => all.extend_from_slice(&buf[..n]),
            Err(_) => break,
        }
        if !qmp_inject && find(all.as_slice(), b"LUMINA-T178-OK").is_some() {
            qmp_inject = true;
            eprintln!("[S8-smoke] QMP 注入臂出发：T178-OK 显形 → usb-kbd 'a' 按下(800ms)/释放");
            spawn_qmp_injector();
        }
        // M58-XHCIIRQ 注入臂 B：T184-ARM 显形 → QMP 注入 'b' 一次。
        if !qmp_inject_b && find(all.as_slice(), b"LUMINA-T184-ARM").is_some() {
            qmp_inject_b = true;
            eprintln!("[S8-smoke] QMP 注入臂 B 出发：T184-ARM 显形 → usb-kbd 'b' 按下(800ms)/释放");
            spawn_qmp_injector_b();
        }
        // M62-MOUSEEP1 注入臂 C：T211-ARM 显形 → rel x+10/y+20/左键按下。
        if !qmp_inject_c && find(all.as_slice(), b"LUMINA-T211-ARM\xef\xbc\x88").is_some() {
            qmp_inject_c = true;
            eprintln!(
                "[S8-smoke] QMP 注入臂 C 出发：T211-ARM 显形 → usb-mouse rel x+10/y+20 + 左键按下"
            );
            spawn_qmp_injector_c();
        }
        // M62-MOUSEEP1 注入臂 C2：T211-ARM2 显形 → 左键释放拍。
        if !qmp_inject_c2 && find(all.as_slice(), b"LUMINA-T211-ARM2").is_some() {
            qmp_inject_c2 = true;
            eprintln!("[S8-smoke] QMP 注入臂 C2 出发：T211-ARM2 显形 → usb-mouse 左键释放");
            spawn_qmp_injector_c2();
        }
        // M74-USBPTR 注入臂 D：T224-ARM 显形 → abs 注入（usb-tablet
        // 真件报告字节源——缺臂即 T224-EP1 标记恒缺同谱翻账预记）。
        if !qmp_inject_d && find(all.as_slice(), b"LUMINA-T224-ARM\xef\xbc\x88").is_some() {
            qmp_inject_d = true;
            eprintln!("[S8-smoke] QMP 注入臂 D 出发：T224-ARM 显形 → usb-tablet abs x=0x4000/y=0x2000 + 左键按下");
            spawn_qmp_injector_d();
        }
        // M74-USBPTR 注入臂 D2：T224-ARM2 显形 → abs 移位 + 左键释放拍。
        if !qmp_inject_d2 && find(all.as_slice(), b"LUMINA-T224-ARM2").is_some() {
            qmp_inject_d2 = true;
            eprintln!("[S8-smoke] QMP 注入臂 D2 出发：T224-ARM2 显形 → usb-tablet abs x=0x6000/y=0x5000 + 左键释放");
            spawn_qmp_injector_d2();
        }
        // M69 引导菜单键选（ISO 缺省 Fast Desktop 翻案——boot-test 主动
        // 选全谱自检入口；S8 批跑域零消费零扰动）。
        if iso_mode && !menu_sent {
            match fw {
                Some(BootDomain::Efi { .. }) => {
                    // GRUB 菜单渲染到串口（terminal_output serial）——
                    // 显形即下移+回车选第二项（Full Self-Test）。
                    if find(all.as_slice(), b"Fast Desktop").is_some() {
                        menu_sent = true;
                        eprintln!("[iso] GRUB 菜单显形 → 串口下移+回车选 Full Self-Test 入口（M69 缺省翻案域）");
                        let _ = stdin.write_all(b"\x1b[B\r");
                        let _ = stdin.flush();
                    }
                }
                _ => {
                    // ISOLINUX boot: 提示符（boot.msg 文本显形即含）——
                    // 键入 lumina 全谱标签（type-ahead：首字节即取消 1s
                    // 菜单窗 TIMEOUT）。
                    if find(all.as_slice(), b"boot:").is_some() {
                        menu_sent = true;
                        eprintln!("[iso] boot: 提示符显形 → 串口键入 lumina 全谱自检入口（M69 缺省翻案域）");
                        let _ = stdin.write_all(b"lumina\r");
                        let _ = stdin.flush();
                    }
                }
            }
        }
        // M67 ISO 引导实测域判据：BOOTPERF（桌面常驻域抵达）+ BEAT×2
        // （GUI 活体心跳）即收——看门狗收旗 + 杀 QEMU + 跳出（desktop
        // 常驻域不退场，等满窗必超时；成功域到点即杀零孤儿）。
        if iso_mode {
            if bootperf_ms.is_none() && find(all.as_slice(), b"LUMINA-BOOTPERF").is_some() {
                bootperf_ms = Some(iso_t0.elapsed().as_millis());
                eprintln!(
                    "[iso] BOOTPERF 显形（{} ms）——桌面常驻域抵达（desktop 旗标车道贯通）",
                    iso_t0.elapsed().as_millis()
                );
            }
            let m = b"LUMINA-DESKTOP-BEAT";
            beats = if all.len() > m.len() {
                all.windows(m.len()).filter(|w| *w == m).count()
            } else {
                0
            };
            if bootperf_ms.is_some() && beats >= 2 {
                done.store(true, std::sync::atomic::Ordering::Relaxed);
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
        }
        if !sent && find(all.as_slice(), b"LUMINA-HOSTLINK-READY").is_some() {
            if stdin
                .write_all(TLV_REQ)
                .and_then(|_| stdin.flush())
                .is_err()
            {
                eprintln!("[FAIL] S8-smoke：TLV 请求写入失败");
            }
            sent = true;
        }
        if sent && !resp_checked {
            if let Some(pos) = find(all.as_slice(), b"LUMINA-TLV-RESP:") {
                let mut frame_start = pos + b"LUMINA-TLV-RESP:".len();
                // writeln! 的 CRLF 在原始帧之前
                if all.len() > frame_start + 2 && &all[frame_start..frame_start + 2] == b"\r\n" {
                    frame_start += 2;
                }
                let need = 4 + TLV_RESP_VALUE_LEN;
                if all.len() >= frame_start + need {
                    let f = &all[frame_start..frame_start + need];
                    let tag = u16::from_le_bytes([f[0], f[1]]);
                    let len = u16::from_le_bytes([f[2], f[3]]) as usize;
                    let value = &f[4..];
                    let expect = b"lumina-m5-ACK";
                    if tag == 0x8007 && len == TLV_RESP_VALUE_LEN && value == &expect[..] {
                        tlv_ok = true;
                    }
                    resp_checked = true;
                }
            }
        }
    }
    let _ = stdin;
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    let mut err_buf = Vec::new();
    let _ = stderr.read_to_end(&mut err_buf);
    if let Ok(mut f) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_file("S8-smoke"))
    {
        let _ = writeln!(
            f,
            "stderr ({} bytes): {}",
            err_buf.len(),
            String::from_utf8_lossy(&err_buf)
        );
        let _ = writeln!(f, "stdout bytes: {}", all.len());
    }

    let out = child.wait();
    let _ = watchdog.join();
    let code = match &out {
        Ok(st) => st.code().unwrap_or(-1),
        Err(_) => -1,
    };
    if let Ok(mut f) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_file("S8-smoke"))
    {
        let _ = writeln!(f, "qemu exit code: {code}（33 = 自检成功退出）");
        let _ = writeln!(f, "tlv roundtrip ok: {tlv_ok}");
    }
    // 无论成败先落盘串口日志（失败诊断的关键证据）
    let log_text = String::from_utf8_lossy(&all).into_owned();
    let _ = std::fs::write(
        format!("{}/logs/boot-smoke.log", build_root()),
        log_text.as_bytes(),
    );
    if iso_mode {
        // M67 ISO 引导实测域判读：串口全文落 iso-boottest-{tag}.log +
        // 性能/运行参数解析落 iso-bootperf-{tag}.log（相位宿主墙钟 +
        // 内核自报 BOOTPERF/RUNTIME 行 + 末 census 行对账）。
        let tag = match fw {
            Some(BootDomain::Efi { .. }) => "efi",
            _ => "bios",
        };
        let iso_text = String::from_utf8_lossy(&all).into_owned();
        let serial_path = format!("{}/logs/iso-boottest-{tag}.log", build_root());
        let _ = std::fs::write(&serial_path, iso_text.as_bytes());
        let perf_line = iso_text
            .lines()
            .find(|l| l.contains("LUMINA-BOOTPERF"))
            .unwrap_or("")
            .trim()
            .to_string();
        let runtime_line = iso_text
            .lines()
            .find(|l| l.contains("LUMINA-RUNTIME"))
            .unwrap_or("")
            .trim()
            .to_string();
        let census_line = iso_text
            .lines()
            .rev()
            .find(|l| l.contains("LUMINA-CENSUS"))
            .unwrap_or("")
            .trim()
            .to_string();
        let census_seen = iso_text.contains("LUMINA-CENSUS");
        let ok = bootperf_ms.is_some() && beats >= 2;
        let perf_path = format!("{}/logs/iso-bootperf-{tag}.log", build_root());
        let mut doc = format!(
            "=== ISO boot perf（域 {}）@ epoch-{} ===
",
            if tag == "efi" {
                "OVMF-UEFI"
            } else {
                "SeaBIOS-BIOS"
            },
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0)
        );
        doc.push_str(&format!(
            "iso={} qemu={}
",
            iso_boot.unwrap_or(""),
            qemu_bin()
        ));
        doc.push_str(&format!(
            "[phases] bootperf={}ms beats={beats}
",
            bootperf_ms
                .map(|v| v.to_string())
                .unwrap_or_else(|| "缺位".into())
        ));
        doc.push_str(&format!(
            "[boot]    {}
",
            if perf_line.is_empty() {
                "缺位（BOOTPERF 未显形）"
            } else {
                perf_line.as_str()
            }
        ));
        doc.push_str(&format!(
            "[runtime] {}
",
            if runtime_line.is_empty() {
                "缺位（RUNTIME 未显形）"
            } else {
                runtime_line.as_str()
            }
        ));
        doc.push_str(&format!(
            "[census]  {census_line}
"
        ));
        doc.push_str(&format!(
            "[verdict] {} boot-chain={} desktop-domain={} gui-live={}
",
            if ok { "PASS" } else { "FAIL" },
            census_seen,
            bootperf_ms.is_some(),
            beats >= 2
        ));
        doc.push_str(&format!(
            "[serial]  全文 {serial_path}（{} bytes）
",
            all.len()
        ));
        let _ = std::fs::write(&perf_path, doc);
        if ok {
            println!(
                "[iso] boot-test PASS：census 显形 → BOOTPERF {}ms → beat×{beats}（GUI 活体）——引导链贯通 + 桌面常驻域抵达",
                bootperf_ms.map(|v| v.to_string()).unwrap_or_else(|| "?".into())
            );
            println!("[iso] 性能/运行参数：{perf_path}");
            println!("[iso] 串口全文：{serial_path}");
        } else {
            eprintln!(
                "[FAIL] iso：boot-test 判据三阶未达（census={} bootperf={} beat×{beats}，QEMU exit={code}），串口全文 {serial_path}，性能参数 {perf_path}",
                if census_seen { "显形" } else { "缺位" },
                if bootperf_ms.is_some() { "显形" } else { "缺位" }
            );
        }
        return ok;
    }
    if code != 33 {
        eprintln!("[FAIL] S8-smoke：QEMU 退出码 {code} ≠ 33，内核未完成自检退出");
        // M59 三线批 DX 收口：失败串口全文转储（崩点定位零复跑——
        // 历史域 = 三轮手动复现翻账域；成功域零文件噪声）。
        let fail_log = format!("{}/logs/S8-serial-fail.log", build_root());
        let mut dump = all.clone();
        if !err_buf.is_empty() {
            dump.extend_from_slice(b"\n===== QEMU stderr =====\n");
            dump.extend_from_slice(&err_buf);
            eprintln!("[S8-smoke] QEMU stderr（{} B）已并入转储", err_buf.len());
        }
        if std::fs::write(&fail_log, &dump).is_ok() {
            eprintln!("[S8-smoke] 失败串口已转储：{fail_log}");
        }
        // M61-LOGATTR（随行笔133 DX）→ M65-ATTRDX（笔151）证据面收口：
        // 失败归因分级 + 逐轮证据归档单事实源抽出（attr 模块——分级
        // 核心/既录名单 18 员/serial-arc 逐轮归档与 `attribute` 离线
        // 复核子命令同谱消费——改一处两域同变；宿主测试矩阵随批入列
        // S4）。
        let text = String::from_utf8_lossy(&all);
        let (fails, boot_crash) = attr::scan_serial(&text);
        let grade_label = attr::grade(&fails, boot_crash);
        let arc_run = attr::write_arc(build_root(), grade_label, &fails, boot_crash);
        eprintln!(
            "[S8-smoke] 归因分级：{grade_label}（fails={}，逐轮归档 {arc_run}，索引 serial-arc.txt——证据面复核：cargo xtask attribute）",
            fails.len()
        );
        return false;
    }
    // 3) 串口日志断言：启动标记 + 十五项自检 + 用户态标记 + TLV 双向
    //    （M31-W1 起：Weave 自举装载证据行在环——机器可验）
    let selftest_marker = format!("LUMINA-SELFTEST-PASS {SELFTEST_EXPECTED}");
    let required: [&[u8]; 675] = [
        b"LUMINA-BOOT-OK",
        selftest_marker.as_bytes(),
        b"LUMINA-TLV-OK",
        b"USER-OK",
        b"user done: exit=42",
        b"LUMINA-WEAVE-BOOT",
        // M33-T1：busybox echo applet 串口取证（ELF 装载 → Linux syscall
        // 面 → musl 初始化全链活体；介质缺位时 S8 前置检查已 fail-visible）
        b"LUMINA-T82-OK",
        // M34-B2：applet 扩容活体（true/false/printf/wc -l 四 applet 分发
        // 路径 + exit 码语义对账；t83 相位汇总标记）
        b"LUMINA-T83-OK",
        // M35-BBb：sh 流水线活体（`|` 解析 → fork+pipe2+dup2+execve 两段
        // 串联——yes|head 真流管道 + exit 码对账；t85 相位汇总标记）
        b"LUMINA-T85-OK",
        // M36-BB3b：阻塞管道活体（缺省阻塞语义四相位——写醒读字节级
        // 回显 LUMINA-T87-WAKE + t87 相位汇总标记）
        b"LUMINA-T87-OK",
        b"LUMINA-T87-WAKE",
        // M37-A1b：多 Surface alpha 合成活体（SurfaceTable→Stack blend
        // 电气化——over 手算锚 VRAM 读回 + t88 相位汇总标记）
        b"LUMINA-T88-BLEND",
        b"LUMINA-T88-OK",
        // M37-N1：TCP 重传面活体（TSC 纳秒 RTO 臂电重发 + 乱序重组拼接
        // + 外部 RX 对接收口——t89 重传电证据行 + 相位汇总标记）
        b"LUMINA-T89-RETX",
        b"LUMINA-T89-OK",
        // M38-SP1：阻塞臂握手旗活体（M22-③ 空槽切换竞态专项——四风暴
        // 跨核 block/wake 交叉域压力 + 四锚断言；t90 取证行 + 相位汇总标记）
        b"LUMINA-T90-HANDOFF",
        b"LUMINA-T90-OK",
        // M38-TCP1：TCP 服务化批次活体（五面连接表驱动——双连接并行交付
        // + Karn 窄化 + 拥塞折叠回升 + 零窗探测电击发 + 窗缩放有效窗；
        // t91 取证行 + 相位汇总标记）
        b"LUMINA-T91-TCP",
        b"LUMINA-T91-OK",
        // M39-BBLS：busybox ls 深链活体（乱序目录制备 → ls -1 派生消费
        // → 排序输出串口取证——AAA/ZZZ 位置序断言随面板尾 + readlink
        // 双相位；t92 取证行 + 相位汇总标记）
        b"LUMINA-T92-LS",
        b"LUMINA-T92-OK",
        b"LUMINA-T92-AAA",
        b"LUMINA-T92-ZZZ",
        // M39-MU：多用户纵深活体（凭据四元真面 + setuid 根域收口 + 权限
        // 门禁覆盖表——busybox id 领域换装消费 uid=1000 串口取证；t93
        // 相位汇总标记）
        b"LUMINA-T93-MU",
        b"LUMINA-T93-OK",
        b"uid=1000",
        // M39-DPMS：DPMS 电气面活体（SR01 消隐位 + Misc Output 同步极性
        // 域写/读回 + blank/unblank 登记面电气挂接；t94 相位汇总标记）
        b"LUMINA-T94-DPMS",
        b"LUMINA-T94-OK",
        // M41-笔①：ash 启动链活体转正（栈 grow 缺陷族 × syscall entry
        // 致命域修复——CPL0 用户栈 push #PF 漏救域收口；ash -c 'exit 7'
        // 全量启动链活体收割；t95 相位汇总标记）
        b"LUMINA-T95-ASH",
        b"LUMINA-T95-OK",
        // M41-笔②：块层字节域取证矩阵活体（M17-① 标本清账——值域矩阵
        // 八组 × 同/跨调用 × 双文件交替哨兵 × 持久化对账；t98 标记）
        b"LUMINA-T98-M17",
        b"LUMINA-T98-OK",
        // M41-笔③：多用户纵深二批活体（saved-set 三态交换链 +
        // setgroups/getgroups 双面 + 补充组盘上门禁矩阵；t99 标记）
        b"LUMINA-T99-MU2",
        b"LUMINA-T99-OK",
        // M41-笔④：ash 交互面活体（busybox sh 无 -c 交互模式 + kbd 字节
        // 直注入 + 阻塞式 tty read 端到端；t100 标记）
        b"LUMINA-T100-ASH",
        b"LUMINA-T100-OK",
        // M42-阶段一 笔①：用户态 fb 驱动进程移交链活体（LFB 映射移交 +
        // SYS_DEV_PIO 端口裁量 + svc Owner 用户态承接；t101 标记）
        b"LUMINA-T101-FBDEV",
        b"LUMINA-T101-OK",
        // M42-阶段一 笔②：常驻 fbdev 服务活体（服务环/IPC 通道铸造挂接
        // + Owner 移交链 + 常驻服务映像 PAINT_RECT/越域拒绝/QUIT + VRAM
        // 双漆读回；t102 标记）
        b"LUMINA-T102-FBSVC",
        b"LUMINA-T102-OK",
        // M42-阶段二 笔③：unix socket 域 + Wayland wire 语义面活体
        //（socketpair/连接面/阻塞唤醒链/流短写 + prism::wayland 编组
        // 解析回环 + close 对象存续纪律；t103 标记）
        b"LUMINA-T103-UNIX",
        b"LUMINA-T103-OK",
        // M42-阶段三 笔④：合成器进程面活体（常驻 waycomp 合流电气面
        //——unix socket 域 ⇄ wire 壳 ⇄ SYS_FB_SURFACE + 阻塞 accept/
        // EOF 对端终结面 + cascade 仲裁策略承接 + VRAM 模式读回/回退
        // 对账；t104 标记）
        b"LUMINA-T104-COMP",
        b"LUMINA-T104-OK",
        // M42-次笔 域①：用户态 ELF 播种 lane 活体（ring3 编译进程承接
        //——真 ELF64 静态映像原生 ABI 播种 + 结构闸负例 + exit=77
        // 收割；t105 标记）
        b"LUMINA-T105-ELF",
        b"LUMINA-T105-R3",
        b"LUMINA-T105-OK",
        // M42-次笔 域②：桌面链 wl_shm/fd 传递活体（SYS_SHM 池域 +
        // SCM_RIGHTS 语义面 + waycomp 池承接 + 客户端像素 VRAM 断言 +
        // teardown 复原；t106 标记）
        b"LUMINA-T106-CLIENT",
        b"LUMINA-T106-SHM",
        b"LUMINA-T106-OK",
        // M42-本笔 域①：重排改写面活体（UPDATE 几何演进——policy_rewrite
        // 策略驱动几何演进 + DropLog 摘除传播 + 形状锁退役；t107 标记）
        b"LUMINA-T107-GEOM",
        b"LUMINA-T107-OK",
        // M42-本笔 域②：fbdev 驱动进程 ELF 化迁移活体（spawn_elf_seed_
        // wired 接线域 + resident × ELF lane 交叉 + pio 授权生命周期闭环
        // + 服务环回环；t108 标记）
        b"LUMINA-T108-ELFSVC",
        b"LUMINA-T108-OK",
        // M42-INPUT7 笔⑦：waycomp 主体迁移前置活体（native 编译进程链
        // + wl_seat/wl_keyboard 输入链 + 指针键盘事件语义面；t109 标记）
        b"LUMINA-T109-INPUT",
        b"LUMINA-T109-OK",
        // M42-WAYCOMP8 笔⑧：waycomp 主体 ELF 化迁移活体（常驻服务会话
        // 环/合流电气面 ring3 化——真常驻回环；t110 标记 + ELF boot 取证）
        b"LUMINA-WAYCOMPELF-BOOT",
        b"LUMINA-T110-WAYCOMPELF",
        // M42-WAYCOMP9 笔⑨：会话环全谱 wire 解析活体（客户端全谱
        // walk 裁决 + 畸形拒收探针——t110 域⑥ 标记）
        b"LUMINA-T110-WIRE",
        b"LUMINA-T110-OK",
        // M42-WAYCOMP10 笔⑩：boot 面切换换防证据行（WAYCOMP_SVC_ELF
        // boot 常驻——kmain spawn 换防落账，内核 waycomp 双轨锚保持）
        b"LUMINA-WAYCOMP-BOOT-ELF",
        // M42-WAYCOMP10 笔⑩：内核 ISR/抢占路径寄存器契约面标本活体
        //（callee-saved 六寄存器 canary 三相位侵蚀窗实测——揭雷①根因
        // 裁决面；t111 标记）
        b"LUMINA-T111-ISR",
        b"LUMINA-T111-OK",
        // M42-WAYCOMP11 笔⑪：卫生批次活体（argv 真消费 + shm 池回收
        // + 服务重启面——t112 标记）
        b"LUMINA-T112-ARGV",
        b"LUMINA-T112-SHM",
        b"LUMINA-T112-RESTART",
        b"LUMINA-T112-OK",
        // M42-WAYCOMP12 笔⑫：输入守护 + 阻塞等待双域活体（ring3 输入
        // 守护面〔v0 内核态注入域〕+ 阻塞输入等待面〔WaitWhat::CompIn
        // 扩域〕——t113 标记）
        b"LUMINA-T113-GUARD",
        b"LUMINA-T113-WAIT",
        b"LUMINA-T113-OK",
        // M42-WAYCOMP13 笔⑬：evdev 键码映射 + keymap 内容面活体（scancode
        // → evdev → wl +8 两级换算出域 + XKB keymap 内容池 fd 交付——
        // t114 标记）
        b"LUMINA-T114-EVDEV",
        b"LUMINA-T114-KEYMAP",
        b"LUMINA-T114-OK",
        // M42-WAYCOMP14 笔⑭：wl_pointer axis 族/frame 活体（axis_source
        // 前置 + axis 批 + axis_stop + 扫掠终结 frame——t115 标记）
        b"LUMINA-T115-AXIS",
        b"LUMINA-T115-FRAME",
        b"LUMINA-T115-OK",
        // M42-WAYCOMP15 笔⑮：wl_keyboard modifiers 语义活体（XKB 掩码
        // 语义核 + enter 快照随行 + 端到端出域——t116 标记）
        b"LUMINA-T116-SEM",
        b"LUMINA-T116-MODS",
        b"LUMINA-T116-OK",
        // M42-WAYCOMP16 笔⑯：输入队列多产者域活体（IN_MU 串行化窗 +
        // 三源并发 20 键零丢失——t117 标记）
        b"LUMINA-T117-MP",
        b"LUMINA-T117-MPS",
        b"LUMINA-T117-OK",
        // M42-WAYCOMP17 笔⑰：kbd→waycomp ISR 转接臂活体（内核语境旗
        // + try_lock 有界退避随批 + 双车道分域——t118 标记）
        b"LUMINA-T118-ISR",
        b"LUMINA-T118-BACKOFF",
        b"LUMINA-T118-OK",
        // M42-WAYCOMP18 笔⑱：display.sync/wl_callback 多注册表面活体
        //（done+delete_id 对 + 同 id 复用 + 多 registry 多公告——t119 标记）
        b"LUMINA-T119-SYNC",
        b"LUMINA-T119-REG",
        b"LUMINA-T119-OK",
        // M42-WAYCOMP19 笔⑲：毫秒时间源活体（now_ms 单调 + TSC 校准
        // 对账 + wire time 域毫秒对读——t120 标记）
        b"LUMINA-T120-MS",
        b"LUMINA-T120-WIRE",
        b"LUMINA-T120-OK",
        // M42-DMG20 笔⑳：damage 联合域 SYNC 矩形活体（改写域联合合成
        // + fb 联合域直驱——t121 标记）
        b"LUMINA-T121-UNION",
        b"LUMINA-T121-BATCH",
        b"LUMINA-T121-OK",
        // M42-DMGC21 笔㉑：commit 发布域批量化活体（同窗双 commit +
        // 三窗单批批尾单合成 + COMPOSES 随批——t122 标记）
        b"LUMINA-T122-BATCH",
        b"LUMINA-T122-MULTI",
        b"LUMINA-T122-OK",
        // M42-DMGC22 笔㉒：frame callback delete_id 复用面活体（done+delete_id
        // 对 + 同 id 重装复用——t123 标记）
        b"LUMINA-T123-FRAME",
        b"LUMINA-T123-REUSE",
        b"LUMINA-T123-OK",
        // M42-DMGI24 笔㉔：kbd→waycomp ISR 臂指针/轴域扩展活体（五臂
        // 七条投递 + 争用退避 + 域闸负例——t124 标记）
        b"LUMINA-T124-PTRISR",
        b"LUMINA-T124-BACKOFF",
        b"LUMINA-T124-OK",
        // M42-AUX25 笔㉕：PS/2 aux IRQ12 电气源接线活体（IMR 级联双位
        // + 包解码光标增量 + 边界钳制 + 溢出/杂码负例——t125 标记）
        b"LUMINA-T125-AUX",
        b"LUMINA-T125-NEG",
        b"LUMINA-T125-OK",
        // M42-RDTSC26 笔㉖：rdtsc lfence 序列化读活体（紧邻采样单调 +
        // 校准一致性 + 增量窗——t126 标记）
        b"LUMINA-T126-TSC",
        b"LUMINA-T126-OK",
        // M42-DMG27 笔㉗：联合域上限细化活体（近邻吸附降阶 + 预算外
        // 翻转继承——t127 标记）
        b"LUMINA-T127-NEAR",
        b"LUMINA-T127-FAR",
        b"LUMINA-T127-OK",
        // M42-DMG28 笔㉘：指针 16px 粗粒度域联动活体（跨格双标 + 同格
        // 零扰 + ISR 臂联动——t128 标记）
        b"LUMINA-T128-CELL",
        b"LUMINA-T128-ISR",
        b"LUMINA-T128-OK",
        // M42-SPRITE29 笔㉙：光标 sprite 渲染面活体（结构锚 + 热点对位
        // 联动 + 边缘钳制 + 三探针——t129 标记四件）
        b"LUMINA-T129-SPRITE",
        b"LUMINA-T129-MOVE",
        b"LUMINA-T129-BLEND",
        b"LUMINA-T129-OK",
        // M42-AUXR3 笔㉚：ring3 aux 驱动进程活体（boot face + 接管态
        // 仲裁 + 驱动光标对账——t130 标记四件）
        b"LUMINA-T130-AUXBOOT",
        b"LUMINA-T130-AUX",
        b"LUMINA-T130-ELF",
        b"LUMINA-T130-OK",
        // M42-PTRLINK 笔㉛：Enter/Leave 域联动活体（焦点切换取证计数
        // + 联动直标 marks 确定性——t131 标记三件）
        b"LUMINA-T131-ENTER",
        b"LUMINA-T131-LINK",
        b"LUMINA-T131-OK",
        // M42-WHEEL32 笔㉜：IntelliMouse 轮询命令链 + axis 电气源活
        // 体（击键链真端口 + ACK 预算窗 + dz 域——t132 标记五件）
        b"LUMINA-T132-ANCHOR",
        b"LUMINA-T132-KNOCK",
        b"LUMINA-T132-AXIS",
        b"LUMINA-T132-SIGN",
        b"LUMINA-T132-OK",
        // M42-CLICKF33 笔㉝：click-to-focus 焦点迁移联动面活体（纯针
        // 直迁 + 键盘迁移取证戳 + 幂等/release 闸——t133 标记五件）
        b"LUMINA-T133-BASE",
        b"LUMINA-T133-CLICK",
        b"LUMINA-T133-MIGRATE",
        b"LUMINA-T133-IDEMP",
        b"LUMINA-T133-OK",
        // M42-KBREP34 笔㉞：wl_keyboard.repeat_info 键重复公告面活体
        // （键盘派生域 keymap 后随行 + v0 关闭声明 + 域闸负例——t134
        // 标记四件）
        b"LUMINA-T134-ANCHOR",
        b"LUMINA-T134-REPEAT",
        b"LUMINA-T134-NEG",
        b"LUMINA-T134-OK",
        // M43-AV12036 笔㊱：wl_pointer.axis_value120 离散步进语义活体
        // （wheel 源 frame 域随行 + 流内序锚 + 零步进不随行域闸——t135
        // 标记四件）
        b"LUMINA-T135-ANCHOR",
        b"LUMINA-T135-V120",
        b"LUMINA-T135-SIGN",
        b"LUMINA-T135-OK",
        // M43-KBREP37 笔㊷：键重复生产域 + set_cursor 请求域活体
        // （repeat_info 真值公告 + 重复窗 + 双臂请求域——t136 标记四件）
        b"LUMINA-T136-REPEATINFO",
        b"LUMINA-T136-REPS",
        b"LUMINA-T136-SETCUR",
        b"LUMINA-T136-OK",
        // M43-PRIO38 笔电解：产者优先级域活体（boot 代执面 + 级序
        // 对账 + 越界 clamp 语义核——t137 标记四件）
        b"LUMINA-T137-ANCHOR",
        b"LUMINA-T137-BOOT",
        b"LUMINA-T137-SEMANTIC",
        b"LUMINA-T137-OK",
        // M43-TSC39 笔㊹：TSC deadline one-shot 定时器活体（特性锚 +
        // LVT 使能 + one-shot 交付——t138 标记四件）
        b"LUMINA-T138-FEATURE",
        b"LUMINA-T138-ENABLE",
        b"LUMINA-T138-ONESHOT",
        b"LUMINA-T138-OK",
        // M43-HWDW40 笔㊺：Explorer 型别链 + IMEX 族谱解码活体（ID
        // 0x04 双旗武装 + dw 横轮域 + dz nibble 域 + 按钮 4/5 沿——
        // t139 标记五件）
        b"LUMINA-T139-ANCHOR",
        b"LUMINA-T139-EXPLORER",
        b"LUMINA-T139-HWDW",
        b"LUMINA-T139-SIGN",
        b"LUMINA-T139-OK",
        // M43-CURSOR41 笔㊻：光标直迁域活体（窗亡重排域 stationary
        // 光标位 hit-test 直迁 + 创建期 v0 口径 + 幂等零扰——t140
        // 标记四件）
        b"LUMINA-T140-BASE",
        b"LUMINA-T140-RELINK",
        b"LUMINA-T140-IDEMP",
        b"LUMINA-T140-OK",
        // M44-MAP42 笔㊼：创建期/map 域直迁活体（首映射批 stationary
        // 光标位 hit-test 直迁零 motion 前提 + wire enter 出域取证 +
        // map 域幂等零扰 + 跨窗直迁/窗亡回迁分戳分域——t141 标记五件）
        b"LUMINA-T141-OPEN",
        b"LUMINA-T141-IDEMP",
        b"LUMINA-T141-CROSS",
        b"LUMINA-T141-BACK",
        b"LUMINA-T141-OK",
        // M44-AUXW43 笔㊽：boot wheel/explorer 接线切换（boot 取证行
        // fail-visible 双面入列 + t142 活体标记四件——boot 态族谱解码
        // 全谱 + v0 误读域退役对账）
        b"LUMINA-AUX-BOOT-EXPLORER armed=true id=0x04",
        b"LUMINA-T142-BOOT",
        b"LUMINA-T142-FAMILY",
        b"LUMINA-T142-V0",
        b"LUMINA-T142-OK",
        // M44-TSCRG44 笔㊾：真机窗口 TSC deadline 全谱对账（交付后解
        // 除武装 + one-shot 零增判据 + 再武装语义 + 解除武装域——
        // t143 标记四件）
        b"LUMINA-T143-FEATURE",
        b"LUMINA-T143-ONESHOT",
        b"LUMINA-T143-REARM",
        b"LUMINA-T143-OK",
        // M45-BIT245 笔㊿：真机窗口 bit24=1 CPUID 逐位对账（SDM 权威
        // 位义表 32 目 + 逐位判读语义核 + 探测面同源一致——t144 标记
        // 四件）
        b"LUMINA-T144-AUTH",
        b"LUMINA-T144-BITS",
        b"LUMINA-T144-JUDGE",
        b"LUMINA-T144-OK",
        // M45-MPMC46 笔51：MPMC 环替换 SpinLock 串行化（ostd MpmcRing
        // 无锁环 + waycomp 输入域零锁直推 + ISR 臂退避域退役——t145
        // 标记四件）
        b"LUMINA-T145-STRUCT",
        b"LUMINA-T145-MPMC",
        b"LUMINA-T145-ISR",
        b"LUMINA-T145-OK",
        // M45-RECON47 笔52：真机窗口 bit24=1 实测对账（ReconWindow 二态
        // 判定核三源一致 + RECON_SEGMENTS 四段全谱装载计划面 + 0x6E0
        // 路由复证——t146 标记四件）
        b"LUMINA-T146-WINDOW",
        b"LUMINA-T146-PLAN",
        b"LUMINA-T146-ROUTE",
        b"LUMINA-T146-OK",
        // M46-LDEXEC49 笔55：harbor 机械执行面 ld-lumina.so 交付批
        //（ET_DYN 结构判读 + 装载映射/分级缓冲 + GNU 哈希决议链 +
        // 重定位四类写面 + TLS Variant II 布点 + init/fini 互逆序 +
        // dlopen 族 + H-P03 四段打点——t147 标记六件）
        b"LUMINA-T147-MAP",
        b"LUMINA-T147-RELOC",
        b"LUMINA-T147-TLS",
        b"LUMINA-T147-INIT",
        b"LUMINA-T147-BUDGET",
        b"LUMINA-T147-OK",
        // M47-LDCONS53 笔60：装载计划消费面 + ld-lumina.so 本体交付批
        //（本体真件机械链 + exec_plan 消费动作序列 + ring3 消费活体
        // mmap/mprotect/call + 登记面——t148 标记四件 + 探针面二件）
        b"LUMINA-T148-SO",
        b"LUMINA-T148-LIVE",
        b"LUMINA-T148-REG",
        b"LUMINA-T148-OK",
        b"LUMINA-T148-PROBE",
        b"LUMINA-T148-ELEC",
        // M47-DLOPEN54 笔61：dlopen 真消费面（DT_NEEDED 装载序真消费链
        // + ring3 自装载链 mmap×4/mprotect×2/boot call/GOT 间呼/COPY
        // 读回 + 登记面四行——t149 标记四件 + 探针面二件）
        b"LUMINA-T149-CHAIN",
        b"LUMINA-T149-LIVE",
        b"LUMINA-T149-REG",
        b"LUMINA-T149-OK",
        b"LUMINA-T149-PROBE",
        b"LUMINA-T149-ELEC",
        // M40-CRYSTAL：盘上属主域活体（InodeRec v2 属主三域 + chown/
        // chmod 车道 + stat 真面 + 门禁回源 + 持久化对账；t96 标记）
        b"LUMINA-T96-OWN",
        b"LUMINA-T96-OK",
        // M40-CAT：cat applet 实证（制备载荷 + cat 派生消费——内容级
        // 断言标记〔载荷即标记〕+ sendfile 车道 + 负例；t97 标记）
        b"LUMINA-T97-CAT",
        b"LUMINA-T97-OK",
        // M50-MUSLRUN72 笔82：musl 动态全链真件 ring3 真执行（t161 五件）
        b"LUMINA-T161-DYN",
        b"LUMINA-T161-DYN-OK",
        b"LUMINA-T161-LIVE",
        b"LUMINA-T161-NEG",
        b"LUMINA-T161-OK",
        b"LUMINA-T162-EXEC",
        b"LUMINA-T162-LIVE",
        b"LUMINA-T162-NEG",
        b"LUMINA-T162-OK",
        b"LUMINA-T163-ANCHOR",
        b"LUMINA-T163-RENDER",
        b"LUMINA-T163-NEG",
        b"LUMINA-T163-OK",
        // M51-XDGPOP75 笔86：xdg_popup 尺寸交互族（t164 五件）
        b"LUMINA-T164-LOOP",
        b"LUMINA-T164-POPUP",
        b"LUMINA-T164-SIZE",
        b"LUMINA-T164-NEG",
        b"LUMINA-T164-OK",
        // M51-NIC76 笔87：真实 NIC 驱动 e1000（t165 四件）
        b"LUMINA-T165-BRINGUP",
        b"LUMINA-T165-LIVE",
        b"LUMINA-T165-NEG",
        b"LUMINA-T165-OK",
        // M52-E1KIRQ77 笔89：e1000 中断面（t166 四件）
        b"LUMINA-T166-IRQ",
        b"LUMINA-T166-LIVE",
        b"LUMINA-T166-NEG",
        b"LUMINA-T166-OK",
        // M52-POPCON78 笔90：popup 约束域收口（t167 五件）
        b"LUMINA-T167-LOOP",
        b"LUMINA-T167-REPOS",
        b"LUMINA-T167-NEST",
        b"LUMINA-T167-NEG",
        b"LUMINA-T167-OK",
        // M52-VULK79 笔91：GPU 加速车道（t168 四件）
        b"LUMINA-T168-CMD",
        b"LUMINA-T168-LIVE",
        b"LUMINA-T168-NEG",
        b"LUMINA-T168-OK",
        // M52-HWVULK80 笔92：硬件 Vulkan 队列（t169 四件）
        b"LUMINA-T169-QFAM",
        b"LUMINA-T169-ICD",
        b"LUMINA-T169-HW",
        b"LUMINA-T169-OK",
        // M52-PCIQLR81 笔93：真机 PCI level+low 口径复评面（t170 四件）
        b"LUMINA-T170-PROF",
        b"LUMINA-T170-READBACK",
        b"LUMINA-T170-NEG",
        b"LUMINA-T170-OK",
        // M53-E1KNET82 笔95：e1000↔pulse 接线（t171 五件）
        b"LUMINA-T171-CORE",
        b"LUMINA-T171-ICMP",
        b"LUMINA-T171-UDP",
        b"LUMINA-T171-TCP",
        b"LUMINA-T171-OK",
        // M53-XDGSTAT83 笔96：xdg_toplevel 状态族消费面（t172 四件）
        b"LUMINA-T172-CORE",
        b"LUMINA-T172-WIRE",
        b"LUMINA-T172-SESS",
        b"LUMINA-T172-OK",
        // M53-CONN84 笔97：e1k↔pulse ConnTable 连接表驱动纵深（五面承接 + TCP 全握手八拍）
        b"LUMINA-T173-TAP",
        b"LUMINA-T173-HS",
        b"LUMINA-T173-DATA",
        b"LUMINA-T173-TEARDOWN",
        b"LUMINA-T173-OK",
        // M53-XDGACT85 笔98：状态族 activated/tiled 枚举域扩展
        b"LUMINA-T174-CORE",
        b"LUMINA-T174-WIRE",
        b"LUMINA-T174-SESS",
        b"LUMINA-T174-OK",
        // M54 三笔（t175/t176/t177）十一件：串口行级锁 + AHCI 电气 +
        // HID 统一消费面——t124 收口域 + BAR5+DMA 电气域 + boot 报告
        // 翻译面统一域（细节注：required 面板同谱 longrun 面板）
        b"LUMINA-T175-RECORD",
        b"LUMINA-T175-TEAR",
        b"LUMINA-T175-OK",
        b"LUMINA-T176-SCAN",
        b"LUMINA-T176-LIVE",
        b"LUMINA-T176-NEG",
        b"LUMINA-T176-OK",
        b"LUMINA-T177-ANCHOR",
        b"LUMINA-T177-LIVE",
        b"LUMINA-T177-NEG",
        b"LUMINA-T177-OK",
        // M55 两笔（t178/t179）八件：xHCI bring-up 电气链 + EP1 真件
        // 字节流车道——USB 栈重建批挂账兑现域
        b"LUMINA-T178-SCAN",
        b"LUMINA-T178-LIVE",
        b"LUMINA-T178-NEG",
        b"LUMINA-T178-OK",
        b"LUMINA-T179-RECV",
        b"LUMINA-T179-LIVE",
        b"LUMINA-T179-NEG",
        b"LUMINA-T179-OK",
        // M56 笔105（t180）四件：DNS 解析面纵深——解析面单一事实源
        // 挂账兑现域
        b"LUMINA-T180-PKT",
        b"LUMINA-T180-LIVE",
        b"LUMINA-T180-NEG",
        b"LUMINA-T180-OK",
        // M57-AHCIRW 笔106（t181）五件：AHCI 读/写扇区真车道——WRITE/
        // READ DMA EXT 真件盘面 4 KiB 数据域回环
        b"LUMINA-T181-WRITE",
        b"LUMINA-T181-READ",
        b"LUMINA-T181-COMPARE",
        b"LUMINA-T181-NEG",
        b"LUMINA-T181-OK",
        // M58 开工批三笔（笔107/108/109）十四件：multi-PRDT 分段车道
        // + FLUSH CACHE EXT + xHCI 中断化
        b"LUMINA-T182-WRITE",
        b"LUMINA-T182-READ",
        b"LUMINA-T182-COMPARE",
        b"LUMINA-T182-NEG",
        b"LUMINA-T182-OK",
        b"LUMINA-T183-FLUSH",
        b"LUMINA-T183-VERIFY",
        b"LUMINA-T183-NEG",
        b"LUMINA-T183-OK",
        b"LUMINA-T184-ROUTE",
        b"LUMINA-T184-ARM",
        b"LUMINA-T184-IRQ",
        b"LUMINA-T184-NEG",
        b"LUMINA-T184-OK",
        b"LUMINA-T185-QUEUE",
        b"LUMINA-T185-DATA",
        b"LUMINA-T185-SDB",
        b"LUMINA-T185-NEG",
        b"LUMINA-T185-OK",
        b"LUMINA-T186-CHAIN",
        b"LUMINA-T186-DESC",
        b"LUMINA-T186-NEG",
        b"LUMINA-T186-OK",
        b"LUMINA-T187-HUB",
        b"LUMINA-T187-PORT",
        b"LUMINA-T187-KBD",
        b"LUMINA-T187-OK",
        // M59 续批三笔（笔113/114/115——t188 深队列/t189 跨环回绕/t190 多端口）
        b"LUMINA-T188-DEEPW",
        b"LUMINA-T188-DEEPR",
        b"LUMINA-T188-SDB8",
        b"LUMINA-T188-NEG",
        b"LUMINA-T188-OK",
        b"LUMINA-T189-FILL",
        b"LUMINA-T189-WRAP",
        b"LUMINA-T189-TDWRAP",
        b"LUMINA-T189-NEG",
        b"LUMINA-T189-OK",
        b"LUMINA-T190-SCAN",
        b"LUMINA-T190-CLEAR",
        b"LUMINA-T190-NEG",
        b"LUMINA-T190-OK",
        // M59 三线批三笔（笔116/117/118——t191 NCQ 错误恢复/t192 EP1
        // 环跨回绕/t193 hub 多层级联 tier3）
        b"LUMINA-T191-ERR",
        b"LUMINA-T191-SERR",
        b"LUMINA-T191-RECOV",
        b"LUMINA-T191-NEG",
        b"LUMINA-T191-OK",
        b"LUMINA-T192-FILL",
        b"LUMINA-T192-WRAP",
        b"LUMINA-T192-AFTER",
        b"LUMINA-T192-NEG",
        b"LUMINA-T192-OK",
        b"LUMINA-T193-CASCADE",
        b"LUMINA-T193-TIER3",
        b"LUMINA-T193-STS",
        b"LUMINA-T193-NEG",
        b"LUMINA-T193-OK",
        // M60 开工批三笔（笔119/120/121——t194/t195/t196 十五件）
        b"LUMINA-T194-CONC",
        b"LUMINA-T194-SCHED",
        b"LUMINA-T194-ISOL",
        b"LUMINA-T194-NEG",
        b"LUMINA-T194-OK",
        b"LUMINA-T195-ZEROWIN",
        b"LUMINA-T195-ARM",
        b"LUMINA-T195-PROBE",
        b"LUMINA-T195-WUP",
        b"LUMINA-T195-OK",
        b"LUMINA-T196-PASSIVE",
        b"LUMINA-T196-CLOSEWAIT",
        b"LUMINA-T196-LASTACK",
        b"LUMINA-T196-NEG",
        b"LUMINA-T196-OK",
        b"LUMINA-T197-TRIG",
        b"LUMINA-T197-RTX",
        b"LUMINA-T197-EXIT",
        b"LUMINA-T197-NEG",
        b"LUMINA-T197-OK",
        b"LUMINA-T198-GEN",
        b"LUMINA-T198-CONS",
        b"LUMINA-T198-HOLE",
        b"LUMINA-T198-NEG",
        b"LUMINA-T198-OK",
        b"LUMINA-T199-LSTN",
        b"LUMINA-T199-ECHO",
        b"LUMINA-T199-FIN",
        b"LUMINA-T199-NEG",
        b"LUMINA-T199-OK",
        b"LUMINA-T200-DUP",
        b"LUMINA-T200-INFL",
        b"LUMINA-T200-EXIT",
        b"LUMINA-T200-NEG",
        b"LUMINA-T200-OK",
        b"LUMINA-T201-APPLY",
        b"LUMINA-T201-GAP",
        b"LUMINA-T201-HOLE",
        b"LUMINA-T201-NEG",
        b"LUMINA-T201-OK",
        b"LUMINA-T202-BIG",
        b"LUMINA-T202-SEG",
        b"LUMINA-T202-NEG",
        b"LUMINA-T202-FIN",
        b"LUMINA-T202-OK",
        b"LUMINA-T203-ARM",
        b"LUMINA-T203-ZERO",
        b"LUMINA-T203-FIRE",
        b"LUMINA-T203-EXHAUST",
        b"LUMINA-T203-OK",
        b"LUMINA-T204-FEED",
        b"LUMINA-T204-GOLD",
        b"LUMINA-T204-NEG",
        b"LUMINA-T204-PIPE",
        b"LUMINA-T204-OK",
        b"LUMINA-T205-PI",
        b"LUMINA-T205-IDENT",
        b"LUMINA-T205-RW",
        b"LUMINA-T205-NEG",
        b"LUMINA-T205-OK",
        b"LUMINA-T206-PLAN",
        b"LUMINA-T206-GOLD",
        b"LUMINA-T206-CLIP",
        b"LUMINA-T206-NEG",
        b"LUMINA-T206-OK",
        // M62 开工批两笔（笔136/137）廿五件：幽灵 SYN 修复四件 + mouse
        // EP1 真件车道（required 面板）
        b"LUMINA-T207-INT",
        b"LUMINA-T207-EXT",
        b"LUMINA-T207-OTH",
        b"LUMINA-T207-STAMP",
        b"LUMINA-T207-OK",
        b"LUMINA-T208-AGE",
        b"LUMINA-T208-REAP",
        b"LUMINA-T208-KEEP",
        b"LUMINA-T208-NEG",
        b"LUMINA-T208-OK",
        b"LUMINA-T209-FILL",
        b"LUMINA-T209-SEM",
        b"LUMINA-T209-HOLD",
        b"LUMINA-T209-NEG",
        b"LUMINA-T209-OK",
        b"LUMINA-T210-ISN",
        b"LUMINA-T210-AUDIT",
        b"LUMINA-T210-KEY",
        b"LUMINA-T210-NEG",
        b"LUMINA-T210-OK",
        b"LUMINA-T211-ENUM",
        b"LUMINA-T211-EP1",
        b"LUMINA-T211-DECODE",
        b"LUMINA-T211-NEG",
        b"LUMINA-T211-OK",
        // M34-D1：驱动服务框架结构面 boot 注册证据（五驱动内核态占位）
        b"LUMINA-SVC-INIT",
        b"LUMINA-T212-RING",
        b"LUMINA-T212-RAISE",
        b"LUMINA-T212-FOLLOW",
        b"LUMINA-T212-NEG",
        b"LUMINA-T212-OK",
        b"LUMINA-T213-GOLD",
        b"LUMINA-T213-DESC",
        b"LUMINA-T213-LIVE",
        b"LUMINA-T213-NEG",
        b"LUMINA-T213-OK",
        b"LUMINA-T214-LEDGER",
        b"LUMINA-T214-DUMP",
        b"LUMINA-T214-SELF",
        b"LUMINA-T214-NEG",
        b"LUMINA-T214-OK",
        // M63 收尾批：笔141 绘制序消费接线 + 笔142 usage 精判（十标记）
        b"LUMINA-T215-REG",
        b"LUMINA-T215-RAISE",
        b"LUMINA-T215-NEG",
        b"LUMINA-T215-OK",
        b"LUMINA-T216-USE",
        b"LUMINA-T216-REAL",
        b"LUMINA-T216-LIVE",
        b"LUMINA-T216-NEG",
        b"LUMINA-T216-OK",
        // M64 开工批：笔144 堆叠序 API 客户端域 + 笔145 齐宽满额批 + 笔146 结构化日志（十三标记）
        b"LUMINA-T217-BIND",
        b"LUMINA-T217-RAISE",
        b"LUMINA-T217-LOWER",
        b"LUMINA-T217-ACT",
        b"LUMINA-T217-NEG",
        b"LUMINA-T217-OK",
        b"LUMINA-T218-BATCH",
        b"LUMINA-T218-NEG",
        b"LUMINA-T218-OK",
        b"LUMINA-T219-KLOG",
        b"LUMINA-T219-FILT",
        b"LUMINA-T219-WRAP",
        b"LUMINA-T219-OK",
        b"LUMINA-T220-ANN",
        b"LUMINA-T220-BIND",
        b"LUMINA-T220-STACK",
        b"LUMINA-T220-NEG",
        b"LUMINA-T220-OK",
        // M65 开工批（笔148 PMWIN t221 + 笔149 KLOGOUT t222）——boot 取证
        // 行 + 双车道标记十一件双面入列（S8 required 490→501）
        b"LUMINA-PMWIN-BOOT",
        b"LUMINA-T221-LANE",
        b"LUMINA-T221-GATE",
        b"LUMINA-T221-MATER",
        b"LUMINA-T221-NEG",
        b"LUMINA-T221-OK",
        b"LUMINA-T222-LINE",
        b"LUMINA-T222-CONS",
        b"LUMINA-T222-TSMS",
        b"LUMINA-T222-NEG",
        b"LUMINA-T222-OK",
        // M65-PXWIN 笔150 t223 五件（像素级渲染接线——窗格/标题带/边框）
        b"LUMINA-T223-PLAN",
        b"LUMINA-T223-PAINT",
        b"LUMINA-T223-WIRE",
        b"LUMINA-T223-NEG",
        b"LUMINA-T223-OK",
        // M74 开工批两笔（笔148′ USBPTR t224 六件 + 笔152 STREAM t225
        // 五件——十一标记双面入列：S8 required 506→517）
        b"LUMINA-T224-ENUM",
        b"LUMINA-T224-DESC",
        b"LUMINA-T224-EP1",
        b"LUMINA-T224-DECODE",
        b"LUMINA-T224-NEG",
        b"LUMINA-T224-OK",
        b"LUMINA-T225-PALETTE",
        b"LUMINA-T225-SPRING",
        b"LUMINA-T225-ICON",
        b"LUMINA-T225-SEMANTIC",
        b"LUMINA-T225-OK",
        // M75 三车道批两笔（笔153 DESKCON t226 五件 + 笔154 FACEPERF
        // t227 四件——九标记双面入列：S8 required 517→526）
        b"LUMINA-T226-EDIT",
        b"LUMINA-T226-DISP",
        b"LUMINA-T226-RING",
        b"LUMINA-T226-NEG",
        b"LUMINA-T226-OK",
        b"LUMINA-T227-PLAN",
        b"LUMINA-T227-EQUIV",
        b"LUMINA-T227-NEG",
        b"LUMINA-T227-OK",
        // M76 六合一批三笔（笔155 DEPTH t228 五件 + 笔156 DESKFS t229
        // 五件 + 笔157 DESKED t230 五件——十五标记双面入列：S8 required
        // 526→541；M77 +10 → 551；M78 +10 → 561）
        b"LUMINA-T228-HIST",
        b"LUMINA-T228-COMP",
        b"LUMINA-T228-SPEC",
        b"LUMINA-T228-NEG",
        b"LUMINA-T228-OK",
        b"LUMINA-T229-MOUNT",
        b"LUMINA-T229-WALK",
        b"LUMINA-T229-OPS",
        b"LUMINA-T229-PERSIST",
        b"LUMINA-T229-OK",
        b"LUMINA-T230-EDIT",
        b"LUMINA-T230-LANE",
        b"LUMINA-T230-PERSIST",
        b"LUMINA-T230-NEG",
        b"LUMINA-T230-OK",
        // M77 双车道批两笔（笔158 DESKEDV1 t231 五件 + 笔159 FILEMANV1
        // t232 五件——十标记双面入列：S8 required 541→551）
        b"LUMINA-T231-SCROLL",
        b"LUMINA-T231-INC",
        b"LUMINA-T231-PERSIST",
        b"LUMINA-T231-NEG",
        b"LUMINA-T231-OK",
        b"LUMINA-T232-SCROLL",
        b"LUMINA-T232-REN",
        b"LUMINA-T232-PERSIST",
        b"LUMINA-T232-NEG",
        b"LUMINA-T232-OK",
        // M78 双车道批两笔（笔160 DESKEDV2 t233 五件 + 笔161 FILEMANV2
        // t234 五件——十标记双面入列：S8 required 551→561）
        b"LUMINA-T233-FIND",
        b"LUMINA-T233-CLIP",
        b"LUMINA-T233-PERSIST",
        b"LUMINA-T233-NEG",
        b"LUMINA-T233-OK",
        b"LUMINA-T234-OPS",
        b"LUMINA-T234-GUI",
        b"LUMINA-T234-PERSIST",
        b"LUMINA-T234-NEG",
        b"LUMINA-T234-OK",
        // M79 双车道批两笔（笔162 DESKEDV3 t235 五件 + 笔163 FILEMANV3
        // t236 五件——十标记双面入列：S8 required 561→571）
        b"LUMINA-T235-REPL",
        b"LUMINA-T235-REPLALL",
        b"LUMINA-T235-SEL",
        b"LUMINA-T235-NEG",
        b"LUMINA-T235-OK",
        b"LUMINA-T236-TREE",
        b"LUMINA-T236-SPEC",
        b"LUMINA-T236-GUI",
        b"LUMINA-T236-NEG",
        b"LUMINA-T236-OK",
        // M80 双车道批两笔（笔164 DESKEDV4 t237 五件 + 笔165 FILEMANV4
        // t238 五件——十标记双面入列：S8 required 571→581）
        b"LUMINA-T237-UNDO",
        b"LUMINA-T237-CCLIP",
        b"LUMINA-T237-GUTTER",
        b"LUMINA-T237-NEG",
        b"LUMINA-T237-OK",
        b"LUMINA-T238-RANGE",
        b"LUMINA-T238-MVSPEC",
        b"LUMINA-T238-DRAG",
        b"LUMINA-T238-NEG",
        b"LUMINA-T238-OK",
        b"LUMINA-T239-PROBE",
        b"LUMINA-T239-GATE",
        b"LUMINA-T239-RAM",
        b"LUMINA-T239-SRC",
        b"LUMINA-T239-NEG",
        b"LUMINA-T239-OK",
        b"LUMINA-T240-CORE",
        b"LUMINA-T240-LIVE",
        b"LUMINA-T240-CMD",
        b"LUMINA-T240-EVID",
        b"LUMINA-T240-NEG",
        b"LUMINA-T240-OK",
        b"LUMINA-T241-REDO",
        b"LUMINA-T241-CLEAR",
        b"LUMINA-T241-GOTOL",
        b"LUMINA-T241-NEG",
        b"LUMINA-T241-OK",
        b"LUMINA-T242-DIRMV",
        b"LUMINA-T242-OVRASK",
        b"LUMINA-T242-OVRDIR",
        b"LUMINA-T242-NEG",
        b"LUMINA-T242-OK",
        b"LUMINA-T243-PIPE",
        b"LUMINA-T243-BATCH",
        b"LUMINA-T243-WIRE",
        b"LUMINA-T243-NEG",
        b"LUMINA-T243-OK",
        b"LUMINA-T244-MAGNIFY",
        b"LUMINA-T244-SPRING",
        b"LUMINA-T244-WINANIM",
        b"LUMINA-T244-NEG",
        b"LUMINA-T244-OK",
        // M82-VGPU 笔1：t245 virtio-gpu 硬件加速通道（PROBE/VQ/2D/NEG
        // + OK 五标记——双域判读：硬件域全绿/TCG 域 absent 退让谱）。
        b"LUMINA-T245-PROBE",
        b"LUMINA-T245-VQ",
        b"LUMINA-T245-2D",
        b"LUMINA-T245-NEG",
        b"LUMINA-T245-OK",
        // M82-NETD 笔2：t246 网络纵深批（SOCK/CMD/NEG + OK 四标记
        // ——INET 五原语 + netstat/host/wget 三命令面）。
        b"LUMINA-T246-SOCK",
        b"LUMINA-T246-CMD",
        b"LUMINA-T246-NEG",
        b"LUMINA-T246-OK",
        // M82-SETTASK 笔3：t247 设置面板 + 任务管理器（WALL/RES/PROC/
        // NEG + OK 五标记——壁纸/分辨率 + 任务表快照）。
        b"LUMINA-T247-WALL",
        b"LUMINA-T247-RES",
        b"LUMINA-T247-PROC",
        b"LUMINA-T247-NEG",
        b"LUMINA-T247-OK",
        // M82-DESKHL 笔4：t248 编辑器 v6 语法高亮底纹（TOK/BAND/
        // LANE/NEG + OK 五标记——四词类词法 + 底纹带渲染 + Ctrl+L 开关）。
        b"LUMINA-T248-TOK",
        b"LUMINA-T248-BAND",
        b"LUMINA-T248-LANE",
        b"LUMINA-T248-NEG",
        b"LUMINA-T248-OK",
        // M82-DESKPANE 笔5：t249 文件管理器 v6（PANE/PROP/DROPX/NEG +
        // OK 五标记——双窗格 + 属性面板 + 跨窗格拖放）。
        b"LUMINA-T249-PANE",
        b"LUMINA-T249-PROP",
        b"LUMINA-T249-DROPX",
        b"LUMINA-T249-NEG",
        b"LUMINA-T249-OK",
        // M82-HWFIX 硬件批 a：t250 内存容量探测 + ACPI S5 关机谱
        // （MEM/SHTDWN/NEG + OK 四标记）。
        b"LUMINA-T250-MEM",
        b"LUMINA-T250-SHTDWN",
        b"LUMINA-T250-NEG",
        b"LUMINA-T250-OK",
        // M82-HWFIX 硬件批 b：t251 xHCI HID 通用链走查 + 报告描述符
        // 解析（WALK/LAYOUT/DECODE/NEG + OK 五标记）。
        b"LUMINA-T251-WALK",
        b"LUMINA-T251-LAYOUT",
        b"LUMINA-T251-DECODE",
        b"LUMINA-T251-NEG",
        b"LUMINA-T251-OK",
        // M82-HWFIX 硬件批 c：t252 RTL8152 USB 网卡识别域（DISC/OCP/
        // MAC/NEG + OK 五标记——承用户令「rtl8152 USB 网卡不识别」）。
        b"LUMINA-T252-DISC",
        b"LUMINA-T252-OCP",
        b"LUMINA-T252-MAC",
        b"LUMINA-T252-NEG",
        b"LUMINA-T252-OK",
        // M82-HWFIX 硬件批 d：t253 浏览器第七窗（URL/RENDER/FETCH/NEG
        // + OK 五标记——t252 RTL8152 批已落）。
        b"LUMINA-T253-URL",
        b"LUMINA-T253-RENDER",
        b"LUMINA-T253-FETCH",
        b"LUMINA-T253-NEG",
        b"LUMINA-T253-OK",
        // M83-RTL8152DP 笔1：t254 RTL8152 数据面（AGG/INIT/ROUTE/NEG +
        // OK 五标记——承用户令「rx 聚合与 pulse 接线——浏览器访问网址」）。
        b"LUMINA-T254-AGG",
        b"LUMINA-T254-INIT",
        b"LUMINA-T254-ROUTE",
        b"LUMINA-T254-NEG",
        b"LUMINA-T254-OK",
        // M83-RTL8152DP 笔2：t255 RTL8152 模拟域 e2e（SIM/WIRE/BROWSER/
        // RESTORE + OK 五标记——承用户令「模拟——浏览器访问网址」）。
        b"LUMINA-T255-SIM",
        b"LUMINA-T255-WIRE",
        b"LUMINA-T255-BROWSER",
        b"LUMINA-T255-RESTORE",
        b"LUMINA-T255-OK",
        // M83-RTL8152DP 笔3：t256 PHY 自协商 + TX 多包聚合 + EP3 链路
        // （PHY/TXAGG/LINK/NEG + OK 五标记）。
        b"LUMINA-T256-PHY",
        b"LUMINA-T256-TXAGG",
        b"LUMINA-T256-LINK",
        b"LUMINA-T256-NEG",
        b"LUMINA-T256-OK",
        // M83-RTL8152DP 笔4：t257 完整 PHY 补丁表 + EP3 中断驱动化
        // （PHYT/INTR/NEG + OK 四标记）。
        b"LUMINA-T257-PHYT",
        b"LUMINA-T257-INTR",
        b"LUMINA-T257-NEG",
        b"LUMINA-T257-OK",
    ];
    let mut ok = tlv_ok;
    for marker in required {
        if find(all.as_slice(), marker).is_none() {
            eprintln!(
                "[FAIL] S8-smoke：串口日志缺少标记 {}",
                String::from_utf8_lossy(marker)
            );
            ok = false;
        }
    }
    // t92 排序取证：ls 输出字典序断言（制备反相 ZZZ 首建 vs 输出 AAA
    // 首行——pos(AAA) < pos(ZZZ)；缺席由 required 面报，此处只判序）
    if let (Some(pa), Some(pz)) = (
        find(all.as_slice(), b"LUMINA-T92-AAA"),
        find(all.as_slice(), b"LUMINA-T92-ZZZ"),
    ) {
        if pa >= pz {
            eprintln!("[FAIL] S8-smoke：t92 排序取证失序（pos(AAA)={pa} >= pos(ZZZ)={pz}）");
            ok = false;
        }
    }
    // TLV 应答帧若未验证成功也要显式失败
    if !resp_checked {
        eprintln!("[FAIL] S8-smoke：未收到 TLV 应答帧");
        ok = false;
    }
    ok
}

/// 子切片查找（memmem 的最小实现，std 无内置）。
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

// ================= M33-R1：S10-longrun 长稳双面板（可选阶段，不在 ci 门禁） =================
//
// Panel A：busybox boot-cycle 循环——每拍 = S8 同款全口径引导（自检
//   82/82 + TLV 往返 + t82 busybox echo 活体 + 退出码 33），时长/最小
//   拍数双闸，逐拍心跳落 S10-longrun-a.log。
// Panel B：1080p@60 显示 tick——kernel `longrun` 特性映像（自检通过后
//   非退出路径），就绪标记后预算窗心跳采集，到时强杀按判定面成像。
// 正式 24h/72h 门禁记录待真机窗口挂账（M33-R1 口径登记——风险登记册
// 既定裁决：TCG 回归基线制，环境 B 级实测标记「待真机窗口」）。

/// Panel A 默认时长（秒）：24h = 86 400。LUMINA_LONGRUN_A_SECS 可覆写。
const LONGRUN_A_SECS: u64 = 86_400;
/// Panel B 默认预算（秒）：72h = 259 200，自 LUMINA-LONGRUN-B-ON 就绪
/// 标记起算（引导期不占预算）。LUMINA_LONGRUN_B_SECS 可覆写。
const LONGRUN_B_SECS: u64 = 259_200;
/// Panel A 最小拍数（正式口径 1；短窗实证 2——确定性双拍分钟级采样）。
const LONGRUN_A_CYCLES_MIN: u64 = 1;
/// 短窗实证 Panel A 最小拍数。
const LONGRUN_SHORT_A_CYCLES_MIN: u64 = 2;
/// 短窗实证 Panel B 预算（秒）。
const LONGRUN_SHORT_B_SECS: u64 = 30;
/// 单拍/引导期看门狗（M82 校准 150→360 s：TCG 沙箱域自检实测 300 s+
/// 〔BOOTPROF 301 s 实录——沙箱回收后 QEMU 时序漂移域，与残窗池同源〕
/// ；150 s 为快宿主时代口径——沙箱域第 1 拍恒被杀实录〔fail 转储止于
/// t237 + 退出码 -1〕）。
const LONGRUN_BOOT_WATCHDOG_SECS: u64 = 360;
/// 长稳特性内核裸映像（Panel B 专用 objcopy 产物——与 S8 门禁标准映像
/// 分离，零触碰；M65 续批通用化收口——build_root() 派生）。
fn kernel_longrun_bin() -> String {
    format!(
        "{}/target/x86_64-unknown-none/release/lumina-kernel-longrun.bin",
        build_root()
    )
}

/// 长稳环境整数读取（缺省/空 = 默认口径；非法值 fail-visible 文案回传）。
fn longrun_env_u64(name: &str, default: u64) -> Result<u64, String> {
    match std::env::var(name) {
        Err(_) => Ok(default),
        Ok(v) if v.is_empty() => Ok(default),
        Ok(v) => v
            .parse::<u64>()
            .map_err(|_| format!("{name}={v} 非法（须为非负整数）")),
    }
}

/// 长稳 QEMU 公共参数面（S8 同款：multiboot1 + 双盘 + 256M + 双核 +
/// virtio-net + isa-debug-exit；pcap/int 取证门控不进长稳面——长稳证据
/// 口径纯净，环境变量零依赖）。
fn longrun_qemu_args(kernel_bin: &str) -> Vec<String> {
    let swap_drive = format!("file={},format=raw,if=ide,index=2,media=disk", swap_img());
    let disk_drive = format!("file={},format=raw,if=ide,index=1,media=disk", disk_img());
    // M54-AHCIE95 笔100：AHCI 电气域真车道设备（ich9-ahci HBA + 试验盘
    // 挂总线 0 口——t176 IDENTIFY 0xEC 击发域；参数面增量，既有 IDE
    // 双盘零扰）。
    ensure_sata_img();
    ensure_sata2_img();
    let sata_drive = format!(
        "file={},format=raw,if=none,id=drvsata,media=disk",
        sata_img()
    );
    let sata_dev = "ide-hd,drive=drvsata,bus=ahci0.0,cyls=8192,heads=1,secs=1";
    // M61-AHCI2P（笔131）：第二盘挂 AHCI 端口 1（双盘并行车道域——
    // 加法不扰既有车道：2/3/4/5 口仍空，t176/t190 空口金值守恒）。
    let sata2_drive = format!(
        "file={},format=raw,if=none,id=drvsata2,media=disk",
        sata2_img()
    );
    let sata2_dev = "ide-hd,drive=drvsata2,bus=ahci0.1,cyls=8192,heads=1,secs=1";
    let initrd = initrd_media();
    let seabios = qemu_bios_seabios();
    let qbios = qemu_bios_data();
    vec![
        "-L",
        seabios.as_str(),
        "-L",
        qbios.as_str(),
        "-kernel",
        kernel_bin,
        "-initrd",
        initrd.as_str(),
        "-drive",
        disk_drive.as_str(),
        "-drive",
        swap_drive.as_str(),
        "-device",
        "ich9-ahci,id=ahci0",
        "-drive",
        sata_drive.as_str(),
        "-device",
        sata_dev,
        // M61-AHCI2P：第二盘（AHCI 端口 1——加法不扰既有车道）。
        "-drive",
        &sata2_drive,
        "-device",
        sata2_dev,
        "-m",
        "256M",
        "-cpu",
        "qemu64,+tsc-deadline", // M43-TSC39 笔㊹：TSC-Deadline 特性位（CPUID.01H:ECX bit24）
        "-smp",
        "2",
        "-display",
        "none",
        "-no-reboot",
        "-serial",
        "stdio",
        "-device",
        "isa-debug-exit,iobase=0xf4,iosize=0x04",
        "-device",
        "virtio-net-pci,netdev=n0,disable-legacy=on",
        "-netdev",
        "user,id=n0",
        // M51-NIC76 笔87：e1000 真硬件件随行（t165 同参面——S8 同谱）
        "-device",
        "e1000,netdev=n1,mac=52:54:00:ab:cd:e1",
        "-netdev",
        "user,id=n1",
        // M82-VGPU 笔1：virtio-gpu 硬件加速通道随行（t245 同参面——
        // S8 同谱；长稳域 markers 面含 T245 五标记）。
        "-device",
        "virtio-gpu-pci,xres=1920,yres=1080,disable-legacy=on",
        // M55-XHCIRE97 笔102：xHCI 真车道设备随行（S8 同参面）+ QMP
        // socket（注入臂同谱）。
        "-device",
        "nec-usb-xhci,id=xhci0",
        // M59 三线批 → M74 同谱收口：longrun 拓扑对齐 S8 级联面
        //（kbd@1.1 + hub1@1.2 + hub2@1.2.1〔kbd2 撤域——第二 usb-kbd
        // 在场即 t179/t184 EP1 字节流受损，S8 撤域实录同谱〕+ 根口 2
        // usb-mouse + 根口 3 usb-tablet——t187-t193 级联 + t211/t224
        // 指针真件标记面依赖拓扑域；M74 翻账：缺 usb-mouse/usb-tablet
        // 即 SELFTEST-PASS 恒缺，longrun A 拍自 M62 起不可达的拓扑
        // 漂移收口）。
        "-device",
        "usb-hub,id=hub0",
        "-device",
        "usb-kbd,port=1.1",
        "-device",
        "usb-hub,id=hub1,port=1.2",
        "-device",
        "usb-hub,id=hub2,port=1.2.1",
        "-device",
        "usb-mouse,id=mouse0,port=2",
        "-device",
        "usb-tablet,id=tablet0,port=3",
        "-qmp",
        "unix:/tmp/lumina-qmp.sock,server,nowait",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

/// 长稳看门狗（S8 同款机制）：到时 kill -9（步进睡眠，done 置位提前
/// 收工）。
fn longrun_watchdog(
    pid: u32,
    secs: u64,
    done: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        for _ in 0..secs {
            if done.load(std::sync::atomic::Ordering::Relaxed) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        let _ = Command::new("kill").args(["-9", &pid.to_string()]).output();
    })
}

/// TLV 应答帧校验（S8 同款协议：tag 0x8007 + len 13 + value
/// lumina-m5-ACK）。返回 (resp_checked, tlv_ok) 两态；应答帧未到全时
/// 调用方逐读迭代重查（帧完整即收口，语义与 S8 流式判定一致）。
fn longrun_tlv_check(all: &[u8]) -> (bool, bool) {
    let Some(pos) = find(all, b"LUMINA-TLV-RESP:") else {
        return (false, false);
    };
    let mut frame_start = pos + b"LUMINA-TLV-RESP:".len();
    if all.len() > frame_start + 2 && &all[frame_start..frame_start + 2] == b"\r\n" {
        frame_start += 2;
    }
    let need = 4 + TLV_RESP_VALUE_LEN;
    if all.len() < frame_start + need {
        return (false, false);
    }
    let f = &all[frame_start..frame_start + need];
    let tag = u16::from_le_bytes([f[0], f[1]]);
    let len = u16::from_le_bytes([f[2], f[3]]) as usize;
    let value = &f[4..];
    (
        true,
        tag == 0x8007 && len == TLV_RESP_VALUE_LEN && value == &b"lumina-m5-ACK"[..],
    )
}

/// 引导链标记面断言（S8 required 七标记 + TLV 往返——Panel A/B 共用；
/// 返回失败清单，空 = 全过）。
fn longrun_boot_fails(serial: &[u8], tlv_ok: bool, resp_checked: bool) -> Vec<String> {
    let mut fails = Vec::new();
    let selftest_marker = format!("LUMINA-SELFTEST-PASS {SELFTEST_EXPECTED}");
    let markers: [&[u8]; 683] = [
        b"LUMINA-BOOT-OK",
        selftest_marker.as_bytes(),
        b"LUMINA-TLV-OK",
        b"USER-OK",
        b"user done: exit=42",
        b"LUMINA-WEAVE-BOOT",
        b"LUMINA-T82-OK",
        b"LUMINA-T83-OK",
        b"LUMINA-T85-OK",
        b"LUMINA-T87-OK",
        b"LUMINA-T87-WAKE",
        b"LUMINA-T88-BLEND",
        b"LUMINA-T88-OK",
        b"LUMINA-T89-RETX",
        b"LUMINA-T89-OK",
        b"LUMINA-T90-HANDOFF",
        b"LUMINA-T90-OK",
        b"LUMINA-T91-TCP",
        b"LUMINA-T91-OK",
        b"LUMINA-T92-LS",
        b"LUMINA-T92-OK",
        b"LUMINA-T92-AAA",
        b"LUMINA-T92-ZZZ",
        b"LUMINA-T93-MU",
        b"LUMINA-T93-OK",
        b"uid=1000",
        b"LUMINA-T94-DPMS",
        b"LUMINA-T94-OK",
        b"LUMINA-T95-ASH",
        b"LUMINA-T95-OK",
        b"LUMINA-T96-OWN",
        b"LUMINA-T96-OK",
        b"LUMINA-T98-M17",
        b"LUMINA-T98-OK",
        b"LUMINA-T99-MU2",
        b"LUMINA-T99-OK",
        b"LUMINA-T100-ASH",
        b"LUMINA-T100-OK",
        // M42-阶段一 笔①：用户态 fb 驱动进程移交链活体（LFB 映射移交 +
        // SYS_DEV_PIO 端口裁量 + svc Owner 用户态承接；t101 标记）
        b"LUMINA-T101-FBDEV",
        b"LUMINA-T101-OK",
        // M42-阶段一 笔②：常驻 fbdev 服务活体（服务环/IPC 通道铸造挂接
        // + Owner 移交链 + 常驻服务映像 PAINT_RECT/越域拒绝/QUIT + VRAM
        // 双漆读回；t102 标记）
        b"LUMINA-T102-FBSVC",
        b"LUMINA-T102-OK",
        // M42-阶段二 笔③：unix socket 域 + Wayland wire 语义面活体
        //（socketpair/连接面/阻塞唤醒链/流短写 + prism::wayland 编组
        // 解析回环 + close 对象存续纪律；t103 标记）
        b"LUMINA-T103-UNIX",
        b"LUMINA-T103-OK",
        // M42-阶段三 笔④：合成器进程面活体（常驻 waycomp 合流电气面
        //——unix socket 域 ⇄ wire 壳 ⇄ SYS_FB_SURFACE + 阻塞 accept/
        // EOF 对端终结面 + cascade 仲裁策略承接 + VRAM 模式读回/回退
        // 对账；t104 标记）
        b"LUMINA-T104-COMP",
        b"LUMINA-T104-OK",
        // M42-次笔 域①②：ELF 播种 lane + 桌面链 wl_shm/fd 传递活体
        //（t105/t106 标记）
        b"LUMINA-T105-ELF",
        b"LUMINA-T105-R3",
        b"LUMINA-T105-OK",
        b"LUMINA-T106-CLIENT",
        b"LUMINA-T106-SHM",
        b"LUMINA-T106-OK",
        // M42-本笔：重排改写面 + fbdev ELF 化迁移活体（t107/t108 标记）
        b"LUMINA-T107-GEOM",
        b"LUMINA-T107-OK",
        b"LUMINA-T108-ELFSVC",
        b"LUMINA-T108-OK",
        // M42-INPUT7 笔⑦：waycomp 主体迁移前置活体（native 编译进程链
        // + wl_seat/wl_keyboard 输入链 + 指针键盘事件语义面；t109 标记）
        b"LUMINA-T109-INPUT",
        b"LUMINA-T109-OK",
        // M42-WAYCOMP8 笔⑧：waycomp 主体 ELF 化迁移活体（常驻服务会话
        // 环/合流电气面 ring3 化——真常驻回环；t110 标记 + ELF boot 取证）
        b"LUMINA-WAYCOMPELF-BOOT",
        b"LUMINA-T110-WAYCOMPELF",
        // M42-WAYCOMP9 笔⑨：会话环全谱 wire 解析活体（客户端全谱
        // walk 裁决 + 畸形拒收探针——t110 域⑥ 标记）
        b"LUMINA-T110-WIRE",
        b"LUMINA-T110-OK",
        // M42-WAYCOMP10 笔⑩：boot 换防证据行 + 契约面标本活体（t111）
        b"LUMINA-WAYCOMP-BOOT-ELF",
        b"LUMINA-T111-ISR",
        b"LUMINA-T111-OK",
        // M42-WAYCOMP11 笔⑪：卫生批次活体（t112）
        b"LUMINA-T112-ARGV",
        b"LUMINA-T112-SHM",
        b"LUMINA-T112-RESTART",
        b"LUMINA-T112-OK",
        // M42-WAYCOMP12 笔⑫：输入守护 + 阻塞等待双域活体（t113）
        b"LUMINA-T113-GUARD",
        b"LUMINA-T113-WAIT",
        b"LUMINA-T113-OK",
        // M42-WAYCOMP13 笔⑬：evdev 键码映射 + keymap 内容面活体（t114）
        b"LUMINA-T114-EVDEV",
        b"LUMINA-T114-KEYMAP",
        b"LUMINA-T114-OK",
        // M42-WAYCOMP14 笔⑭：wl_pointer axis 族/frame 活体（t115）
        b"LUMINA-T115-AXIS",
        b"LUMINA-T115-FRAME",
        b"LUMINA-T115-OK",
        // M42-WAYCOMP15 笔⑮：wl_keyboard modifiers 语义活体（t116）
        b"LUMINA-T116-SEM",
        b"LUMINA-T116-MODS",
        b"LUMINA-T116-OK",
        // M42-WAYCOMP16 笔⑯：输入队列多产者域活体（t117）
        b"LUMINA-T117-MP",
        b"LUMINA-T117-MPS",
        b"LUMINA-T117-OK",
        // M42-WAYCOMP17 笔⑰：kbd→waycomp ISR 转接臂活体（内核语境旗
        // + try_lock 有界退避随批——t118）
        b"LUMINA-T118-ISR",
        b"LUMINA-T118-BACKOFF",
        b"LUMINA-T118-OK",
        // M42-WAYCOMP18 笔⑱：display.sync/wl_callback 多注册表面活体
        //（done+delete_id 对 + 同 id 复用 + 多 registry 多公告——t119）
        b"LUMINA-T119-SYNC",
        b"LUMINA-T119-REG",
        b"LUMINA-T119-OK",
        // M42-WAYCOMP19 笔⑲：毫秒时间源活体（now_ms 单调 + wire time
        // 域毫秒对读——t120）
        b"LUMINA-T120-MS",
        b"LUMINA-T120-WIRE",
        b"LUMINA-T120-OK",
        // M42-DMG20 笔⑳：damage 联合域 SYNC 矩形活体（改写域联合合成
        // + fb 联合域直驱——t121）
        b"LUMINA-T121-UNION",
        b"LUMINA-T121-BATCH",
        b"LUMINA-T121-OK",
        // M42-DMGC21 笔㉑：commit 发布域批量化活体（同窗双 commit +
        // 三窗单批批尾单合成 + COMPOSES 随批——t122 标记）
        b"LUMINA-T122-BATCH",
        b"LUMINA-T122-MULTI",
        b"LUMINA-T122-OK",
        // M42-DMGC22 笔㉒：frame callback delete_id 复用面活体（done+delete_id
        // 对 + 同 id 重装复用——t123 标记）
        b"LUMINA-T123-FRAME",
        b"LUMINA-T123-REUSE",
        b"LUMINA-T123-OK",
        // M42-DMGI24 笔㉔：kbd→waycomp ISR 臂指针/轴域扩展活体（五臂
        // 七条投递 + 争用退避 + 域闸负例——t124 标记）
        b"LUMINA-T124-PTRISR",
        b"LUMINA-T124-BACKOFF",
        b"LUMINA-T124-OK",
        // M42-AUX25 笔㉕：PS/2 aux IRQ12 电气源接线活体（双面同步——
        // t125 标记三件）
        b"LUMINA-T125-AUX",
        b"LUMINA-T125-NEG",
        b"LUMINA-T125-OK",
        // M42-RDTSC26 笔㉖：rdtsc lfence 序列化读活体（双面同步——t126
        // 标记两件）
        b"LUMINA-T126-TSC",
        b"LUMINA-T126-OK",
        // M42-DMG27 笔㉗：联合域上限细化活体（双面同步——t127 标记
        // 三件）
        b"LUMINA-T127-NEAR",
        b"LUMINA-T127-FAR",
        b"LUMINA-T127-OK",
        // M42-DMG28 笔㉘：指针 16px 粗粒度域联动活体（双面同步——t128
        // 标记三件）
        b"LUMINA-T128-CELL",
        b"LUMINA-T128-ISR",
        b"LUMINA-T128-OK",
        // M42-SPRITE29 笔㉙：光标 sprite 渲染面活体（结构锚 + 热点对位
        // 联动 + 边缘钳制 + 三探针——t129 标记四件）
        b"LUMINA-T129-SPRITE",
        b"LUMINA-T129-MOVE",
        b"LUMINA-T129-BLEND",
        b"LUMINA-T129-OK",
        // M42-AUXR3 笔㉚：ring3 aux 驱动进程活体（boot face + 接管态
        // 仲裁 + 驱动光标对账——t130 标记四件）
        b"LUMINA-T130-AUXBOOT",
        b"LUMINA-T130-AUX",
        b"LUMINA-T130-ELF",
        b"LUMINA-T130-OK",
        // M42-PTRLINK 笔㉛：Enter/Leave 域联动活体（焦点切换取证计数
        // + 联动直标 marks 确定性——t131 标记三件）
        b"LUMINA-T131-ENTER",
        b"LUMINA-T131-LINK",
        b"LUMINA-T131-OK",
        // M42-WHEEL32 笔㉜：IntelliMouse 轮询命令链 + axis 电气源活体
        // （击键链真端口 + ACK 预算窗 + dz 域——t132 标记五件）
        b"LUMINA-T132-ANCHOR",
        b"LUMINA-T132-KNOCK",
        b"LUMINA-T132-AXIS",
        b"LUMINA-T132-SIGN",
        b"LUMINA-T132-OK",
        // M42-CLICKF33 笔㉝：click-to-focus 焦点迁移联动面活体（t133
        // 标记五件）
        b"LUMINA-T133-BASE",
        b"LUMINA-T133-CLICK",
        b"LUMINA-T133-MIGRATE",
        b"LUMINA-T133-IDEMP",
        b"LUMINA-T133-OK",
        // M42-KBREP34 笔㉞：wl_keyboard.repeat_info 键重复公告面活体
        // （t134 标记四件）
        b"LUMINA-T134-ANCHOR",
        b"LUMINA-T134-REPEAT",
        b"LUMINA-T134-NEG",
        b"LUMINA-T134-OK",
        // M43-AV12036 笔㊱：wl_pointer.axis_value120 离散步进语义活体
        // （t135 标记四件）
        b"LUMINA-T135-ANCHOR",
        b"LUMINA-T135-V120",
        b"LUMINA-T135-SIGN",
        b"LUMINA-T135-OK",
        // M43-KBREP37 笔㊷：键重复生产域 + set_cursor 请求域活体
        // （repeat_info 真值公告 + 重复窗 + 双臂请求域——t136 标记四件）
        b"LUMINA-T136-REPEATINFO",
        b"LUMINA-T136-REPS",
        b"LUMINA-T136-SETCUR",
        b"LUMINA-T136-OK",
        // M43-PRIO38 笔电解：产者优先级域活体（boot 代执面 + 级序
        // 对账 + 越界 clamp 语义核——t137 标记四件）
        b"LUMINA-T137-ANCHOR",
        b"LUMINA-T137-BOOT",
        b"LUMINA-T137-SEMANTIC",
        b"LUMINA-T137-OK",
        // M43-TSC39 笔㊹：TSC deadline one-shot 定时器活体（特性锚 +
        // LVT 使能 + one-shot 交付——t138 标记四件）
        b"LUMINA-T138-FEATURE",
        b"LUMINA-T138-ENABLE",
        b"LUMINA-T138-ONESHOT",
        b"LUMINA-T138-OK",
        // M43-HWDW40 笔㊺：Explorer 型别链 + IMEX 族谱解码活体（t139
        // 标记五件）
        b"LUMINA-T139-ANCHOR",
        b"LUMINA-T139-EXPLORER",
        b"LUMINA-T139-HWDW",
        b"LUMINA-T139-SIGN",
        b"LUMINA-T139-OK",
        // M43-CURSOR41 笔㊻：光标直迁域活体（t140 标记四件）
        b"LUMINA-T140-BASE",
        b"LUMINA-T140-RELINK",
        b"LUMINA-T140-IDEMP",
        b"LUMINA-T140-OK",
        // M44-MAP42 笔㊼：创建期/map 域直迁活体（t141 标记五件）
        b"LUMINA-T141-OPEN",
        b"LUMINA-T141-IDEMP",
        b"LUMINA-T141-CROSS",
        b"LUMINA-T141-BACK",
        b"LUMINA-T141-OK",
        // M44-AUXW43 笔㊽：boot wheel/explorer 接线切换（t142 标记四件
        // + boot 取证行双面入列）
        b"LUMINA-AUX-BOOT-EXPLORER armed=true id=0x04",
        b"LUMINA-T142-BOOT",
        b"LUMINA-T142-FAMILY",
        b"LUMINA-T142-V0",
        b"LUMINA-T142-OK",
        // M44-TSCRG44 笔㊾：真机窗口 TSC deadline 全谱对账（t143 标记四件）
        b"LUMINA-T143-FEATURE",
        b"LUMINA-T143-ONESHOT",
        b"LUMINA-T143-REARM",
        b"LUMINA-T143-OK",
        // M45-BIT245 笔㊿：真机窗口 bit24=1 CPUID 逐位对账（t144 标记四件）
        b"LUMINA-T144-AUTH",
        b"LUMINA-T144-BITS",
        b"LUMINA-T144-JUDGE",
        b"LUMINA-T144-OK",
        // M45-MPMC46 笔51：MPMC 环替换 SpinLock 串行化（t145 标记四件）
        b"LUMINA-T145-STRUCT",
        b"LUMINA-T145-MPMC",
        b"LUMINA-T145-ISR",
        b"LUMINA-T145-OK",
        // M45-RECON47 笔52：t146 标记四件（真机窗口 bit24=1 实测对账）
        b"LUMINA-T146-WINDOW",
        b"LUMINA-T146-PLAN",
        b"LUMINA-T146-ROUTE",
        b"LUMINA-T146-OK",
        // M46-LDEXEC49 笔55：harbor 机械执行面 ld-lumina.so 交付批
        //（t147 标记六件——required 面同谱双面入列）
        b"LUMINA-T147-MAP",
        b"LUMINA-T147-RELOC",
        b"LUMINA-T147-TLS",
        b"LUMINA-T147-INIT",
        b"LUMINA-T147-BUDGET",
        b"LUMINA-T147-OK",
        // M47-LDCONS53 笔60：装载计划消费面 + ld-lumina.so 本体交付批
        //（t148 标记四件 + 探针面二件——required 面同谱双面入列）
        b"LUMINA-T148-SO",
        b"LUMINA-T148-LIVE",
        b"LUMINA-T148-REG",
        b"LUMINA-T148-OK",
        b"LUMINA-T148-PROBE",
        b"LUMINA-T148-ELEC",
        // M47-DLOPEN54 笔61：dlopen 真消费面（t149 标记四件 + 探针面
        // 二件——required 面同谱双面入列）
        b"LUMINA-T149-CHAIN",
        b"LUMINA-T149-LIVE",
        b"LUMINA-T149-REG",
        b"LUMINA-T149-OK",
        b"LUMINA-T149-PROBE",
        b"LUMINA-T149-ELEC",
        b"LUMINA-T159-LOOP",
        b"LUMINA-T159-TITLE",
        b"LUMINA-T159-NEG",
        b"LUMINA-T159-OK",
        b"LUMINA-T160-IOPB",
        b"LUMINA-T160-LIVE",
        b"LUMINA-T160-NEG",
        b"LUMINA-T160-OK",
        // M50-MUSLRUN72 笔82：musl 动态全链真件 ring3 真执行（t161 五件）
        b"LUMINA-T161-DYN",
        b"LUMINA-T161-DYN-OK",
        b"LUMINA-T161-LIVE",
        b"LUMINA-T161-NEG",
        b"LUMINA-T161-OK",
        b"LUMINA-T162-EXEC",
        b"LUMINA-T162-LIVE",
        b"LUMINA-T162-NEG",
        b"LUMINA-T162-OK",
        b"LUMINA-T163-ANCHOR",
        b"LUMINA-T163-RENDER",
        b"LUMINA-T163-NEG",
        b"LUMINA-T163-OK",
        // M51-XDGPOP75 笔86：xdg_popup 尺寸交互族（t164 五件）
        b"LUMINA-T164-LOOP",
        b"LUMINA-T164-POPUP",
        b"LUMINA-T164-SIZE",
        b"LUMINA-T164-NEG",
        b"LUMINA-T164-OK",
        // M51-NIC76 笔87：真实 NIC 驱动 e1000（t165 四件）
        b"LUMINA-T165-BRINGUP",
        b"LUMINA-T165-LIVE",
        b"LUMINA-T165-NEG",
        b"LUMINA-T165-OK",
        // M52-E1KIRQ77 笔89：e1000 中断面（t166 四件）
        b"LUMINA-T166-IRQ",
        b"LUMINA-T166-LIVE",
        b"LUMINA-T166-NEG",
        b"LUMINA-T166-OK",
        // M52-POPCON78 笔90：popup 约束域收口（t167 五件）
        b"LUMINA-T167-LOOP",
        b"LUMINA-T167-REPOS",
        b"LUMINA-T167-NEST",
        b"LUMINA-T167-NEG",
        b"LUMINA-T167-OK",
        // M52-VULK79 笔91：GPU 加速车道（t168 四件）
        b"LUMINA-T168-CMD",
        b"LUMINA-T168-LIVE",
        b"LUMINA-T168-NEG",
        b"LUMINA-T168-OK",
        // M52-HWVULK80 笔92：硬件 Vulkan 队列（t169 四件）
        b"LUMINA-T169-QFAM",
        b"LUMINA-T169-ICD",
        b"LUMINA-T169-HW",
        b"LUMINA-T169-OK",
        // M52-PCIQLR81 笔93：真机 PCI level+low 口径复评面（t170 四件）
        b"LUMINA-T170-PROF",
        b"LUMINA-T170-READBACK",
        b"LUMINA-T170-NEG",
        b"LUMINA-T170-OK",
        // M53-E1KNET82 笔95：e1000↔pulse 接线（t171 五件）
        b"LUMINA-T171-CORE",
        b"LUMINA-T171-ICMP",
        b"LUMINA-T171-UDP",
        b"LUMINA-T171-TCP",
        b"LUMINA-T171-OK",
        // M53-XDGSTAT83 笔96：xdg_toplevel 状态族消费面（t172 四件）
        b"LUMINA-T172-CORE",
        b"LUMINA-T172-WIRE",
        b"LUMINA-T172-SESS",
        b"LUMINA-T172-OK",
        // M53-CONN84 笔97：e1k↔pulse ConnTable 连接表驱动纵深（t173 五件）
        b"LUMINA-T173-TAP",
        b"LUMINA-T173-HS",
        b"LUMINA-T173-DATA",
        b"LUMINA-T173-TEARDOWN",
        b"LUMINA-T173-OK",
        // M53-XDGACT85 笔98：状态族 activated/tiled 枚举域扩展（t174 四件）
        b"LUMINA-T174-CORE",
        b"LUMINA-T174-WIRE",
        b"LUMINA-T174-SESS",
        b"LUMINA-T174-OK",
        // M54 三笔（t175/t176/t177）十一件：串口行级锁 + AHCI 电气 +
        // HID 统一消费面——t124 收口域 + BAR5+DMA 电气域 + boot 报告
        // 翻译面统一域（细节注：longrun 面板同谱 required 面板）
        b"LUMINA-T175-RECORD",
        b"LUMINA-T175-TEAR",
        b"LUMINA-T175-OK",
        b"LUMINA-T176-SCAN",
        b"LUMINA-T176-LIVE",
        b"LUMINA-T176-NEG",
        b"LUMINA-T176-OK",
        b"LUMINA-T177-ANCHOR",
        b"LUMINA-T177-LIVE",
        b"LUMINA-T177-NEG",
        b"LUMINA-T177-OK",
        // M55 两笔（t178/t179）八件：xHCI bring-up 电气链 + EP1 真件
        // 字节流车道——required 面同谱双面入列
        b"LUMINA-T178-SCAN",
        b"LUMINA-T178-LIVE",
        b"LUMINA-T178-NEG",
        b"LUMINA-T178-OK",
        b"LUMINA-T179-RECV",
        b"LUMINA-T179-LIVE",
        b"LUMINA-T179-NEG",
        b"LUMINA-T179-OK",
        // M56 笔105（t180）四件：DNS 解析面纵深——required 面同谱双面入列
        b"LUMINA-T180-PKT",
        b"LUMINA-T180-LIVE",
        b"LUMINA-T180-NEG",
        b"LUMINA-T180-OK",
        // M57-AHCIRW 笔106（t181）五件：required 面同谱双面入列
        b"LUMINA-T181-WRITE",
        b"LUMINA-T181-READ",
        b"LUMINA-T181-COMPARE",
        b"LUMINA-T181-NEG",
        b"LUMINA-T181-OK",
        // M58 开工批三笔十四件：required 面同谱双面入列
        b"LUMINA-T182-WRITE",
        b"LUMINA-T182-READ",
        b"LUMINA-T182-COMPARE",
        b"LUMINA-T182-NEG",
        b"LUMINA-T182-OK",
        b"LUMINA-T183-FLUSH",
        b"LUMINA-T183-VERIFY",
        b"LUMINA-T183-NEG",
        b"LUMINA-T183-OK",
        b"LUMINA-T184-ROUTE",
        b"LUMINA-T184-ARM",
        b"LUMINA-T184-IRQ",
        b"LUMINA-T184-NEG",
        b"LUMINA-T184-OK",
        b"LUMINA-T185-QUEUE",
        b"LUMINA-T185-DATA",
        b"LUMINA-T185-SDB",
        b"LUMINA-T185-NEG",
        b"LUMINA-T185-OK",
        b"LUMINA-T186-CHAIN",
        b"LUMINA-T186-DESC",
        b"LUMINA-T186-NEG",
        b"LUMINA-T186-OK",
        b"LUMINA-T187-HUB",
        b"LUMINA-T187-PORT",
        b"LUMINA-T187-KBD",
        b"LUMINA-T187-OK",
        // M59 续批三笔（笔113/114/115——t188 深队列/t189 跨环回绕/t190 多端口）
        b"LUMINA-T188-DEEPW",
        b"LUMINA-T188-DEEPR",
        b"LUMINA-T188-SDB8",
        b"LUMINA-T188-NEG",
        b"LUMINA-T188-OK",
        b"LUMINA-T189-FILL",
        b"LUMINA-T189-WRAP",
        b"LUMINA-T189-TDWRAP",
        b"LUMINA-T189-NEG",
        b"LUMINA-T189-OK",
        b"LUMINA-T190-SCAN",
        b"LUMINA-T190-CLEAR",
        b"LUMINA-T190-NEG",
        b"LUMINA-T190-OK",
        // M59 三线批三笔（笔116/117/118——t191/t192/t193 十五件双面）
        b"LUMINA-T191-ERR",
        b"LUMINA-T191-SERR",
        b"LUMINA-T191-RECOV",
        b"LUMINA-T191-NEG",
        b"LUMINA-T191-OK",
        b"LUMINA-T192-FILL",
        b"LUMINA-T192-WRAP",
        b"LUMINA-T192-AFTER",
        b"LUMINA-T192-NEG",
        b"LUMINA-T192-OK",
        b"LUMINA-T193-CASCADE",
        b"LUMINA-T193-TIER3",
        b"LUMINA-T193-STS",
        b"LUMINA-T193-NEG",
        b"LUMINA-T193-OK",
        // M60 开工批三笔（笔119/120/121——t194/t195/t196 十五件）
        b"LUMINA-T194-CONC",
        b"LUMINA-T194-SCHED",
        b"LUMINA-T194-ISOL",
        b"LUMINA-T194-NEG",
        b"LUMINA-T194-OK",
        b"LUMINA-T195-ZEROWIN",
        b"LUMINA-T195-ARM",
        b"LUMINA-T195-PROBE",
        b"LUMINA-T195-WUP",
        b"LUMINA-T195-OK",
        b"LUMINA-T196-PASSIVE",
        b"LUMINA-T196-CLOSEWAIT",
        b"LUMINA-T196-LASTACK",
        b"LUMINA-T196-NEG",
        b"LUMINA-T196-OK",
        b"LUMINA-T197-TRIG",
        b"LUMINA-T197-RTX",
        b"LUMINA-T197-EXIT",
        b"LUMINA-T197-NEG",
        b"LUMINA-T197-OK",
        b"LUMINA-T198-GEN",
        b"LUMINA-T198-CONS",
        b"LUMINA-T198-HOLE",
        b"LUMINA-T198-NEG",
        b"LUMINA-T198-OK",
        b"LUMINA-T199-LSTN",
        b"LUMINA-T199-ECHO",
        b"LUMINA-T199-FIN",
        b"LUMINA-T199-NEG",
        b"LUMINA-T199-OK",
        b"LUMINA-T200-DUP",
        b"LUMINA-T200-INFL",
        b"LUMINA-T200-EXIT",
        b"LUMINA-T200-NEG",
        b"LUMINA-T200-OK",
        b"LUMINA-T201-APPLY",
        b"LUMINA-T201-GAP",
        b"LUMINA-T201-HOLE",
        b"LUMINA-T201-NEG",
        b"LUMINA-T201-OK",
        b"LUMINA-T202-BIG",
        b"LUMINA-T202-SEG",
        b"LUMINA-T202-NEG",
        b"LUMINA-T202-FIN",
        b"LUMINA-T202-OK",
        b"LUMINA-T203-ARM",
        b"LUMINA-T203-ZERO",
        b"LUMINA-T203-FIRE",
        b"LUMINA-T203-EXHAUST",
        b"LUMINA-T203-OK",
        b"LUMINA-T204-FEED",
        b"LUMINA-T204-GOLD",
        b"LUMINA-T204-NEG",
        b"LUMINA-T204-PIPE",
        b"LUMINA-T204-OK",
        b"LUMINA-T205-PI",
        b"LUMINA-T205-IDENT",
        b"LUMINA-T205-RW",
        b"LUMINA-T205-NEG",
        b"LUMINA-T205-OK",
        b"LUMINA-T206-PLAN",
        b"LUMINA-T206-GOLD",
        b"LUMINA-T206-CLIP",
        b"LUMINA-T206-NEG",
        b"LUMINA-T206-OK",
        // M62 开工批两笔（笔136/137）廿五件：幽灵 SYN 修复四件 + mouse
        // EP1 真件车道（longrun 面板同谱）
        b"LUMINA-T207-INT",
        b"LUMINA-T207-EXT",
        b"LUMINA-T207-OTH",
        b"LUMINA-T207-STAMP",
        b"LUMINA-T207-OK",
        b"LUMINA-T208-AGE",
        b"LUMINA-T208-REAP",
        b"LUMINA-T208-KEEP",
        b"LUMINA-T208-NEG",
        b"LUMINA-T208-OK",
        b"LUMINA-T209-FILL",
        b"LUMINA-T209-SEM",
        b"LUMINA-T209-HOLD",
        b"LUMINA-T209-NEG",
        b"LUMINA-T209-OK",
        b"LUMINA-T210-ISN",
        b"LUMINA-T210-AUDIT",
        b"LUMINA-T210-KEY",
        b"LUMINA-T210-NEG",
        b"LUMINA-T210-OK",
        b"LUMINA-T211-ENUM",
        b"LUMINA-T211-EP1",
        b"LUMINA-T211-DECODE",
        b"LUMINA-T211-NEG",
        b"LUMINA-T211-OK",
        b"LUMINA-T97-CAT",
        b"LUMINA-T97-OK",
        b"LUMINA-SVC-INIT",
        b"LUMINA-T212-RING",
        b"LUMINA-T212-RAISE",
        b"LUMINA-T212-FOLLOW",
        b"LUMINA-T212-NEG",
        b"LUMINA-T212-OK",
        b"LUMINA-T213-GOLD",
        b"LUMINA-T213-DESC",
        b"LUMINA-T213-LIVE",
        b"LUMINA-T213-NEG",
        b"LUMINA-T213-OK",
        b"LUMINA-T214-LEDGER",
        b"LUMINA-T214-DUMP",
        b"LUMINA-T214-SELF",
        b"LUMINA-T214-NEG",
        b"LUMINA-T214-OK",
        // M63 收尾批：笔141 绘制序消费接线 + 笔142 usage 精判（十标记）
        b"LUMINA-T215-REG",
        b"LUMINA-T215-RAISE",
        b"LUMINA-T215-NEG",
        b"LUMINA-T215-OK",
        b"LUMINA-T216-USE",
        b"LUMINA-T216-REAL",
        b"LUMINA-T216-LIVE",
        b"LUMINA-T216-NEG",
        b"LUMINA-T216-OK",
        // M64 开工批：笔144 堆叠序 API 客户端域 + 笔145 齐宽满额批 + 笔146 结构化日志（十三标记）
        b"LUMINA-T217-BIND",
        b"LUMINA-T217-RAISE",
        b"LUMINA-T217-LOWER",
        b"LUMINA-T217-ACT",
        b"LUMINA-T217-NEG",
        b"LUMINA-T217-OK",
        b"LUMINA-T218-BATCH",
        b"LUMINA-T218-NEG",
        b"LUMINA-T218-OK",
        b"LUMINA-T219-KLOG",
        b"LUMINA-T219-FILT",
        b"LUMINA-T219-WRAP",
        b"LUMINA-T219-OK",
        b"LUMINA-T220-ANN",
        b"LUMINA-T220-BIND",
        b"LUMINA-T220-STACK",
        b"LUMINA-T220-NEG",
        b"LUMINA-T220-OK",
        // M65 开工批（笔148 + 笔149）——boot 行 + 双车道标记十一件双面入列
        //（longrun 498→509）
        b"LUMINA-PMWIN-BOOT",
        b"LUMINA-T221-LANE",
        b"LUMINA-T221-GATE",
        b"LUMINA-T221-MATER",
        b"LUMINA-T221-NEG",
        b"LUMINA-T221-OK",
        b"LUMINA-T222-LINE",
        b"LUMINA-T222-CONS",
        b"LUMINA-T222-TSMS",
        b"LUMINA-T222-NEG",
        b"LUMINA-T222-OK",
        // M65-PXWIN 笔150 t223 五件（像素级渲染接线——窗格/标题带/边框）
        b"LUMINA-T223-PLAN",
        b"LUMINA-T223-PAINT",
        b"LUMINA-T223-WIRE",
        b"LUMINA-T223-NEG",
        b"LUMINA-T223-OK",
        // M74 开工批两笔（笔148′ USBPTR t224 六件 + 笔152 STREAM t225
        // 五件——十一标记双面入列：longrun 514→525）
        b"LUMINA-T224-ENUM",
        b"LUMINA-T224-DESC",
        b"LUMINA-T224-EP1",
        b"LUMINA-T224-DECODE",
        b"LUMINA-T224-NEG",
        b"LUMINA-T224-OK",
        b"LUMINA-T225-PALETTE",
        b"LUMINA-T225-SPRING",
        b"LUMINA-T225-ICON",
        b"LUMINA-T225-SEMANTIC",
        b"LUMINA-T225-OK",
        // M75 三车道批两笔（笔153 DESKCON t226 五件 + 笔154 FACEPERF
        // t227 四件——九标记双面入列：longrun 525→534）
        b"LUMINA-T226-EDIT",
        b"LUMINA-T226-DISP",
        b"LUMINA-T226-RING",
        b"LUMINA-T226-NEG",
        b"LUMINA-T226-OK",
        b"LUMINA-T227-PLAN",
        b"LUMINA-T227-EQUIV",
        b"LUMINA-T227-NEG",
        b"LUMINA-T227-OK",
        // M76 六合一批三笔（笔155 DEPTH t228 五件 + 笔156 DESKFS t229
        // 五件 + 笔157 DESKED t230 五件——十五标记双面入列：longrun
        // 534→549；M77 +10 → 559；M78 +10 → 569）
        b"LUMINA-T228-HIST",
        b"LUMINA-T228-COMP",
        b"LUMINA-T228-SPEC",
        b"LUMINA-T228-NEG",
        b"LUMINA-T228-OK",
        b"LUMINA-T229-MOUNT",
        b"LUMINA-T229-WALK",
        b"LUMINA-T229-OPS",
        b"LUMINA-T229-PERSIST",
        b"LUMINA-T229-OK",
        b"LUMINA-T230-EDIT",
        b"LUMINA-T230-LANE",
        b"LUMINA-T230-PERSIST",
        b"LUMINA-T230-NEG",
        b"LUMINA-T230-OK",
        // M77 双车道批两笔（笔158 DESKEDV1 t231 五件 + 笔159 FILEMANV1
        // t232 五件——十标记双面入列：S8 required 541→551）
        b"LUMINA-T231-SCROLL",
        b"LUMINA-T231-INC",
        b"LUMINA-T231-PERSIST",
        b"LUMINA-T231-NEG",
        b"LUMINA-T231-OK",
        b"LUMINA-T232-SCROLL",
        b"LUMINA-T232-REN",
        b"LUMINA-T232-PERSIST",
        b"LUMINA-T232-NEG",
        b"LUMINA-T232-OK",
        // M78 双车道批两笔（笔160 DESKEDV2 t233 五件 + 笔161 FILEMANV2
        // t234 五件——十标记双面入列：S8 required 551→561）
        b"LUMINA-T233-FIND",
        b"LUMINA-T233-CLIP",
        b"LUMINA-T233-PERSIST",
        b"LUMINA-T233-NEG",
        b"LUMINA-T233-OK",
        b"LUMINA-T234-OPS",
        b"LUMINA-T234-GUI",
        b"LUMINA-T234-PERSIST",
        b"LUMINA-T234-NEG",
        b"LUMINA-T234-OK",
        // M79 双车道批两笔（笔162 DESKEDV3 t235 五件 + 笔163 FILEMANV3
        // t236 五件——十标记双面入列：longrun 569→579）
        b"LUMINA-T235-REPL",
        b"LUMINA-T235-REPLALL",
        b"LUMINA-T235-SEL",
        b"LUMINA-T235-NEG",
        b"LUMINA-T235-OK",
        b"LUMINA-T236-TREE",
        b"LUMINA-T236-SPEC",
        b"LUMINA-T236-GUI",
        b"LUMINA-T236-NEG",
        b"LUMINA-T236-OK",
        // M80 双车道批两笔（笔164 DESKEDV4 t237 五件 + 笔165 FILEMANV4
        // t238 五件——十标记双面入列：longrun 569→589（承 M79 谱
        // 569→579 + 10））
        b"LUMINA-T237-UNDO",
        b"LUMINA-T237-CCLIP",
        b"LUMINA-T237-GUTTER",
        b"LUMINA-T237-NEG",
        b"LUMINA-T237-OK",
        b"LUMINA-T238-RANGE",
        b"LUMINA-T238-MVSPEC",
        b"LUMINA-T238-DRAG",
        b"LUMINA-T238-NEG",
        b"LUMINA-T238-OK",
        b"LUMINA-T239-PROBE",
        b"LUMINA-T239-GATE",
        b"LUMINA-T239-RAM",
        b"LUMINA-T239-SRC",
        b"LUMINA-T239-NEG",
        b"LUMINA-T239-OK",
        b"LUMINA-T240-CORE",
        b"LUMINA-T240-LIVE",
        b"LUMINA-T240-CMD",
        b"LUMINA-T240-EVID",
        b"LUMINA-T240-NEG",
        b"LUMINA-T240-OK",
        b"LUMINA-T241-REDO",
        b"LUMINA-T241-CLEAR",
        b"LUMINA-T241-GOTOL",
        b"LUMINA-T241-NEG",
        b"LUMINA-T241-OK",
        b"LUMINA-T242-DIRMV",
        b"LUMINA-T242-OVRASK",
        b"LUMINA-T242-OVRDIR",
        b"LUMINA-T242-NEG",
        b"LUMINA-T242-OK",
        b"LUMINA-T243-PIPE",
        b"LUMINA-T243-BATCH",
        b"LUMINA-T243-WIRE",
        b"LUMINA-T243-NEG",
        b"LUMINA-T243-OK",
        b"LUMINA-T244-MAGNIFY",
        b"LUMINA-T244-SPRING",
        b"LUMINA-T244-WINANIM",
        b"LUMINA-T244-NEG",
        b"LUMINA-T244-OK",
        // M82-VGPU 笔1：t245 virtio-gpu 硬件加速通道（PROBE/VQ/2D/NEG
        // + OK 五标记——双域判读：硬件域全绿/TCG 域 absent 退让谱）。
        b"LUMINA-T245-PROBE",
        b"LUMINA-T245-VQ",
        b"LUMINA-T245-2D",
        b"LUMINA-T245-NEG",
        b"LUMINA-T245-OK",
        // M82-NETD 笔2：t246 网络纵深批（SOCK/CMD/NEG + OK 四标记）。
        b"LUMINA-T246-SOCK",
        b"LUMINA-T246-CMD",
        b"LUMINA-T246-NEG",
        b"LUMINA-T246-OK",
        // M82-SETTASK 笔3：t247 设置面板 + 任务管理器（五标记）。
        b"LUMINA-T247-WALL",
        b"LUMINA-T247-RES",
        b"LUMINA-T247-PROC",
        b"LUMINA-T247-NEG",
        b"LUMINA-T247-OK",
        // M82-DESKHL 笔4：t248 编辑器 v6 语法高亮底纹（五标记）。
        b"LUMINA-T248-TOK",
        b"LUMINA-T248-BAND",
        b"LUMINA-T248-LANE",
        b"LUMINA-T248-NEG",
        b"LUMINA-T248-OK",
        // M82-DESKPANE 笔5：t249 文件管理器 v6（五标记）。
        b"LUMINA-T249-PANE",
        b"LUMINA-T249-PROP",
        b"LUMINA-T249-DROPX",
        b"LUMINA-T249-NEG",
        b"LUMINA-T249-OK",
        // M82-HWFIX 硬件批 a：t250（四标记）。
        b"LUMINA-T250-MEM",
        b"LUMINA-T250-SHTDWN",
        b"LUMINA-T250-NEG",
        b"LUMINA-T250-OK",
        // M82-HWFIX 硬件批 b：t251（五标记）。
        b"LUMINA-T251-WALK",
        b"LUMINA-T251-LAYOUT",
        b"LUMINA-T251-DECODE",
        b"LUMINA-T251-NEG",
        b"LUMINA-T251-OK",
        // M82-HWFIX 硬件批 c：t252 RTL8152 USB 网卡识别域（DISC/OCP/
        // MAC/NEG + OK 五标记——承用户令「rtl8152 USB 网卡不识别」）。
        b"LUMINA-T252-DISC",
        b"LUMINA-T252-OCP",
        b"LUMINA-T252-MAC",
        b"LUMINA-T252-NEG",
        b"LUMINA-T252-OK",
        // M82-HWFIX 硬件批 d：t253（五标记——t252 RTL8152 批已落）。
        b"LUMINA-T253-URL",
        b"LUMINA-T253-RENDER",
        b"LUMINA-T253-FETCH",
        b"LUMINA-T253-NEG",
        b"LUMINA-T253-OK",
        // M83-RTL8152DP 笔1：t254 RTL8152 数据面（AGG/INIT/ROUTE/NEG +
        // OK 五标记——承用户令「rx 聚合与 pulse 接线——浏览器访问网址」）。
        b"LUMINA-T254-AGG",
        b"LUMINA-T254-INIT",
        b"LUMINA-T254-ROUTE",
        b"LUMINA-T254-NEG",
        b"LUMINA-T254-OK",
        // M83-RTL8152DP 笔2：t255 RTL8152 模拟域 e2e（SIM/WIRE/BROWSER/
        // RESTORE + OK 五标记——承用户令「模拟——浏览器访问网址」）。
        b"LUMINA-T255-SIM",
        b"LUMINA-T255-WIRE",
        b"LUMINA-T255-BROWSER",
        b"LUMINA-T255-RESTORE",
        b"LUMINA-T255-OK",
        // M83-RTL8152DP 笔3：t256 PHY 自协商 + TX 多包聚合 + EP3 链路
        // （PHY/TXAGG/LINK/NEG + OK 五标记）。
        b"LUMINA-T256-PHY",
        b"LUMINA-T256-TXAGG",
        b"LUMINA-T256-LINK",
        b"LUMINA-T256-NEG",
        b"LUMINA-T256-OK",
        // M83-RTL8152DP 笔4：t257 完整 PHY 补丁表 + EP3 中断驱动化
        // （PHYT/INTR/NEG + OK 四标记）。
        b"LUMINA-T257-PHYT",
        b"LUMINA-T257-INTR",
        b"LUMINA-T257-NEG",
        b"LUMINA-T257-OK",
    ];
    for marker in markers {
        if find(serial, marker).is_none() {
            fails.push(format!("缺标记 {}", String::from_utf8_lossy(marker)));
        }
    }
    // t92 排序取证：ls 输出字典序断言（pos(AAA) < pos(ZZZ)；缺席由
    // required 面报，此处只判序）
    if let (Some(pa), Some(pz)) = (
        find(serial, b"LUMINA-T92-AAA"),
        find(serial, b"LUMINA-T92-ZZZ"),
    ) {
        if pa >= pz {
            fails.push(format!(
                "t92 排序取证失序（pos(AAA)={pa} >= pos(ZZZ)={pz}）"
            ));
        }
    }
    if !resp_checked {
        fails.push("未收到 TLV 应答帧".into());
    } else if !tlv_ok {
        fails.push("TLV 应答帧校验失配".into());
    }
    fails
}

/// Panel A 单拍证据（串口全文 + 退出码 + TLV 两态）。
struct CycleRun {
    serial: Vec<u8>,
    exit: i32,
    tlv_ok: bool,
    resp_checked: bool,
}

/// Panel A 单拍：全口径引导（S8 同款断言面）+ 退出码 33。看门狗 150 s；
/// 管道/等待失败 = Err（fail-visible）。
fn longrun_cycle_a(kernel_bin: &str) -> Result<CycleRun, String> {
    let mut child = Command::new(qemu_bin())
        .args(longrun_qemu_args(kernel_bin))
        .env("LD_LIBRARY_PATH", qemu_lib())
        .env("QEMU_MODULE_DIR", qemu_module_dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("QEMU 启动失败：{e}"))?;
    let pid = child.id();
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let wd = longrun_watchdog(
        pid,
        LONGRUN_BOOT_WATCHDOG_SECS,
        std::sync::Arc::clone(&done),
    );
    let Some(mut stdout) = child.stdout.take() else {
        return Err("stdout 管道缺失".into());
    };
    let Some(mut stdin) = child.stdin.take() else {
        return Err("stdin 管道缺失".into());
    };
    let mut all: Vec<u8> = Vec::new();
    let mut buf = [0u8; 512];
    let mut sent = false;
    let mut resp_checked = false;
    let mut tlv_ok = false;
    // M55-XHIDEV98 注入臂旗（longrun 同谱）：T178-OK 显形 → QMP 注入。
    let mut qmp_inject = false;
    // M58-XHCIIRQ 注入臂 B 旗（longrun 同谱）：T184-ARM 显形 → 'b' 注入。
    let mut qmp_inject_b = false;
    // M62-MOUSEEP1 注入臂 C/C2 旗（longrun 同谱）：T211-ARM/ARM2 → 注入。
    let mut qmp_inject_c = false;
    let mut qmp_inject_c2 = false;
    // M74-USBPTR 注入臂 D/D2 旗（longrun 同谱）：T224-ARM/ARM2 → 注入。
    let mut qmp_inject_d = false;
    let mut qmp_inject_d2 = false;
    loop {
        match stdout.read(&mut buf) {
            Ok(0) => break, // EOF（进程退出）
            Ok(n) => all.extend_from_slice(&buf[..n]),
            Err(_) => break,
        }
        if !qmp_inject && find(&all, b"LUMINA-T178-OK").is_some() {
            qmp_inject = true;
            spawn_qmp_injector();
        }
        // M58-XHCIIRQ 注入臂 B 对齐（S8 同谱——T184-ARM 显形 → 'b'
        // 注入；漂移翻账：longrun A 拍缺臂 B 即 T184-IRQ 标记恒缺）。
        if !qmp_inject_b && find(&all, b"LUMINA-T184-ARM").is_some() {
            qmp_inject_b = true;
            spawn_qmp_injector_b();
        }
        // M62-MOUSEEP1 注入臂 C/C2 对齐（S8 同谱——T211-ARM/ARM2 显形
        // → rel/btn 注入；缺臂即 T211 标记恒缺同谱翻账预记）。
        if !qmp_inject_c && find(&all, b"LUMINA-T211-ARM\xef\xbc\x88").is_some() {
            qmp_inject_c = true;
            spawn_qmp_injector_c();
        }
        if !qmp_inject_c2 && find(&all, b"LUMINA-T211-ARM2").is_some() {
            qmp_inject_c2 = true;
            spawn_qmp_injector_c2();
        }
        // M74-USBPTR 注入臂 D/D2 对齐（S8 同谱——T224-ARM/ARM2 显形
        // → abs/btn 注入；缺臂即 T224 标记恒缺同谱翻账预记）。
        if !qmp_inject_d && find(&all, b"LUMINA-T224-ARM\xef\xbc\x88").is_some() {
            qmp_inject_d = true;
            spawn_qmp_injector_d();
        }
        if !qmp_inject_d2 && find(&all, b"LUMINA-T224-ARM2").is_some() {
            qmp_inject_d2 = true;
            spawn_qmp_injector_d2();
        }
        if !sent && find(&all, b"LUMINA-HOSTLINK-READY").is_some() {
            if stdin
                .write_all(TLV_REQ)
                .and_then(|_| stdin.flush())
                .is_err()
            {
                return Err("TLV 请求写入失败".into());
            }
            sent = true;
        }
        if sent && !resp_checked {
            let (rc, tok) = longrun_tlv_check(&all);
            resp_checked = rc;
            tlv_ok = tok;
        }
    }
    drop(stdin);
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = wd.join();
    let out = child.wait().map_err(|e| format!("wait 失败：{e}"))?;
    Ok(CycleRun {
        serial: all,
        exit: out.code().unwrap_or(-1),
        tlv_ok,
        resp_checked,
    })
}

/// Panel A：busybox boot-cycle 循环（时长预算 + 最小拍数双闸——
/// `cycles >= cycles_min && elapsed >= a_secs` 收束）。心跳逐拍落
/// S10-longrun-a.log；失败拍串口全文落盘后 fail-fast。
fn longrun_panel_a(kernel_bin: &str, a_secs: u64, cycles_min: u64) -> Result<String, String> {
    let t0 = Instant::now();
    let mut cycles: u64 = 0;
    let mut total_ms: u128 = 0;
    loop {
        let c0 = Instant::now();
        let run = longrun_cycle_a(kernel_bin)?;
        cycles += 1;
        total_ms += c0.elapsed().as_millis();
        let mut fails = longrun_boot_fails(&run.serial, run.tlv_ok, run.resp_checked);
        if run.exit != 33 {
            fails.push(format!("退出码 {} ≠ 33（内核未完成自检退出）", run.exit));
        }
        if let Ok(mut f) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_file("S10-longrun-a"))
        {
            let _ = writeln!(
                f,
                "cycle={cycles} exit={} ms={} tlv={} fails={}",
                run.exit,
                c0.elapsed().as_millis(),
                run.tlv_ok,
                fails.len()
            );
        }
        if !fails.is_empty() {
            let _ = std::fs::write(
                format!(
                    "{}/logs/S10-longrun-a-fail-cycle-{cycles}.log",
                    build_root()
                ),
                &run.serial,
            );
            return Err(format!("Panel A 第 {cycles} 拍失败：{}", fails.join("；")));
        }
        if cycles >= cycles_min && t0.elapsed().as_secs() >= a_secs {
            break;
        }
    }
    let avg = total_ms / u128::from(cycles.max(1));
    Ok(format!(
        "LUMINA-LONGRUN-A PASS cycles={cycles} avg_ms={avg}"
    ))
}

/// 心跳行 tick 值提取（"tick=" 后首个十进制段；无数字/溢出 = None）。
fn longrun_tick_of(line: &[u8]) -> Option<u64> {
    let pos = find(line, b"tick=")?;
    let rest = &line[pos + b"tick=".len()..];
    let first = *rest.first()?;
    if !first.is_ascii_digit() {
        return None;
    }
    let mut v: u64 = 0;
    for &b in rest {
        if !b.is_ascii_digit() {
            break;
        }
        v = v.checked_mul(10)?.checked_add(u64::from(b - b'0'))?;
    }
    Some(v)
}

/// Panel B：1080p@60 显示 tick 长稳单发（kernel longrun 特性映像）。
/// 引导至 LUMINA-LONGRUN-B-ON（引导看门狗 150 s；TLV 喂入同 Panel A）→
/// 预算窗 b_secs 心跳采集 → kill -9 收束 → 判定面：引导链标记全量 /
/// 就绪标记在案 / 无 FAULT 行 / 心跳 ≥2 / tick 严格单调 / 被强杀收束
/// （exit=-1；内核侧提前自退即异常显形）。fps = 末拍 tick ÷ 预算窗秒
/// （信息面记录——60fps 闸归真机窗口，M33-R1 口径）。
fn longrun_panel_b(kernel_bin: &str, b_secs: u64) -> Result<String, String> {
    let mut child = Command::new(qemu_bin())
        .args(longrun_qemu_args(kernel_bin))
        .env("LD_LIBRARY_PATH", qemu_lib())
        .env("QEMU_MODULE_DIR", qemu_module_dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("QEMU 启动失败：{e}"))?;
    let pid = child.id();
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let wd = longrun_watchdog(
        pid,
        LONGRUN_BOOT_WATCHDOG_SECS + b_secs + 15,
        std::sync::Arc::clone(&done),
    );
    let Some(mut stdout) = child.stdout.take() else {
        return Err("stdout 管道缺失".into());
    };
    let Some(mut stdin) = child.stdin.take() else {
        return Err("stdin 管道缺失".into());
    };
    let mut all: Vec<u8> = Vec::new();
    let mut buf = [0u8; 512];
    let mut sent = false;
    let mut resp_checked = false;
    let mut tlv_ok = false;
    let mut on_at: Option<Instant> = None;
    let mut killed = false;
    loop {
        match stdout.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => all.extend_from_slice(&buf[..n]),
            Err(_) => break,
        }
        if !sent && find(&all, b"LUMINA-HOSTLINK-READY").is_some() {
            if stdin
                .write_all(TLV_REQ)
                .and_then(|_| stdin.flush())
                .is_err()
            {
                return Err("TLV 请求写入失败".into());
            }
            sent = true;
        }
        if sent && !resp_checked {
            let (rc, tok) = longrun_tlv_check(&all);
            resp_checked = rc;
            tlv_ok = tok;
        }
        if on_at.is_none() && find(&all, b"LUMINA-LONGRUN-B-ON").is_some() {
            on_at = Some(Instant::now());
        }
        if let Some(t0) = on_at {
            if t0.elapsed().as_secs() >= b_secs {
                let _ = Command::new("kill").args(["-9", &pid.to_string()]).output();
                killed = true;
                break;
            }
        }
    }
    // 强杀后残量排空（末段心跳收账——管道 EOF 即止）
    let _ = stdout.read_to_end(&mut all);
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = wd.join();
    let out = child.wait().map_err(|e| format!("wait 失败：{e}"))?;
    let exit = out.code().unwrap_or(-1);

    let mut fails = longrun_boot_fails(&all, tlv_ok, resp_checked);
    if find(&all, b"LUMINA-LONGRUN-B-ON").is_none() {
        fails.push("长稳就绪标记缺失（未进入 Panel B tick 循环）".into());
    }
    if find(&all, b"LUMINA-LONGRUN-B-FAULT").is_some() {
        fails.push("LUMINA-LONGRUN-B-FAULT 在案（tick 交盒/同步失配显形）".into());
    }
    let mut ticks: Vec<u64> = Vec::new();
    for line in all.split(|&b| b == b'\n') {
        if find(line, b"LUMINA-LONGRUN-B tick=").is_some() {
            match longrun_tick_of(line) {
                Some(t) => ticks.push(t),
                None => fails.push("心跳行 tick 解析失败".into()),
            }
        }
    }
    if ticks.len() < 2 {
        fails.push(format!("心跳数 {} < 2", ticks.len()));
    }
    for w in ticks.windows(2) {
        if w[1] <= w[0] {
            fails.push(format!("tick 非单调：{} → {}", w[0], w[1]));
            break;
        }
    }
    if !killed {
        fails.push(format!(
            "未被强杀收束（exit={exit}——内核侧提前退出即异常显形）"
        ));
    }
    let last_tick = ticks.last().copied().unwrap_or(0);
    let fps = if b_secs > 0 {
        last_tick as f64 / b_secs as f64
    } else {
        0.0
    };
    if let Ok(mut f) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_file("S10-longrun-b"))
    {
        let _ = writeln!(
            f,
            "panel_b b_secs={b_secs} heartbeats={} first_tick={:?} last_tick={last_tick} exit={exit} killed={killed} tlv={tlv_ok} fails={}",
            ticks.len(),
            ticks.first(),
            fails.len()
        );
    }
    if !fails.is_empty() {
        let _ = std::fs::write(
            format!("{}/logs/S10-longrun-b-fail.log", build_root()),
            &all,
        );
        return Err(format!("Panel B 失败：{}", fails.join("；")));
    }
    Ok(format!(
        "LUMINA-LONGRUN-B PASS ticks={last_tick} fps={fps:.1} heartbeats={}",
        ticks.len()
    ))
}

/// S10-longrun 实体：双面板顺序执行；返回是否全绿。步序（fail-fast）：
/// 介质三件就位 → 长稳特性 clippy（cfg 面 S6 不可见——boot,longrun 双
/// 特性显式收口）→ 标准内核构建+objcopy → Panel A → 长稳内核构建+
/// objcopy → Panel B（顺序纪律：Panel A 消费标准映像在前，长稳 variant
/// 覆写同一 ELF 路径在后——产物面单一事实源）。
fn longrun_inner() -> bool {
    stage_log_header("S10-longrun");
    let short = std::env::var("LUMINA_LONGRUN_SHORT").is_ok_and(|v| v == "1");
    let (a_def, b_def, c_def) = if short {
        (0, LONGRUN_SHORT_B_SECS, LONGRUN_SHORT_A_CYCLES_MIN)
    } else {
        (LONGRUN_A_SECS, LONGRUN_B_SECS, LONGRUN_A_CYCLES_MIN)
    };
    let (a_secs, b_secs, cycles_min) = match (
        longrun_env_u64("LUMINA_LONGRUN_A_SECS", a_def),
        longrun_env_u64("LUMINA_LONGRUN_B_SECS", b_def),
        longrun_env_u64("LUMINA_LONGRUN_A_CYCLES_MIN", c_def),
    ) {
        (Ok(a), Ok(b), Ok(c)) => (a, b, c),
        (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => {
            eprintln!("[FAIL] S10-longrun：{e}");
            return false;
        }
    };
    println!(
        "[S10-longrun] 口径：Panel A busybox 循环 a_secs={a_secs} cycles_min={cycles_min} / Panel B 1080p tick b_secs={b_secs}{}",
        if short {
            "（短窗实证）"
        } else {
            "（正式口径——24h/72h 门禁记录待真机窗口挂账）"
        }
    );
    // 0) 介质三件就位（S8 同款：双盘重建 + busybox 在位检查，fail-visible）
    let swap = swap_img();
    let disk = disk_img();
    let busybox = busybox_media();
    if let Some(dir) = std::path::Path::new(&swap).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::write(&swap, vec![0u8; 1024 * 1024]).is_err() {
        eprintln!("[FAIL] S10-longrun：swap scratch 盘创建失败：{swap}");
        return false;
    }
    if std::fs::write(&disk, vec![0u8; 1024 * 1024]).is_err() {
        eprintln!("[FAIL] S10-longrun：LFS1 数据盘创建失败：{disk}");
        return false;
    }
    let busybox_ok = std::path::Path::new(&busybox)
        .metadata()
        .map(|m| m.len() > 0)
        .unwrap_or(false);
    if !busybox_ok {
        eprintln!(
            "[FAIL] S10-longrun：busybox 介质缺位：{busybox}（一次性获取：sh scripts/busybox-fetch.sh）"
        );
        return false;
    }
    // 1) 长稳特性面 clippy——cfg(feature="longrun") 代码 S6（boot 单特性）
    //    不可见，双特性显式收口（lint 纪律：特性面同在环）
    if run_logged(
        "S10-longrun",
        "cargo",
        &[
            "clippy",
            "-p",
            "lumina-kernel",
            "--features",
            "boot,longrun",
            "--target",
            "x86_64-unknown-none",
            "--",
            "-D",
            "warnings",
        ],
    ) != Some(0)
    {
        eprintln!("[FAIL] S10-longrun：kernel clippy(boot,longrun) 未过，详见 S10-longrun.log");
        return false;
    }
    // 2) 标准内核构建 + objcopy（Panel A 映像）
    if run_logged(
        "S10-longrun",
        "cargo",
        &[
            "build",
            "-p",
            "lumina-kernel",
            "--features",
            "boot",
            "--release",
            "--target",
            "x86_64-unknown-none",
        ],
    ) != Some(0)
    {
        eprintln!("[FAIL] S10-longrun：标准内核构建失败，详见 S10-longrun.log");
        return false;
    }
    let kelf = kernel_elf();
    let kbin = kernel_bin();
    if run_logged(
        "S10-longrun",
        "objcopy",
        &["-O", "binary", kelf.as_str(), kbin.as_str()],
    ) != Some(0)
    {
        eprintln!("[FAIL] S10-longrun：objcopy 标准映像失败，详见 S10-longrun.log");
        return false;
    }
    // 3) Panel A：busybox boot-cycle 循环
    match longrun_panel_a(kbin.as_str(), a_secs, cycles_min) {
        Ok(line) => println!("{line}"),
        Err(e) => {
            eprintln!("[FAIL] S10-longrun：{e}");
            return false;
        }
    }
    // 4) 长稳内核构建 + objcopy（Panel B 映像）——顺序纪律：Panel A 消费
    //    标准映像在前，长稳 variant 覆写同一 ELF 路径在后
    if run_logged(
        "S10-longrun",
        "cargo",
        &[
            "build",
            "-p",
            "lumina-kernel",
            "--features",
            "boot,longrun",
            "--release",
            "--target",
            "x86_64-unknown-none",
        ],
    ) != Some(0)
    {
        eprintln!("[FAIL] S10-longrun：长稳内核构建失败，详见 S10-longrun.log");
        return false;
    }
    let klong = kernel_longrun_bin();
    if run_logged(
        "S10-longrun",
        "objcopy",
        &["-O", "binary", kelf.as_str(), klong.as_str()],
    ) != Some(0)
    {
        eprintln!("[FAIL] S10-longrun：objcopy 长稳映像失败，详见 S10-longrun.log");
        return false;
    }
    // 5) Panel B：1080p@60 显示 tick 预算窗
    match longrun_panel_b(klong.as_str(), b_secs) {
        Ok(line) => println!("{line}"),
        Err(e) => {
            eprintln!("[FAIL] S10-longrun：{e}");
            return false;
        }
    }
    println!("S10-LONGRUN-OK");
    true
}

/// 汇总报告落盘并追加 devlog（S9）。
fn write_report(results: &[StageResult]) -> std::io::Result<PathBuf> {
    let mut md = String::new();
    let _ = writeln!(md, "# Lumina OS CI 报告（{}）", timestamp());
    let _ = writeln!(md);
    let _ = writeln!(md, "| 阶段 | 结果 | 耗时 ms |");
    let _ = writeln!(md, "|---|---|---|");
    for r in results {
        let _ = writeln!(
            md,
            "| {} | {} | {} |",
            r.name,
            if r.passed { "PASS" } else { "FAIL" },
            r.elapsed_ms
        );
    }
    let passed = results.iter().filter(|r| r.passed).count();
    let _ = writeln!(md);
    let _ = writeln!(
        md,
        "**{passed}/{} 阶段通过**（fail-fast：首个失败即停）",
        results.len()
    );

    let path = PathBuf::from(format!(
        "{}/reports/ci-summary-{}.md",
        build_root(),
        timestamp()
    ));
    std::fs::write(&path, md)?;
    Ok(path)
}

/// 阶段结果汇总行。
fn summarize(results: &[StageResult]) -> String {
    let passed = results.iter().filter(|r| r.passed).count();
    format!(
        "{passed}/{} 阶段通过（fail-fast：首个失败即停）",
        results.len()
    )
}

/// M59 定版轮（编译可用镜像批次）：仓库根推导——由 CARGO_MANIFEST_DIR
/// 相对回溯（<root>/tools/xtask → <root>），任意克隆位置可用。
fn image_repo_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| std::path::PathBuf::from("."))
}

/// M59 定版轮（编译可用镜像批次）：产物根推导——LUMINA_BUILD_DIR 显式
/// 覆盖位 > 克隆位置同级 lumina-build（与 .cargo/config.toml 相对
/// target-dir 同域：产物与源码树分离纪律）。
fn image_build_root() -> String {
    if let Ok(v) = std::env::var("LUMINA_BUILD_DIR") {
        if !v.trim().is_empty() {
            return v;
        }
    }
    image_repo_root()
        .parent()
        .map(|p| format!("{}/lumina-build", p.display()))
        .unwrap_or_else(|| "/tmp/lumina-build".to_string())
}

/// workspace 版本号扫描（[workspace.package] version——image 产物命名域）。
fn workspace_version() -> String {
    let path = image_repo_root().join("Cargo.toml");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return "dev".to_string();
    };
    let mut in_pkg = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_pkg = trimmed == "[workspace.package]";
            continue;
        }
        if !in_pkg {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("version = \"") {
            if let Some(v) = rest.split('"').next() {
                return v.to_string();
            }
        }
    }
    "dev".to_string()
}

/// run-qemu.sh 模板（系统 QEMU 即起——设备拓扑与 S8 冒烟同谱：双 IDE 盘、
/// ich9-ahci 试验盘、virtio-net/e1000 双网卡、nec-usb-xhci 三级集线器链、
/// usb-kbd；multiboot module 四件 initrd 逗号序同谱）。
fn run_qemu_script() -> String {
    r#"#!/bin/sh
# Lumina OS 可执行镜像启动脚本（随 image 包发布）
# 用法：sh run-qemu.sh [额外 qemu 参数]
#   显示窗：默认 -display sdl；无 X 环境用 LUMINA_DISPLAY=none sh run-qemu.sh
#   QEMU  ：默认取 PATH 中 qemu-system-x86_64；自备构建用 LUMINA_QEMU=... 指定
#   控制台：串口即控制台（前台 stdio）；退出 = 关窗口或 Ctrl-C。
set -eu
cd "$(dirname "$0")"
QEMU="${LUMINA_QEMU:-qemu-system-x86_64}"
DISPLAY_MODE="${LUMINA_DISPLAY:-sdl}"

# 首跑即建盘面（与 CI 冒烟同谱：LFS1 数据盘 1 MiB + swap 盘 1 MiB + AHCI 试验盘 4 MiB）
mkdir -p runtime
[ -s runtime/disk.img ] || dd if=/dev/zero of=runtime/disk.img bs=1M count=1
[ -s runtime/swap.img ] || dd if=/dev/zero of=runtime/swap.img bs=1M count=1
[ -s runtime/sata.img ] || dd if=/dev/zero of=runtime/sata.img bs=1M count=4

exec "$QEMU" \
  -kernel lumina-kernel.bin \
  -initrd "initrd/busybox,initrd/busybox-dynamic,initrd/ld-musl-x86_64.so.1,initrd/DejaVuSansMono.ttf" \
  -drive file=runtime/disk.img,format=raw,if=ide,index=1,media=disk \
  -drive file=runtime/swap.img,format=raw,if=ide,index=2,media=disk \
  -device ich9-ahci,id=ahci0 \
  -drive file=runtime/sata.img,format=raw,if=none,id=drvsata,media=disk \
  -device ide-hd,drive=drvsata,bus=ahci0.0,cyls=8192,heads=1,secs=1 \
  -drive file=runtime/sata2.img,format=raw,if=none,id=drvsata2,media=disk \
  -device ide-hd,drive=drvsata2,bus=ahci0.1,cyls=8192,heads=1,secs=1 \
  -m 256M \
  -cpu qemu64,+tsc-deadline \
  -smp 2 \
  -no-reboot \
  -serial stdio \
  -display "$DISPLAY_MODE" \
  -device virtio-net-pci,netdev=n0,disable-legacy=on -netdev user,id=n0 \
  -device e1000,netdev=n1,mac=52:54:00:ab:cd:e1 -netdev user,id=n1 \
  -device nec-usb-xhci,id=xhci0 \
  -device usb-hub,id=hub0 \
  -device usb-kbd,port=1.1 \
  -device usb-hub,id=hub1,port=1.2 \
  -device usb-hub,id=hub2,port=1.2.1 \
  "$@"
"#
    .to_string()
}

/// image 包 README 模板（使用说明 + 验收口径如实标注）。
fn image_readme(ver: &str) -> String {
    format!(
        r#"Lumina OS（曜光系统）可执行镜像包 v{ver}
=============================================

内容
  lumina-kernel.bin   multiboot1 内核映像（objcopy -O binary，32 位可装载）
  initrd/             multiboot module 四件（busybox 静态、busybox-dynamic、
                      ld-musl-x86_64.so.1、DejaVuSansMono.ttf——与 CI 冒烟同谱）
  run-qemu.sh         一键启动脚本
  SHA256SUMS          内核映像与四件介质校验

系统依赖
  qemu-system-x86_64（建议 >= 6.0）；图形窗需 X/SDL。无显示环境：
      LUMINA_DISPLAY=none sh run-qemu.sh
  自备 QEMU 构建：
      LUMINA_QEMU=/path/to/qemu-system-x86_64 sh run-qemu.sh

启动
  sh run-qemu.sh
  预期：串口（前台 stdio）先后出现内核引导横幅与桌面链日志，进入 ash
  交互 shell——串口即是控制台；图形窗为 1080p 显示面（waycomp 合成器）。

盘面说明
  与 CI 冒烟同谱：双 IDE 盘 + ich9-ahci 试验盘 + virtio-net/e1000 双网卡
  （独立 slirp 网段）+ nec-usb-xhci（usb-kbd 挂三级集线器链）。盘面文件
  首跑自动创建于 runtime/，删除即重置。

验收口径（如实标注）
  本包为 QEMU 验收面产物——全部验证在 QEMU 真件模拟层完成；物理真机
  启动与真机窗口批次注入域尚未开验（见仓库 README 挂账区）。
"#
    )
}

/// M59 定版轮（编译可用镜像批次）：`xtask image` 执行体——内核构建（缺位
/// 时按 S7 同谱补跑）→ objcopy 裸映像 → staging（kernel.bin + initrd 四件
/// + run-qemu.sh + README.txt）→ SHA256SUMS → tar.gz 归档。
fn run_image() -> bool {
    let t0 = Instant::now();
    println!("Lumina OS xtask image —— 编译可用镜像一键打包");
    let build = image_build_root();
    let repo = image_repo_root();
    let elf = format!("{build}/target/x86_64-unknown-none/release/lumina-kernel");
    // ① 内核 ELF：缺位则按 S7 同谱构建。
    if !std::path::Path::new(&elf).is_file() {
        println!("[image] 内核 ELF 缺位——按 S7 同谱构建：cargo build -p lumina-kernel --features boot --release --target x86_64-unknown-none");
        let code = run_logged(
            "image-build",
            "cargo",
            &[
                "build",
                "-p",
                "lumina-kernel",
                "--features",
                "boot",
                "--release",
                "--target",
                "x86_64-unknown-none",
            ],
        );
        if code != Some(0) {
            eprintln!("[FAIL] image：内核构建失败，详见 logs/image-build.log");
            return false;
        }
    }
    // ② 真件介质在位检查（busybox 静态 + musl 双件 + 矢量字体——fail-visible）。
    let busybox = format!("{build}/runtime/busybox/busybox");
    let media: [(&str, std::path::PathBuf); 4] = [
        ("busybox", std::path::PathBuf::from(busybox.as_str())),
        (
            "busybox-dynamic",
            repo.join("artifacts/musl/busybox-dynamic"),
        ),
        (
            "ld-musl-x86_64.so.1",
            repo.join("artifacts/musl/ld-musl-x86_64.so.1"),
        ),
        (
            "DejaVuSansMono.ttf",
            repo.join("artifacts/fonts/DejaVuSansMono.ttf"),
        ),
    ];
    for (name, path) in &media {
        let ok = path.metadata().map(|m| m.len() > 0).unwrap_or(false);
        if !ok {
            eprintln!(
                "[FAIL] image：真件介质缺位：{name}：{}（busybox 一次性获取：sh scripts/busybox-fetch.sh；其余在库 artifacts）",
                path.display()
            );
            return false;
        }
        println!("[image] 真件介质在位：{name}");
    }
    // ③ objcopy 产出 32 位可装载裸映像（multiboot1 契约，S8 同谱）。
    let bin = format!("{elf}.bin");
    let code = run_logged(
        "image-pack",
        "objcopy",
        &["-O", "binary", elf.as_str(), bin.as_str()],
    );
    if code != Some(0) {
        eprintln!("[FAIL] image：objcopy 产出映像失败，详见 logs/image-pack.log");
        return false;
    }
    // ④ staging：kernel.bin + initrd 四件 + run-qemu.sh + README.txt。
    let ver = workspace_version();
    let art_dir = format!("{build}/artifacts/image");
    let out = format!("{art_dir}/lumina-os-image-v{ver}");
    let _ = std::fs::remove_dir_all(&out);
    let initrd = format!("{out}/initrd");
    if std::fs::create_dir_all(&initrd).is_err() {
        eprintln!("[FAIL] image：staging 目录创建失败：{initrd}");
        return false;
    }
    let copies: [(&std::path::Path, String); 5] = [
        (
            std::path::Path::new(bin.as_str()),
            format!("{out}/lumina-kernel.bin"),
        ),
        (
            std::path::Path::new(busybox.as_str()),
            format!("{initrd}/busybox"),
        ),
        (media[1].1.as_path(), format!("{initrd}/busybox-dynamic")),
        (
            media[2].1.as_path(),
            format!("{initrd}/ld-musl-x86_64.so.1"),
        ),
        (media[3].1.as_path(), format!("{initrd}/DejaVuSansMono.ttf")),
    ];
    for (src, dst) in &copies {
        if let Err(e) = std::fs::copy(src, dst) {
            eprintln!("[FAIL] image：介质复制失败：{} → {dst}：{e}", src.display());
            return false;
        }
    }
    if std::fs::write(format!("{out}/run-qemu.sh"), run_qemu_script()).is_err() {
        eprintln!("[FAIL] image：run-qemu.sh 写入失败");
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(
            format!("{out}/run-qemu.sh"),
            std::fs::Permissions::from_mode(0o755),
        );
    }
    if std::fs::write(format!("{out}/README.txt"), image_readme(&ver)).is_err() {
        eprintln!("[FAIL] image：README.txt 写入失败");
        return false;
    }
    // ⑤ SHA256SUMS（内核映像 + initrd 四件）。
    let mut sum_cmd = std::process::Command::new("sha256sum");
    sum_cmd
        .arg("lumina-kernel.bin")
        .arg("initrd/busybox")
        .arg("initrd/busybox-dynamic")
        .arg("initrd/ld-musl-x86_64.so.1")
        .arg("initrd/DejaVuSansMono.ttf")
        .current_dir(&out);
    match sum_cmd.output() {
        Ok(o) if o.status.success() => {
            if std::fs::write(format!("{out}/SHA256SUMS"), &o.stdout).is_err() {
                eprintln!("[FAIL] image：SHA256SUMS 写入失败");
                return false;
            }
        }
        Ok(o) => {
            eprintln!(
                "[FAIL] image：sha256sum 失败：{}",
                String::from_utf8_lossy(&o.stderr).trim()
            );
            return false;
        }
        Err(e) => {
            eprintln!("[FAIL] image：sha256sum 调用失败：{e}");
            return false;
        }
    }
    // ⑥ tar.gz 归档（Release 第五资产位）。
    let tar_path = format!("{art_dir}/../lumina-os-image-v{ver}.tar.gz");
    let dir_name = format!("lumina-os-image-v{ver}");
    let code = run_logged(
        "image-pack",
        "tar",
        &[
            "-czf",
            tar_path.as_str(),
            "-C",
            art_dir.as_str(),
            dir_name.as_str(),
        ],
    );
    if code != Some(0) {
        eprintln!("[FAIL] image：tar.gz 归档失败，详见 logs/image-pack.log");
        return false;
    }
    // ⑦ 产物清单。
    println!("[image] 镜像包：{tar_path}");
    println!("[image] 启动：解包后 sh run-qemu.sh（无显示环境 LUMINA_DISPLAY=none）");
    println!("[PASS] image ({} ms)", t0.elapsed().as_millis());
    true
}

/// ISO 工具链用户态闭包根（M66 开工批 ISO 镜像批次）：LUMINA_ISO_CLOSURE
/// 显式覆盖位 > 产物根派生（build_root()/runtime/iso-closure/extracted——
/// scripts/iso-closure.sh 产物落位，与 rebuild-qemu-user.sh QEMU 闭包同谱：
/// apt 下载 + dpkg -x 无 root 可用）。
fn iso_closure_root() -> String {
    if let Ok(v) = std::env::var("LUMINA_ISO_CLOSURE") {
        if !v.trim().is_empty() {
            return v;
        }
    }
    format!("{}/runtime/iso-closure/extracted", build_root())
}

/// PATH 探测（sh -c command -v——无 which 依赖，任意发行版可用）。
fn which(prog: &str) -> Option<String> {
    let out = Command::new("sh")
        .args(["-c", &format!("command -v {prog}")])
        .output()
        .ok()?;
    if out.status.success() {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    } else {
        None
    }
}

/// 候选路径首存在位（ISO 工具链多发行版落位差异域——file 与 dir 双形态，
/// c32_dir 候选为目录域，exists() 判读）。
fn first_existing(paths: &[String]) -> Option<String> {
    paths
        .iter()
        .find(|p| std::path::Path::new(p).exists())
        .cloned()
}

/// boot-test 域（M67 双固件——SeaBIOS BIOS / OVMF UEFI 双域引导实测；
/// 域标签判读域归 smoke_inner_ex ISO 分支——tag 串行随 log 命名）。
enum BootDomain {
    Bios,
    Efi { code: String, vars: Option<String> },
}

/// OVMF 固件发现（闭包 + 系统双域——单件 OVMF.fd 优先，CODE/CODE_4M+VARS
/// 配对次之；VARS 落构建区可写副本随行）。缺位返回 None（boot-test EFI 域
/// 显式 warn 跳过——非静默，闭包回填提示随行）。
fn ovmf_firmware(clos: &str) -> Option<BootDomain> {
    let single = first_existing(&[
        format!("{clos}/usr/OVMF/OVMF.fd"),
        "/usr/OVMF/OVMF.fd".to_string(),
        format!("{clos}/usr/share/OVMF/OVMF.fd"),
        "/usr/share/OVMF/OVMF.fd".to_string(),
        format!("{clos}/usr/share/ovmf/OVMF.fd"),
        "/usr/share/ovmf/OVMF.fd".to_string(),
    ]);
    if let Some(fd) = single {
        return Some(BootDomain::Efi {
            code: fd,
            vars: None,
        });
    }
    for base in [
        format!("{clos}/usr/OVMF"),
        "/usr/OVMF".to_string(),
        format!("{clos}/usr/share/OVMF"),
        "/usr/share/OVMF".to_string(),
        format!("{clos}/usr/share/ovmf"),
        "/usr/share/ovmf".to_string(),
    ] {
        for (c, v) in [
            ("OVMF_CODE_4M.fd", "OVMF_VARS_4M.fd"),
            ("OVMF_CODE.fd", "OVMF_VARS.fd"),
        ] {
            let code = format!("{base}/{c}");
            let vars = format!("{base}/{v}");
            if std::path::Path::new(&code).is_file() && std::path::Path::new(&vars).is_file() {
                return Some(BootDomain::Efi {
                    code,
                    vars: Some(vars),
                });
            }
        }
    }
    None
}

/// ustar 头拼装（grub memdisk 载荷——tar 模块消费域；512 B 扇区序，
/// xtask 零依赖域手写 ustar：头 512 B + 数据 512 B 对齐 + 双零块收尾）。
fn ustar_append(out: &mut Vec<u8>, path: &str, data: &[u8]) {
    let mut h = [0u8; 512];
    let name = path.as_bytes();
    let n = name.len().min(100);
    h[..n].copy_from_slice(&name[..n]);
    h[100..108].copy_from_slice(b"0000644\0");
    h[108..116].copy_from_slice(b"0000000\0");
    h[116..124].copy_from_slice(b"0000000\0");
    let size = format!("{:011o}\0", data.len());
    h[124..136].copy_from_slice(size.as_bytes());
    h[136..148].copy_from_slice(b"00000000000\0");
    h[148..156].copy_from_slice(b"        "); // chksum 占位（空格域）
    h[156] = b'0'; // typeflag：普通文件
    h[257..263].copy_from_slice(b"ustar\0");
    h[263..265].copy_from_slice(b"00");
    let sum: u32 = h.iter().map(|&b| b as u32).sum();
    let chk = format!("{:06o}\0 ", sum);
    h[148..156].copy_from_slice(chk.as_bytes());
    out.extend_from_slice(&h);
    out.extend_from_slice(data);
    let pad = (512 - data.len() % 512) % 512;
    out.resize(out.len() + pad, 0);
    out.extend_from_slice(&[0u8; 1024]); // 终止双零块
}

/// EFI 引导件装配套件（M67——grub-mkimage x86_64-efi + mtools FAT 双件，
/// 系统 PATH + 用户态闭包双面探测；内嵌模块完整性闸逐件 fail-visible）。
struct EfiKit {
    grub_mkimage: String,
    mods_dir: String,
    mformat: String,
    mmd: String,
    mcopy: String,
    clos_prefix: bool,
    clos_lib: String,
}

/// BOOTX64.EFI 内嵌模块清单（memdisk cfg 域全需求——normal 解析 cfg +
/// multiboot 装载内核 + iso9660/fat/search 文件域 + terminal/serial 诊断域
/// 〔terminal_input/terminal_output 命令由 terminal.mod 承载、configfile
/// 命令由 configfile.mod 承载——.mod 真名域，首割揭雷翻账〕；缺一件即
/// grub-mkimage 链失效——完整性闸逐件判读）。
const EFI_MODULES: &[&str] = &[
    "memdisk",
    "tar",
    "iso9660",
    "multiboot",
    "multiboot2",
    "search",
    "search_label",
    "search_fs_file",
    "part_gpt",
    "part_msdos",
    "fat",
    "gzio",
    "all_video",
    "serial",
    "terminal",
    "echo",
    "ls",
    "sleep",
    "reboot",
    "halt",
    "boot",
    "normal",
    "configfile",
];

fn efi_kit(clos: &str) -> Option<EfiKit> {
    let (grub_mkimage, in_clos) = if let Some(p) = which("grub-mkimage") {
        (p, false)
    } else {
        let p = format!("{clos}/usr/bin/grub-mkimage");
        if std::path::Path::new(&p).is_file() {
            (p, true)
        } else {
            return None;
        }
    };
    let mods_dir = first_existing(&[
        format!("{clos}/usr/lib/grub/x86_64-efi"),
        "/usr/lib/grub/x86_64-efi".to_string(),
    ])?;
    // 完整性闸：内嵌模块清单逐件在位（缺件清单 fail-visible——非静默）。
    let missing: Vec<&str> = EFI_MODULES
        .iter()
        .filter(|m| {
            !std::path::Path::new(&mods_dir)
                .join(format!("{m}.mod"))
                .is_file()
        })
        .copied()
        .collect();
    if !missing.is_empty() {
        eprintln!(
            "[iso] EFI 模块完整性闸未过——缺件：{}（mods {}）\n  修复提示：sh scripts/iso-closure.sh（闭包回填 grub-efi-amd64-bin 全谱）",
            missing.join(" "),
            mods_dir
        );
        return None;
    }
    let mformat = which("mformat").or_else(|| {
        let p = format!("{clos}/usr/bin/mformat");
        if std::path::Path::new(&p).is_file() {
            Some(p)
        } else {
            None
        }
    })?;
    let mmd = which("mmd").or_else(|| {
        let p = format!("{clos}/usr/bin/mmd");
        if std::path::Path::new(&p).is_file() {
            Some(p)
        } else {
            None
        }
    })?;
    let mcopy = which("mcopy").or_else(|| {
        let p = format!("{clos}/usr/bin/mcopy");
        if std::path::Path::new(&p).is_file() {
            Some(p)
        } else {
            None
        }
    })?;
    // 闭包域库路径随行（grub-mkimage 链 libdevmapper——闭包域 LD_LIBRARY_PATH
    // 缺位即链断，iso-build 首割揭雷翻账）。
    let clos_lib = if in_clos {
        format!("{clos}/usr/lib/x86_64-linux-gnu:{clos}/lib/x86_64-linux-gnu")
    } else {
        String::new()
    };
    Some(EfiKit {
        grub_mkimage,
        mods_dir,
        mformat,
        mmd,
        mcopy,
        clos_prefix: in_clos,
        clos_lib,
    })
}

/// BOOTX64.EFI 构建体：grub-mkimage -O x86_64-efi + memdisk cfg 内嵌
/// （ustar 手写零依赖域）。cfg = desktop 旗标随行（M67 桌面常驻域——
/// multiboot 内核 + module 四件 = ISOLINUX 同谱序）+ serial 诊断域。
fn build_bootx64(kit: &EfiKit, workdir: &str, out_efi: &str, grub_cfg: &str) -> bool {
    let mut tar_buf = Vec::new();
    ustar_append(&mut tar_buf, "boot/grub/grub.cfg", grub_cfg.as_bytes());
    let memdisk = format!("{workdir}/memdisk-grub.tar");
    if std::fs::write(&memdisk, &tar_buf).is_err() {
        eprintln!("[FAIL] iso：memdisk tar 写盘失败：{memdisk}");
        return false;
    }
    let mut cmd = Command::new(&kit.grub_mkimage);
    if kit.clos_prefix {
        let clos_bin = std::path::Path::new(&kit.grub_mkimage)
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let path_pre = format!("{clos_bin}:{}", std::env::var("PATH").unwrap_or_default());
        cmd.env("PATH", path_pre);
        if !kit.clos_lib.is_empty() {
            cmd.env("LD_LIBRARY_PATH", &kit.clos_lib);
        }
    }
    cmd.args([
        "-O",
        "x86_64-efi",
        "-d",
        kit.mods_dir.as_str(),
        "-o",
        out_efi,
        "-p",
        "(memdisk)/boot/grub",
        "-m",
        memdisk.as_str(),
    ]);
    cmd.args(EFI_MODULES.iter().copied());
    run_logged_cmd("iso-build", &mut cmd) == Some(0)
        && std::path::Path::new(out_efi)
            .metadata()
            .map(|m| m.len() > 0)
            .unwrap_or(false)
}

/// efiboot.img 构建体：FAT ESP 镜像（El Torito EFI 入口 + GPT/ESP USB 域
/// 承载——mtools mformat/mmd/mcopy 用户态域，4 MiB 容量预算）。
/// **M82 笔6 可复现性**：mformat `-N` 确定性卷序列号（缺省随机数域）
/// 与 SOURCE_DATE_EPOCH 显式传递三命令双承载（mtools 4.0.48 时间戳域
/// 完整响应实录——目录项/文件项双时戳 + 卷 ID 全域确定性；双构建零差
/// 异实证）。
fn build_efiboot_img(kit: &EfiKit, bootx64: &str, out_img: &str, epoch: u64) -> bool {
    let _ = std::fs::remove_file(out_img);
    if std::fs::write(out_img, vec![0u8; 4 * 1024 * 1024]).is_err() {
        eprintln!("[FAIL] iso：efiboot.img 写盘失败：{out_img}");
        return false;
    }
    let serial = format!("0x{:08X}", epoch & 0xFFFF_FFFF);
    let mut fmt = Command::new(&kit.mformat);
    fmt.args(["-i", out_img, "-N", &serial, "::"]);
    fmt.env("SOURCE_DATE_EPOCH", epoch.to_string());
    if run_logged_cmd("iso-build", &mut fmt) != Some(0) {
        return false;
    }
    for dir in ["::/EFI", "::/EFI/BOOT"] {
        let mut mmd = Command::new(&kit.mmd);
        mmd.args(["-i", out_img, dir]);
        mmd.env("SOURCE_DATE_EPOCH", epoch.to_string());
        if run_logged_cmd("iso-build", &mut mmd) != Some(0) {
            return false;
        }
    }
    let mut cp = Command::new(&kit.mcopy);
    cp.args(["-i", out_img, bootx64, "::/EFI/BOOT/BOOTX64.EFI"]);
    cp.env("SOURCE_DATE_EPOCH", epoch.to_string());
    run_logged_cmd("iso-build", &mut cp) == Some(0)
}

/// ISO boot-test 执行体（--boot-test，M67 双固件双域）：QEMU -cdrom 无头
/// 引导实测——BIOS（SeaBIOS→El Torito→ISOLINUX→mboot.c32→multiboot1）/
/// UEFI（OVMF→El Torito EFI→GRUB EFI memdisk→multiboot1）双域交接实证。
/// M67 升格 **S8 同谱全复刻**执行体：设备拓扑（IDE 双盘 + AHCI 双盘 +
/// virtio-net + e1000 + xHCI 集线器级联 + usb-mouse）+ QMP 注入臂四拍 +
/// TLV hostlink 车道全谱同域——223 件自检拓扑依赖域（首割揭雷：子集拓扑
/// 域 SMP/net/盘族全灭 + 自检卡死，三阶判据永不达）。判据三阶 =
/// LUMINA-CENSUS（引导链贯通）、LUMINA-BOOTPERF（桌面域抵达）、
/// LUMINA-DESKTOP-BEAT ×2（GUI 活体心跳）。性能/运行参数落
/// logs/iso-bootperf-{bios,efi}.log；串口全文落 logs/iso-boottest-{bios,efi}.log。
fn iso_boot_test(iso_path: &str, domain: &BootDomain) -> bool {
    let qemu = qemu_bin();
    if !std::path::Path::new(&qemu).is_file() {
        eprintln!("[FAIL] iso：QEMU 闭包缺位：{qemu}（sh scripts/env-setup.sh 或 scripts/rebuild-qemu-user.sh 复原）");
        return false;
    }
    // S8 同谱全复刻执行体（统一 harness——smoke_inner_ex ISO 域）。
    smoke_inner_ex(Some(iso_path), Some(domain))
}

/// M67 开工批（ISO 双固件批次，承用户令「修复并完善支持，增加鲁棒性，
/// iso 能完美启动 GUI 并记录启动的性能参数和运行参数并写入 log」）：
/// `xtask iso` 执行体——multiboot1 内核 ISO9660/El Torito 可引导光盘镜像
/// 打包（BIOS + UEFI x64 双引导形态）。构建链：内核 ELF（缺位 S7 同谱
/// 补跑）→ objcopy 裸映像 → ISO staging（boot/lumina-kernel.bin +
/// multiboot module 四件 + ISOLINUX BIOS 域 + GRUB EFI UEFI 域
/// 〔BOOTX64.EFI grub-mkimage memdisk cfg 内嵌 desktop 旗标 +
/// efiboot.img FAT ESP——mtools 用户态域〕）→ xorriso -as mkisofs
/// 单一构建器（BIOS El Torito + EFI El Torito 双入口 + isohybrid-mbr/
/// -gpt-bapdat USB BIOS+UEFI 双引导形态——genisoimage/mkisofs 与
/// grub-mkrescue 两级静默回退退役：实机揭雷 grub-mkrescue BIOS 形态
/// 依赖宿主 grub 模块完整度〔normal.mod 缺失 → rescue 态〕+ EFI 件
/// 缺位零 UEFI 引导件〔「No bootfile found for UEFI!」实录〕）→
/// lumina-os-v{ver}.iso 产物 + .sha256 清单。--boot-test：QEMU -cdrom
/// 双固件引导实测（SeaBIOS BIOS / OVMF UEFI 双域——判据三阶
/// census、BOOTPERF、DESKTOP-BEAT×2 GUI 活体）+ 性能/运行参数落
/// iso-bootperf-{bios,efi}.log。
/// **M82 笔6 ISO 可复现性**——时间戳单一事实源（三级：`SOURCE_DATE_
/// EPOCH` env 显式位〔repro-builds 标准位〕> git HEAD 提交时刻〔同树
/// 同 commit 恒等〕> 固定基线 1798464000 = 2026-12-28 00:00 UTC〔v0.63.0
/// 定版日——git 缺席域兜底〕）。
fn repro_epoch() -> u64 {
    if let Some(v) = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
    {
        return v;
    }
    if let Ok(out) = std::process::Command::new("git")
        .args(["log", "-1", "--format=%ct"])
        .current_dir(workspace_root())
        .output()
    {
        if out.status.success() {
            if let Ok(v) = String::from_utf8_lossy(&out.stdout).trim().parse::<u64>() {
                return v;
            }
        }
    }
    1_798_464_000 // 2026-12-28 00:00 UTC——v0.63.0 定版基线
}

/// **M82 笔6 ISO 可复现性**——staging 树 mtime 归一（`std::fs::copy`
/// 每次刷新 mtime，xorriso `-r -J` 以盘上 mtime 写 ISO9660 目录记录
/// → 同树重建时间戳域漂移；逐文件/逐目录 set_modified 到 epoch 后双
/// 构建逐字节对账成立——子树先行 + 目录后置〔目录 mtime 仅在项增删
/// 时变动的 POSIX 语义——设子项不改父〕）。
fn normalize_tree_mtime(path: &std::path::Path, t: std::time::SystemTime) {
    if path.is_dir() {
        if let Ok(rd) = std::fs::read_dir(path) {
            for e in rd.flatten() {
                normalize_tree_mtime(&e.path(), t);
            }
        }
    }
    if let Ok(f) = std::fs::File::open(path) {
        let _ = f.set_modified(t); // 目录/文件同域（futimens——Linux 域）
    }
}

fn run_iso(boot_test: bool) -> bool {
    let t0 = Instant::now();
    println!("Lumina OS xtask iso —— 可引导 ISO 镜像一键打包");
    let build = build_root();
    // M82 笔6 可复现时间戳域（单一事实源——EFI 介质构建 + staging 归一
    // + xorriso 卷时戳三消费点同源）。
    let epoch = repro_epoch();
    let elf = format!("{build}/target/x86_64-unknown-none/release/lumina-kernel");
    // ① 内核 ELF：缺位则按 S7 同谱构建。
    if !std::path::Path::new(&elf).is_file() {
        println!("[iso] 内核 ELF 缺位——按 S7 同谱构建：cargo build -p lumina-kernel --features boot --release --target x86_64-unknown-none");
        let code = run_logged(
            "iso-build",
            "cargo",
            &[
                "build",
                "-p",
                "lumina-kernel",
                "--features",
                "boot",
                "--release",
                "--target",
                "x86_64-unknown-none",
            ],
        );
        if code != Some(0) {
            eprintln!("[FAIL] iso：内核构建失败，详见 logs/iso-build.log");
            return false;
        }
    }
    // ② 真件介质四件在位（busybox 静态 + musl 双件 + 矢量字体——fail-visible，
    //    image 同谱；ISO 内嵌四件 = multiboot module 0-3 与 QEMU -initrd 同序）。
    let busybox = busybox_media();
    let media: [(&str, String); 4] = [
        ("busybox", busybox.clone()),
        ("busybox-dynamic", musl_dyn_media()),
        ("ld-musl-x86_64.so.1", musl_interp_media()),
        ("DejaVuSansMono.ttf", vecfont_media()),
    ];
    for (name, path) in &media {
        let ok = std::path::Path::new(path)
            .metadata()
            .map(|m| m.len() > 0)
            .unwrap_or(false);
        if !ok {
            eprintln!("[FAIL] iso：真件介质缺位：{name}：{path}（busybox 一次性获取：sh scripts/busybox-fetch.sh；其余在库 artifacts）");
            return false;
        }
        println!("[iso] 真件介质在位：{name}");
    }
    // ③ objcopy 产出 32 位可装载裸映像（multiboot1 契约，S8/image 同谱）。
    let bin = format!("{elf}.bin");
    let code = run_logged(
        "iso-build",
        "objcopy",
        &["-O", "binary", elf.as_str(), bin.as_str()],
    );
    if code != Some(0) {
        eprintln!("[FAIL] iso：objcopy 产出映像失败，详见 logs/iso-build.log");
        return false;
    }
    // ④ ISO 构建器三级探测链判读（系统 PATH + 用户态闭包双域）。
    let clos = iso_closure_root();
    let clos_xorriso = format!("{clos}/usr/bin/xorriso");
    let clos_lib = format!("{clos}/usr/lib/x86_64-linux-gnu:{clos}/lib/x86_64-linux-gnu");
    let isolinux_bin = first_existing(&[
        format!("{clos}/usr/lib/ISOLINUX/isolinux.bin"),
        "/usr/lib/ISOLINUX/isolinux.bin".to_string(),
        "/usr/lib/syslinux/bios/isolinux.bin".to_string(),
    ]);
    let c32_dir = first_existing(&[
        format!("{clos}/usr/lib/syslinux/modules/bios"),
        "/usr/lib/syslinux/modules/bios".to_string(),
        "/usr/lib/syslinux/bios".to_string(),
    ]);
    // ISOLINUX c32 三件完整性（ldlinux + mboot + libcom32——缺一即链失效）。
    let c32_complete = c32_dir.as_deref().is_some_and(|dir| {
        ["ldlinux.c32", "mboot.c32", "libcom32.c32"]
            .iter()
            .all(|f| std::path::Path::new(dir).join(f).is_file())
    });
    let xorriso_path = if let Some(p) = which("xorriso") {
        (p, false) // 系统 xorriso——零环境位
    } else if std::path::Path::new(&clos_xorriso).is_file() {
        (clos_xorriso.clone(), true) // 闭包 xorriso——LD_LIBRARY_PATH 就位
    } else {
        (String::new(), false)
    };
    let xorriso_ok = !xorriso_path.0.is_empty();
    // M67 构建器链收口：xorriso 单一构建器（ISOLINUX BIOS + GRUB EFI
    // UEFI 双域）——genisoimage/mkisofs 与 grub-mkrescue 两级静默回退
    // 退役（实机揭雷：grub-mkrescue BIOS 形态依赖宿主 grub 模块完整度
    // ——normal.mod 缺失即 rescue 态 + EFI 件缺位零 UEFI 引导件）。
    // 缺件即 fail-visible + 闭包自愈提示，零静默降级（鲁棒性闸）。
    if !xorriso_ok {
        eprintln!(
            "[FAIL] iso：xorriso 缺位（系统 PATH 与 ISO 闭包双域皆空）——\n  修复提示：sh scripts/iso-closure.sh（无 root 用户态闭包，与 QEMU 闭包同谱）"
        );
        return false;
    }
    if c32_dir.is_none() || !c32_complete || isolinux_bin.is_none() {
        eprintln!(
            "[FAIL] iso：ISOLINUX 件完整性闸未过（isolinux.bin + ldlinux/mboot/libcom32 三件缺一即 BIOS 链失效）——\n  修复提示：sh scripts/iso-closure.sh（无 root 用户态闭包随行回填）"
        );
        return false;
    }
    let efi = efi_kit(&clos);
    match &efi {
        Some(kit) => println!(
            "[iso] EFI 引导件套件在位：grub-mkimage（{}）+ mods {} + mtools 三件",
            kit.grub_mkimage, kit.mods_dir
        ),
        None => println!(
            "[iso][warn] EFI 套件缺位（grub-mkimage / x86_64-efi 模块 / mtools 任一缺）——本构建 BIOS-only 形态；sh scripts/iso-closure.sh 回填即 UEFI 双域"
        ),
    }
    println!(
        "[iso] 构建器：xorriso -as mkisofs + ISOLINUX（BIOS）{}（LUMINA_ISO_CLOSURE 闭包域随行：{clos}）",
        if efi.is_some() {
            " + GRUB EFI（UEFI）"
        } else {
            ""
        }
    );
    // ⑤ ISO staging：boot/ 内核 + module 四件 + ISOLINUX BIOS 引导器域
    // （module 序 = QEMU -initrd 逗号序同谱：kernel.bin → busybox →
    // busybox-dynamic → ld-musl → DejaVuSansMono.ttf）。
    let ver = workspace_version();
    let art_dir = format!("{build}/artifacts/image");
    let staging = format!("{art_dir}/iso-root");
    let _ = std::fs::remove_dir_all(&staging);
    if std::fs::create_dir_all(format!("{staging}/boot")).is_err() {
        eprintln!("[FAIL] iso：staging 目录创建失败：{staging}");
        return false;
    }
    let mut copies: Vec<(String, String)> = vec![
        (bin.clone(), format!("{staging}/boot/lumina-kernel.bin")),
        // M67 翻账：GRUB `multiboot2` 命令只收 ELF 形态（无 MB1 式 raw
        // +AOUT_KLUDGE 通道——首割揭雷「invalid arch-independent ELF
        // magic」）；内核 ELF 随行落 /boot/lumina-kernel（UEFI GRUB 域
        // 装载域；BIOS 域 mboot.c32 仍取 .bin 零互扰）。
        (elf.clone(), format!("{staging}/boot/lumina-kernel")),
        (busybox.clone(), format!("{staging}/boot/busybox")),
        (musl_dyn_media(), format!("{staging}/boot/busybox-dynamic")),
        (
            musl_interp_media(),
            format!("{staging}/boot/ld-musl-x86_64.so.1"),
        ),
        (
            vecfont_media(),
            format!("{staging}/boot/DejaVuSansMono.ttf"),
        ),
    ];
    // ISOLINUX BIOS 域：isolinux.bin + c32 三件（libutil.c32 在位即随行）。
    let isl_dir = format!("{staging}/boot/isolinux");
    if std::fs::create_dir_all(&isl_dir).is_err() {
        eprintln!("[FAIL] iso：isolinux staging 失败：{isl_dir}");
        return false;
    }
    let Some(isolinux_bin) = isolinux_bin else {
        eprintln!("[FAIL] iso：isolinux.bin 缺位（完整性闸后域异常——闸未收口域回溯）");
        return false;
    };
    let Some(c32_dir) = c32_dir else {
        eprintln!("[FAIL] iso：c32 目录缺位（完整性闸后域异常——闸未收口域回溯）");
        return false;
    };
    copies.push((isolinux_bin.clone(), format!("{isl_dir}/isolinux.bin")));
    for f in ["ldlinux.c32", "mboot.c32", "libcom32.c32", "libutil.c32"] {
        let src = format!("{c32_dir}/{f}");
        if std::path::Path::new(&src).is_file() {
            copies.push((src, format!("{isl_dir}/{f}")));
        }
    }
    for (src, dst) in &copies {
        if let Err(e) = std::fs::copy(src, dst) {
            eprintln!("[FAIL] iso：staging 复制失败：{src} → {dst}：{e}");
            return false;
        }
    }
    let cfg_write = |path: &str, body: &str| -> bool {
        if std::fs::write(path, body).is_err() {
            eprintln!("[FAIL] iso：引导器配置写入失败：{path}");
            false
        } else {
            true
        }
    };
    // BIOS 配置（ISOLINUX）：desktop 旗标随行（M67 桌面常驻域——mboot.c32
    // 首段 = 内核 cmdline；S8/回归域零 cmdline 零扰动）。M69 启动速度产品
    // 域翻案：**缺省 = fastboot（Fast Desktop）+ TIMEOUT 10（1s）**——
    // 承用户令「启动加速到 1s 以内」：菜单等待 1s + 内核 desktop-first
    // 谱 ~0.4s = 总抵达 ~1.5s；全谱自检入口降为可选标签（boot: 提示符
    // 键入 lumina；boot-test harness 串口自动键选同谱）。boot.msg 双入
    // 口说明随行翻案。
    if !cfg_write(
        &format!("{isl_dir}/isolinux.cfg"),
        "SERIAL 0 115200\nDEFAULT fastboot\nPROMPT 1\nTIMEOUT 10\nDISPLAY boot.msg\nLABEL fastboot\n  KERNEL mboot.c32\n  APPEND /boot/lumina-kernel.bin desktop fastboot --- /boot/busybox --- /boot/busybox-dynamic --- /boot/ld-musl-x86_64.so.1 --- /boot/DejaVuSansMono.ttf\nLABEL lumina\n  KERNEL mboot.c32\n  APPEND /boot/lumina-kernel.bin desktop --- /boot/busybox --- /boot/busybox-dynamic --- /boot/ld-musl-x86_64.so.1 --- /boot/DejaVuSansMono.ttf\n",
    ) {
        return false;
    }
    // boot.msg：ISOLINUX 双入口说明（缺省自动走 Fast Desktop——1s 菜单窗）。
    if !cfg_write(
        &format!("{isl_dir}/boot.msg"),
        "\n\n  Lumina OS\n  =========\n\n  Press ENTER or wait 1s : Fast Desktop (skip self-test, desktop in ~1s)\n  Type lumina + ENTER   : full boot (223-item self-test, then desktop)\n\n  boot: \n",
    ) {
        return false;
    }
    // UEFI 配置（GRUB EFI）：memdisk 内嵌 cfg + ISO fs 副本双落位
    // （desktop 旗标随行——search 定根 ISO9660 后 multiboot 装载）。
    // M69 启动速度产品域翻案：**缺省「Lumina OS (Fast Desktop)」**
    //（菜单首项 + default=0 + timeout=1——全谱自检降为第二项；boot-test
    // harness 串口下移+回车选全谱入口）。
    let grub_cfg = "serial --unit=0 --speed=115200\n\
terminal_input serial console\n\
terminal_output serial console\n\
set timeout=1\n\
set default=0\n\
menuentry \"Lumina OS (Fast Desktop)\" {\n  \
search --no-floppy --set=root --file /boot/lumina-kernel.bin\n  \
multiboot2 /boot/lumina-kernel desktop fastboot\n  \
module2 /boot/busybox\n  \
module2 /boot/busybox-dynamic\n  \
module2 /boot/ld-musl-x86_64.so.1\n  \
module2 /boot/DejaVuSansMono.ttf\n\
}\n\
menuentry \"Lumina OS (Full Self-Test)\" {\n  \
search --no-floppy --set=root --file /boot/lumina-kernel.bin\n  \
multiboot2 /boot/lumina-kernel desktop\n  \
module2 /boot/busybox\n  \
module2 /boot/busybox-dynamic\n  \
module2 /boot/ld-musl-x86_64.so.1\n  \
module2 /boot/DejaVuSansMono.ttf\n\
}\n";
    if let Some(kit) = &efi {
        let efi_dir = format!("{staging}/EFI/boot");
        let efi_boot_dir = format!("{staging}/EFI/BOOT");
        let grub_dir = format!("{staging}/boot/grub");
        for d in [&efi_dir, &efi_boot_dir, &grub_dir] {
            if std::fs::create_dir_all(d).is_err() {
                eprintln!("[FAIL] iso：EFI staging 失败：{d}");
                return false;
            }
        }
        // BOOTX64.EFI：grub-mkimage x86_64-efi + memdisk cfg 内嵌。
        let bootx64 = format!("{efi_boot_dir}/BOOTX64.EFI");
        if !build_bootx64(kit, &art_dir, &bootx64, grub_cfg) {
            eprintln!("[FAIL] iso：BOOTX64.EFI 构建失败，详见 logs/iso-build.log");
            return false;
        }
        let bx_size = std::fs::metadata(&bootx64).map(|m| m.len()).unwrap_or(0);
        println!("[iso] EFI 引导件：BOOTX64.EFI（{bx_size} bytes，memdisk cfg 内嵌 desktop 旗标）");
        // efiboot.img：FAT ESP 镜像（El Torito EFI 入口 + GPT/ESP USB 域）。
        let efiboot = format!("{efi_dir}/efiboot.img");
        if !build_efiboot_img(kit, &bootx64, &efiboot, epoch) {
            eprintln!("[FAIL] iso：efiboot.img 构建失败（mtools），详见 logs/iso-build.log");
            return false;
        }
        println!("[iso] EFI 介质：efiboot.img（{efiboot}）");
        // ISO fs 直扫双落位（\EFI\BOOT\BOOTX64.EFI + boot/grub/grub.cfg
        // ——固件直扫域 + rescue 调试域）。
        if !cfg_write(&format!("{efi_boot_dir}/grub.cfg"), grub_cfg) {
            return false;
        }
        if !cfg_write(&format!("{grub_dir}/grub.cfg"), grub_cfg) {
            return false;
        }
    } else {
        // BIOS-only 形态：grub.cfg 副本仍落 boot/grub（EFI 套件回填后
        // 复跑即双域——零静默）。
        let grub_dir = format!("{staging}/boot/grub");
        if std::fs::create_dir_all(&grub_dir).is_err() {
            eprintln!("[FAIL] iso：grub staging 失败");
            return false;
        }
        if !cfg_write(&format!("{grub_dir}/grub.cfg"), grub_cfg) {
            return false;
        }
    }
    // ⑥-0 **M82 笔6 ISO 可复现性**（承 v0.62.0 挂账「xorriso 卷时间戳域
    //     差异 → 同树重建 sha 漂移」）：①staging mtime 归一——std::fs::
    //     copy 每次刷新 mtime，ISO9660 目录记录以盘上 mtime 入卷（-r -J
    //     域）→ 逐文件 set_modified 到 epoch；②SOURCE_DATE_EPOCH 显式
    //     传递 xorriso（卷创建/修改时戳域）——双承载后同树双构建 sha256
    //     逐字节对账成立。epoch 三级事实源：env 显式位 > git HEAD 提交
    //     时刻 > 固定基线（同树同 commit 恒等——repro-builds 标准位）。
    let epoch_time = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(epoch);
    normalize_tree_mtime(std::path::Path::new(&staging), epoch_time);
    println!(
        "[iso] 可复现时间戳域：epoch={epoch}（staging mtime 归一 + SOURCE_DATE_EPOCH 双承载）"
    );
    // ⑥ ISO 构建：xorriso 单一构建器（BIOS El Torito 加 EFI El Torito 双域
    // 随 EFI 套件在位域；isohdpfx 在位即随行 USB BIOS 与 UEFI 双引导形态）。
    let iso_out = format!("{art_dir}/lumina-os-v{ver}.iso");
    let _ = std::fs::remove_file(&iso_out);
    let mut iso_cmd = Command::new(&xorriso_path.0);
    if xorriso_path.1 {
        // 闭包 xorriso——LD_LIBRARY_PATH 就位（系统域零环境位）。
        iso_cmd.env("LD_LIBRARY_PATH", &clos_lib);
    }
    iso_cmd.args(["-as", "mkisofs"]);
    // M82 笔6：可复现时间戳域显式传递（Command 缺省继承环境——显式位
    // 防 env_clear 演化域静默失效；xorriso 1.5.6 卷时戳域消费实录）。
    iso_cmd.env("SOURCE_DATE_EPOCH", epoch.to_string());
    let isohdpfx = first_existing(&[
        format!("{clos}/usr/lib/ISOLINUX/isohdpfx.bin"),
        "/usr/lib/ISOLINUX/isohdpfx.bin".to_string(),
        format!("{c32_dir}/isohdpfx.bin"),
    ]);
    let mut gpt_bap = false;
    if let Some(isohdpfx) = &isohdpfx {
        iso_cmd.args(["-isohybrid-mbr", isohdpfx.as_str()]);
        println!("[iso] isohybrid USB 引导形态随行：{isohdpfx}");
        gpt_bap = efi.is_some();
    }
    iso_cmd.args(["-o", iso_out.as_str(), "-V", "LUMINA_OS", "-r", "-J"]);
    iso_cmd.args([
        "-b",
        "boot/isolinux/isolinux.bin",
        "-c",
        "boot/isolinux/boot.cat",
        "-no-emul-boot",
        "-boot-load-size",
        "4",
        "-boot-info-table",
    ]);
    if efi.is_some() {
        // UEFI El Torito 第二入口（EFI/boot/efiboot.img FAT ESP）+ GPT/ESP
        // USB 域（isohybrid-gpt-bapdat——isohybrid-mbr 随行域专属）。
        iso_cmd.args([
            "-eltorito-alt-boot",
            "-e",
            "EFI/boot/efiboot.img",
            "-no-emul-boot",
        ]);
        if gpt_bap {
            // xorriso 真名域：-isohybrid-gpt-basdat（El Torito EFI 镜像标记
            // GPT Basic Data 分区——USB UEFI 域；BAP 拼写首割揭雷翻账）。
            iso_cmd.arg("-isohybrid-gpt-basdat");
        }
        println!("[iso] UEFI El Torito 随行：EFI/boot/efiboot.img（GPT/ESP USB 域 = {gpt_bap}）");
    }
    iso_cmd.arg(&staging);
    let code = run_logged_cmd("iso-build", &mut iso_cmd);
    if code != Some(0) {
        eprintln!("[FAIL] iso：ISO 构建失败（xorriso -as mkisofs），详见 logs/iso-build.log");
        return false;
    }
    let iso_size = std::fs::metadata(&iso_out).map(|m| m.len()).unwrap_or(0);
    if iso_size == 0 {
        eprintln!("[FAIL] iso：ISO 产物零字节：{iso_out}");
        return false;
    }
    // ⑦ SHA256 清单（.sha256 随行——发布面核验通道）。
    let sum = Command::new("sha256sum").arg(&iso_out).output();
    match sum {
        Ok(o) if o.status.success() => {
            if std::fs::write(format!("{iso_out}.sha256"), &o.stdout).is_err() {
                eprintln!("[FAIL] iso：SHA256 清单写盘失败");
                return false;
            }
            println!(
                "[iso] sha256：{}",
                String::from_utf8_lossy(&o.stdout).trim()
            );
        }
        Ok(o) => {
            eprintln!(
                "[FAIL] iso：sha256sum 失败：{}",
                String::from_utf8_lossy(&o.stderr).trim()
            );
            return false;
        }
        Err(e) => {
            eprintln!("[FAIL] iso：sha256sum 调用失败：{e}");
            return false;
        }
    }
    println!(
        "[iso] 产物：{iso_out}（{} KiB）——CD/DVD 刻录 + USB dd 双引导形态（BIOS + UEFI x64）",
        iso_size / 1024
    );
    // ⑧ --boot-test：QEMU 双固件引导实测（BIOS 与 UEFI 双域——判据三阶
    // census、BOOTPERF、DESKTOP-BEAT×2 GUI 活体）。LUMINA_ISO_BT_DOMAIN
    // 环境位 = bios|efi|both（缺省 both）——残窗轮转运营面分域攻绿位。
    if boot_test {
        let bt_domain = std::env::var("LUMINA_ISO_BT_DOMAIN").unwrap_or_default();
        let want_bios = bt_domain.is_empty() || bt_domain == "both" || bt_domain == "bios";
        let want_efi = bt_domain.is_empty() || bt_domain == "both" || bt_domain == "efi";
        if want_bios && !iso_boot_test(&iso_out, &BootDomain::Bios) {
            return false;
        }
        if want_efi {
            match ovmf_firmware(&clos) {
                Some(fw) => {
                    if !iso_boot_test(&iso_out, &fw) {
                        return false;
                    }
                }
                None => println!(
                    "[iso][warn] OVMF 固件缺位——UEFI 引导实测跳过（sh scripts/iso-closure.sh 回填即双域实测）"
                ),
            }
        }
    }
    println!("[PASS] iso ({} ms)", t0.elapsed().as_millis());
    true
}

/// run_logged 的 Command 已成型变体（iso 构建链——环境位/参数面增量域）。
fn run_logged_cmd(stage: &str, cmd: &mut Command) -> Option<i32> {
    let mut log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_file(stage))
        .ok()?;
    let _ = writeln!(
        log,
        "\n$ {} {:?}",
        cmd.get_program().to_string_lossy(),
        cmd.get_args().collect::<Vec<_>>()
    );
    let out = cmd.output();
    match out {
        Ok(o) => {
            let _ = log.write_all(&o.stdout);
            let _ = log.write_all(&o.stderr);
            o.status.code()
        }
        Err(e) => {
            let _ = writeln!(log, "spawn failed: {e}");
            None
        }
    }
}

fn main() -> ExitCode {
    let cmd = std::env::args().nth(1).unwrap_or_else(|| "ci".into());
    match cmd.as_str() {
        "ci" => {
            println!("Lumina OS xtask ci —— 十一阶段门禁（宿主七阶段 + 内核三阶段 + 报告）");
            let mut results = run_stages(HOST_STAGES);
            if results.iter().all(|r| r.passed) {
                results.push(run_fn_stage("S5b-idl", idl_gate));
            }
            if results.iter().all(|r| r.passed) {
                results.push(run_fn_stage("S5c-lint", lint_gate));
            }
            if results.iter().all(|r| r.passed) {
                results.extend(run_stages(KERNEL_STAGES));
            }
            if results.iter().all(|r| r.passed) {
                results.push(run_smoke());
            }
            let total = HOST_STAGES.len() + 2 + KERNEL_STAGES.len() + 1;
            let all_passed = results.len() == total && results.iter().all(|r| r.passed);
            println!("{}", summarize(&results));
            match write_report(&results) {
                Ok(p) => println!("[S9-report] 报告已写入 {}", p.display()),
                Err(e) => eprintln!("[S9-report] 报告写入失败：{e}"),
            }
            if all_passed {
                println!("CI-OK：全部 {} 阶段通过（含 S9 报告）", total + 1);
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        "smoke" => {
            println!("Lumina OS xtask smoke —— 内核 lint/build + QEMU 裸机自检");
            let mut results = run_stages(KERNEL_STAGES);
            if results.iter().all(|r| r.passed) {
                results.push(run_smoke());
            }
            println!("{}", summarize(&results));
            let total = KERNEL_STAGES.len() + 1;
            if results.len() == total && results.iter().all(|r| r.passed) {
                println!("SMOKE-OK");
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        "check" => {
            let mut results = run_stages(HOST_STAGES);
            if results.iter().all(|r| r.passed) {
                results.push(run_fn_stage("S5b-idl", idl_gate));
            }
            if results.iter().all(|r| r.passed) {
                results.push(run_fn_stage("S5c-lint", lint_gate));
            }
            if results.iter().all(|r| r.passed) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        "test" => {
            stage_log_header("S4-test");
            let t0 = Instant::now();
            // M41-S4F：harbor 测试面串行（--test-threads=1）——errno 面 =
            // 进程级全局 AtomicI32（errno.rs 文档口径），并行测试线程的
            // errno 写入互踩构成固有竞态（本机实录 strtol_overflow_erange
            // 二值翻车：期望 ERANGE(34) 读得 0——他线程 set_errno(0) 落窗）。
            // POSIX errno 语义 = 线程局部，harbor v0 = 进程全局——测试面
            // 与库模型对齐取串行，生产面零改动；workspace 其余套件并行不变。
            let code_harbor = run_logged(
                "S4-test",
                "cargo",
                &["test", "-p", "harbor", "--", "--test-threads=1"],
            );
            let code_rest = run_logged(
                "S4-test",
                "cargo",
                &["test", "--workspace", "--exclude", "harbor"],
            );
            let code = match (code_harbor, code_rest) {
                (Some(0), Some(0)) => Some(0),
                _ => Some(1),
            };
            println!(
                "[{}] cargo test ({} ms)",
                if code == Some(0) { "PASS" } else { "FAIL" },
                t0.elapsed().as_millis()
            );
            if code == Some(0) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        "report" => {
            println!("报告目录：{}/reports", build_root());
            ExitCode::SUCCESS
        }
        "lint" => {
            let violations = lint::run(workspace_root());
            if violations == 0 {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        "idl-gen" => match idl::cmd_gen(workspace_root()) {
            Ok(path) => {
                println!("IDL 生成物已落位：{path}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("[idl-gen] {e}");
                ExitCode::FAILURE
            }
        },
        "idl-check" => match idl::cmd_check(workspace_root()) {
            Ok(()) => {
                println!("IDL 生成物与契约一致（字节级比对通过）");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("[idl-check] {e}");
                ExitCode::FAILURE
            }
        },
        "longrun" => {
            println!(
                "Lumina OS xtask longrun —— S10 长稳双面板（可选阶段，M33-R1：Panel A busybox 循环 / Panel B 1080p@60 显示 tick）"
            );
            let t0 = Instant::now();
            let passed = longrun_inner();
            println!(
                "[{}] S10-longrun ({} ms)",
                if passed { "PASS" } else { "FAIL" },
                t0.elapsed().as_millis()
            );
            if passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        "doctor" => {
            println!(
                "Lumina OS xtask doctor —— 开发环境预检（工具链/QEMU/介质七域体检 + 修复提示）"
            );
            if doctor_inner() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        // M65-ATTRDX（笔151）归因器 DX：离线复核子命令——串口转储直读
        // 分级 + 名单判读 + 逐件证据面（[FAIL] 本体 / 最近前驱 T 标记 /
        // census 夹逼窗），零复跑。--log <path> 显式输入位（缺省
        // S8-serial-fail.log 兜底链）+ --arc 逐轮归档追加位；exit 码：
        // NEW-FAIL/BOOT-CRASH = 1（翻账域），其余 0。
        "attribute" => {
            let mut log_path: Option<String> = None;
            let mut do_arc = false;
            let mut args = std::env::args().skip_while(|a| a != "attribute");
            args.next(); // 消费子命令自身
            while let Some(a) = args.next() {
                match a.as_str() {
                    "--log" => match args.next() {
                        Some(v) => log_path = Some(v),
                        None => {
                            eprintln!("[FAIL] attribute：--log 缺参数");
                            return ExitCode::FAILURE;
                        }
                    },
                    "--arc" => do_arc = true,
                    other => {
                        eprintln!(
                            "[FAIL] attribute：未知参数 {other}（可用：--log <path> / --arc）"
                        );
                        return ExitCode::FAILURE;
                    }
                }
            }
            if attr::cmd_attribute(log_path.as_deref(), do_arc, build_root()) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        "image" => {
            if run_image() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        // M66 开工批 ISO 镜像批次：可引导 ISO9660/El Torito 打包
        // （--boot-test QEMU -cdrom 引导实测——LUMINA-CENSUS 交接判据）。
        "iso" => {
            let boot_test = std::env::args()
                .skip_while(|a| a != "iso")
                .any(|a| a == "--boot-test");
            if run_iso(boot_test) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        other => {
            eprintln!(
                "未知子命令：{other}；可用：ci | smoke | check | test | report | lint | idl-gen | idl-check | longrun | doctor | image | iso | attribute"
            );
            ExitCode::FAILURE
        }
    }
}

/// doctor 环境预检执行体（M59 三线批 DX 批次）：六域逐检 + 修复提示
/// ——① rustc/cargo 版本对齐 rust-toolchain.toml 锁定域（1.99.0）；
/// ② x86_64-unknown-none 目标在位；③ QEMU_BIN 可执行（--version 冒
/// 烟）；④ SeaBIOS/QEMU BIOS 介质双域；⑤ busybox 介质（fetch 脚本提
/// 示）+ 在库真件三件（musl 动态链 + 矢量字体）；⑥ workspace 可达。
/// 全绿发射 LUMINA-DOCTOR-OK 标记（脚本面判定锚）；任一失配打印修复
/// 提示并 LUMINA-DOCTOR-FAIL。
fn doctor_inner() -> bool {
    let mut ok = true;
    let mut check = |name: &str, passed: bool, hint: &str| {
        if passed {
            println!("[PASS] {name}");
        } else {
            ok = false;
            println!("[FAIL] {name}——修复提示：{hint}");
        }
    };
    // ① 工具链版本域。
    let rustc_v = std::process::Command::new("rustc")
        .arg("--version")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let toolchain_ok = rustc_v
        .as_deref()
        .map(|v| v.starts_with("rustc 1.99.0"))
        .unwrap_or(false);
    check(
        "rustc 1.99.0（rust-toolchain.toml 锁定域）",
        toolchain_ok,
        "rustup toolchain install 1.99.0 --component rustfmt --component clippy --target x86_64-unknown-none（或 sh scripts/env-setup.sh 一键复原）",
    );
    // ② none 目标域。
    let targets = std::process::Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
        .ok()
        .map(|o| o.stdout);
    let target_ok = targets
        .as_deref()
        .map(|t| find(t, b"x86_64-unknown-none").is_some())
        .unwrap_or(false);
    check(
        "x86_64-unknown-none 目标",
        target_ok,
        "rustup target add x86_64-unknown-none",
    );
    // ③ QEMU 域。
    let qemu_run = std::process::Command::new(qemu_bin())
        .env("LD_LIBRARY_PATH", qemu_lib())
        .env("QEMU_MODULE_DIR", qemu_module_dir())
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    check(
        "QEMU 用户态闭包（qemu-system-x86_64 --version）",
        qemu_run,
        "sh scripts/env-setup.sh（或 sh scripts/rebuild-qemu-user.sh——apt 闭包下载 + dpkg 解包，产物区 lumina-build/runtime/qemu-root/）",
    );
    // ④ BIOS 介质双域。
    let seabios_ok = std::path::Path::new(&qemu_bios_seabios())
        .join("bios-256k.bin")
        .exists();
    check(
        "SeaBIOS 介质（bios-256k.bin）",
        seabios_ok,
        "sh scripts/env-setup.sh（QEMU 闭包随行——seabios 包解包域）",
    );
    let qbios_ok = std::path::Path::new(&qemu_bios_data()).exists();
    check(
        "QEMU BIOS 数据目录（vgabios 等）",
        qbios_ok,
        "sh scripts/env-setup.sh（QEMU 闭包随行）",
    );
    // ⑤ busybox 介质 + 在库真件三件。
    let busybox_ok = std::path::Path::new(&busybox_media())
        .metadata()
        .map(|m| m.len() > 0)
        .unwrap_or(false);
    check(
        "busybox 静态介质（multiboot module 通道）",
        busybox_ok,
        "sh scripts/busybox-fetch.sh（Alpine busybox-static 一次性获取）",
    );
    for (name, path) in [
        ("busybox-dynamic", musl_dyn_media()),
        ("ld-musl-x86_64.so.1", musl_interp_media()),
        ("DejaVuSansMono.ttf", vecfont_media()),
    ] {
        let in_repo = std::path::Path::new(&path)
            .metadata()
            .map(|m| m.len() > 0)
            .unwrap_or(false);
        check(
            &format!("在库真件：{name}"),
            in_repo,
            "git checkout artifacts/（介质在库随行——缺位即仓库检出残缺）",
        );
    }
    // ⑥ rust-toolchain.toml 域。
    let rt_ok = std::path::Path::new(workspace_root())
        .join("rust-toolchain.toml")
        .exists();
    check(
        "rust-toolchain.toml 锁定文件",
        rt_ok,
        "仓库检出残缺——git checkout rust-toolchain.toml",
    );
    // ⑦ ISO 工具域（M66 随批 + M67 双固件升格——提示域不判 fail：ISO 打包
    //    属可选能力，doctor 必检域语义维持 LUMINA-DOCTOR-OK 不变；缺位时
    //    xtask iso 自身 fail-visible 并给出修复提示。M67 起 BIOS 构建器 =
    //    xorriso 单一事实源（genisoimage/mkisofs/grub-mkrescue 回退退役），
    //    UEFI 域 = grub-mkimage + x86_64-efi 模块 + mtools 三件 + OVMF
    //    固件（boot-test EFI 域承载）——逐件信息行随行）。
    let iso_tool = which("xorriso").is_some()
        || std::path::Path::new(&format!("{}/usr/bin/xorriso", iso_closure_root())).is_file();
    if iso_tool {
        println!("[PASS] ISO 构建器（xorriso——系统/闭包双域任一在位）");
    } else {
        println!("[warn] ISO 构建器缺位——cargo xtask iso 将 fail-visible（修复提示：无 root 域 sh scripts/iso-closure.sh 用户态闭包）");
    }
    let clos = iso_closure_root();
    let efi_bits = which("grub-mkimage").is_some()
        || std::path::Path::new(&format!("{clos}/usr/bin/grub-mkimage")).is_file();
    let efi_mods = first_existing(&[
        format!("{clos}/usr/lib/grub/x86_64-efi"),
        "/usr/lib/grub/x86_64-efi".to_string(),
    ])
    .is_some_and(|d| std::path::Path::new(&d).join("multiboot.mod").is_file());
    let mtools_ok = which("mformat").is_some()
        || std::path::Path::new(&format!("{clos}/usr/bin/mformat")).is_file();
    if efi_bits && efi_mods && mtools_ok {
        println!("[PASS] ISO UEFI 件（grub-mkimage + x86_64-efi 模块 + mtools）");
    } else {
        println!(
            "[warn] ISO UEFI 件缺位（mkimage={} mods={mefi} mtools={mt}）——iso 将落 BIOS-only 形态（sh scripts/iso-closure.sh 回填即双域）",
            efi_bits,
            mefi = efi_mods,
            mt = mtools_ok
        );
    }
    if ovmf_firmware(&clos).is_some() {
        println!("[PASS] OVMF 固件（UEFI boot-test 域承载）");
    } else {
        println!("[warn] OVMF 固件缺位——boot-test UEFI 域跳过（sh scripts/iso-closure.sh 回填）");
    }
    if ok {
        println!("LUMINA-DOCTOR-OK");
    } else {
        println!("LUMINA-DOCTOR-FAIL（逐项按修复提示处理后复检）");
    }
    ok
}
