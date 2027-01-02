//! attr —— S8 失败归因器（M65-ATTRDX 笔151 DX 批——归因器证据面欠账
//! 摘牌：分级核心/既录名单/逐轮归档从 smoke 失败路径单事实源抽出 +
//! `attribute` 子命令离线复核面 + 逐件证据行提取）。
//!
//! 动机（DX 欠账延续——M61-LOGATTR 随行笔133 四级标签在环而证据面
//! 缺席）：失败轮的归因分级（BOOT-CRASH / ROTATION-POOL / NO-MARKER /
//! NEW-FAIL）只活在 smoke 失败路径内——复跑/审计/事后尸检要重跑 S8
//! 才能拿到分级，且分级行之外零证据（败件为何判轮换域？哪段串口
//! 缺席）。本模块三面收口。其一，单事实源面：分级核心（[`grade`]）与
//! 既录名单（[`ROTATION_POOL`]）以及逐轮归档（[`write_arc`]）自 smoke
//! 失败路径抽出，smoke 与 `attribute` 子命令同谱消费（改一处两域同变）。
//! 其二，离线复核面：`cargo xtask attribute [--log PATH] [--arc]` 把串口
//! 转储（S8-serial-fail.log、boot-smoke.log 或任意归档轮）直读出分级、
//! 名单判读与逐件证据行，零复跑（S8-serial-fail.log 常备转储域即输入
//! 面）；exit 码语义为 NEW-FAIL 或 BOOT-CRASH 返一（首割与引导快败属
//! 翻账域），其余返零（诊断面通过域）。其三，证据面：[`evidence`] 逐
//! 败件提取三件证据，即 [FAIL] 行本体、最近前驱 `LUMINA-T*` 标记行（败
//! 件自检相位证据）与最近前驱 `LUMINA-CENSUS` 短行（败点不超过八项的
//! 夹逼窗证据），分级不再裸奔。
//!
//! 宿主测试：[`grade`]/[`scan_serial`]/[`evidence`]/[`ROTATION_POOL`]
//! 四面 `#[cfg(test)]` 金值矩阵（S4 `cargo test --workspace` 在环——
//! 宿主面 CI 闸随批入列）。

/// 残窗族既录名单（M64-ANNOUNCE 笔147 名单延续 16→18——M74 vecfont-raster
/// 入池 18→19；M82 笔1 入池 19→21〔环境域定性：沙箱回收后 QEMU 闭包
/// 重装 TCG 时序漂移——基线 94579c8 同轮同败实证 + M80/M81 定版域
/// 绿在案 + 笔1 码域（vgpu/dirty）与两员输入域零交叠〕；M82 笔6 入池
/// 21→22〔usb-tablet-ep1-real——QMP 注入时敏单发族：M80 定版批 S8 首轮
/// 单发 + M82 补挂批复跑翻绿在案 + M82 批 c r1 在场/r2-r4 不在场——
/// 逐轮互异判据 + tablet 码域（M74 USB-PTR）与各批码域零交叠〕→
/// 22→23〔cursor-sprite-render-plane——M83 排障批③：t129 compose 计数
/// 时敏单发 + 复跑翻绿 + 基线对照逐轮互异在案〕；轮换
/// 域逐轮互异判据的名单事实源，smoke/attribute 双消费）。
pub const ROTATION_POOL: [&str; 23] = [
    "net-backpressure-icmp",
    "tcp-loop",
    "tcp-retx",
    "waycomp-input-chain",
    "hygiene-batch",
    "producer-priority",
    "mpmc-input-ring",
    "xdg-popup-size",
    "tsc-deadline-recon",
    "input-isr-arm",
    "isr-arm-pointer-axis-ext",
    "wl-shm-fdpass",
    "ipc-bind-runtime",
    "exec-image-surface",
    "input-multiproducer",
    "pointer-axis-frame",
    "elf-service-migration",
    "recon-window-plan",
    // M74 入池（18→19）：vecfont-raster（t163 parse TableMiss——
    // M73 ISO 域轮转谱既见〔f2/f3 五员〕+ M74 S8 域 r7 单发〔同码 6 绿
    // 在先——环境域非定着判据；字体表解析输入域与 M74 码域零交叠〕）。
    "vecfont-raster",
    // M82 笔1 入池（19→21，环境域定性实录）：xhci-irq（t184 NEG
    // sem=1——EHB 丢通知窗竞态域）+ echo-ghost-verdict（t209 NEG
    // reclaim=false——回收放行臂竞态域）。判据：①M80/M81 定版域 S8
    // 绿在案（两员不在既录败件名单 = 当时零显形）②沙箱回收后 QEMU
    // 闭包重装（env-setup epoch 1798353824 域）TCG 时序漂移 → 笔1 树
    // 四轮连续在场 + **基线 94579c8 同轮同败实证**（笔1 码域零交叠
    // 排他归因）③两员均 NEG 段竞态/时敏域（与 M80 usb-tablet-ep1-real
    // 注入时敏单发同谱——真机窗口/环境域挂账谱）。
    "xhci-irq",
    "echo-ghost-verdict",
    // M82 笔6 入池（21→22）：usb-tablet-ep1-real（QMP input-send-event
    // 注入时敏单发族——M80 定版批 S8 首轮单发〔复跑翻绿在案〕+ M82
    // Release 资产补挂批同谱复跑翻绿 + M82 批 c 首轮在场/后三轮不在
    // 场实录；判据：①M80/M81/M82 定版与批次域多轮绿在案 ②注入臂
    // QMP 时序窗竞态域（非码域回归）③tablet EP1 车道码域零交叠）。
    "usb-tablet-ep1-real",
    // M83 排障批③ 入池（22→23）：cursor-sprite-render-plane（t129
    // CHAIN got=204 vs want=140——compose 计数时敏面）。判据：①v0.63/
    // v0.64 双域 boot-test PASS + 定版域 S8 多轮绿在案（不在任何既录
    // 败件名单）②沙箱回收后 QEMU 闭包重装（epoch 1798866729 域）→
    // 批③ r1 在场〔input-isr-arm 伴生单发——池内员〕/ r2 复跑翻绿 +
    // 同会话批③基线对照轮（干净 v0.64.0 树）四败件全池内而 t129 不
    // 在场（逐轮互异）③t129 waycomp 平面/合成计数域与批③ dock 数组
    // /Browser 文本行码域零交叠。与 M82 笔1 xhci-irq 同谱（沙箱回收
    // →QEMU 重装→TCG 漂移环境域，真机窗口挂账谱）。
    "cursor-sprite-render-plane",
];

/// 分级标签（四级——与 M61-LOGATTR 既有 serial-arc 串口径逐字节同谱；
/// smoke-run.sh `grade=` 机判提取面同源）。
pub const GRADE_BOOT_CRASH: &str = "BOOT-CRASH（引导期快败族——轮换域既录同谱）";
pub const GRADE_ROTATION: &str = "ROTATION-POOL（残窗族既录名单内——族⑤判据排除真缺陷）";
pub const GRADE_NO_MARKER: &str = "NO-MARKER（标记缺席域——SELFTEST 行复核）";
pub const GRADE_NEW_FAIL: &str = "NEW-FAIL（新失败件——首割揭雷域，需翻账）";

/// 归因分级核心（M61-LOGATTR 既有判据逐字节同谱——单事实源抽出）：
/// boot_crash 优先（≤2 败件引导期快败族）→ 名单内全包 = 轮换域 →
/// 零败件 = 标记缺席域 → 其余 = 新失败件。
pub fn grade(fails: &[&str], boot_crash: bool) -> &'static str {
    if boot_crash && fails.len() <= 2 {
        GRADE_BOOT_CRASH
    } else if !fails.is_empty() && fails.iter().all(|f| ROTATION_POOL.contains(f)) {
        GRADE_ROTATION
    } else if fails.is_empty() {
        GRADE_NO_MARKER
    } else {
        GRADE_NEW_FAIL
    }
}

/// 串口扫描（[FAIL] 行收集 + 引导快败旗判读——smoke 失败路径同谱）：
/// 返回 (败件名列表, boot_crash)。boot 快败判据 = LUMINA-FAIL-EXIT /
/// vec=14 行在案（fault 面 fail-exit 域）。
pub fn scan_serial(text: &str) -> (Vec<&str>, bool) {
    let mut fails: Vec<&str> = Vec::new();
    let mut boot_crash = false;
    for line in text.lines() {
        if let Some(rest) = line.trim().strip_prefix("[FAIL] ") {
            fails.push(rest.trim());
        }
        if line.contains("LUMINA-FAIL-EXIT") || line.contains("vec=14") {
            boot_crash = true;
        }
    }
    (fails, boot_crash)
}

/// 败件名单判读（证据面——轮换域成员位次 / 新失败件标识）。
pub fn pool_verdict(fail: &str) -> String {
    match ROTATION_POOL.iter().position(|m| *m == fail) {
        Some(i) => format!("pool[{i}]{}", ROTATION_POOL.len()),
        None => "NEW（既录名单外——首割候选）".to_string(),
    }
}

/// 逐件证据行提取（证据面核心）：对每个败件，自串口全文提取——
/// ① [FAIL] 行本体（行号锚）；② 最近前驱 `LUMINA-T` 标记行（败件自检
/// 相位证据——分级判读的可信面）；③ 最近前驱 `LUMINA-CENSUS` 短行
/// （败点 ≤8 项夹逼窗证据——M22-① census 纪律消费）。回传行集
/// （空串口/败件缺席域 = 单行缺席证——零虚构）。
pub fn evidence(text: &str, fails: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for fail in fails {
        out.push(format!("== fail={fail} {} ==", pool_verdict(fail)));
        let mut fail_line: Option<(usize, &str)> = None;
        let mut last_marker: Option<(usize, &str)> = None;
        let mut last_census: Option<(usize, &str)> = None;
        for (idx, line) in text.lines().enumerate() {
            if let Some(rest) = line.trim().strip_prefix("[FAIL] ") {
                if rest.trim() == *fail {
                    // 首个败点名行即锚（report 单发射——无重复域）
                    fail_line = Some((idx, line));
                    break;
                }
            }
            if line.starts_with("LUMINA-T") {
                last_marker = Some((idx, line));
            }
            if line.starts_with("LUMINA-CENSUS") {
                last_census = Some((idx, line));
            }
        }
        match fail_line {
            Some((idx, line)) => {
                out.push(format!("  line={}: {}", idx + 1, line.trim()));
                if let Some((mi, m)) = last_marker {
                    out.push(format!("  证据·相位：line={}: {}", mi + 1, m.trim()));
                } else {
                    out.push("  证据·相位：缺席（前域零标记——boot 期败候选）".to_string());
                }
                if let Some((ci, c)) = last_census {
                    out.push(format!("  证据·夹逼：line={}: {}", ci + 1, c.trim()));
                } else {
                    out.push("  证据·夹逼：缺席（前域零 census 行）".to_string());
                }
            }
            None => {
                out.push("  缺席（串口全文零 [FAIL] 行——归档轮转谱域）".to_string());
            }
        }
    }
    out
}

/// 逐轮归档（单事实源抽出——smoke 失败路径同谱）：serial-arc-{ts}.txt
/// 逐轮文件（epoch 短码唯一名——历史轮次零覆写）+ serial-arc.txt 追加
/// 式索引（每轮一行汇总 + 归档指针）。返回逐轮文件路径。
pub fn write_arc(build_root: &str, grade_label: &str, fails: &[&str], boot_crash: bool) -> String {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let arc_run = format!("{build_root}/logs/serial-arc-{ts}.txt");
    let arc_text = format!(
        "### epoch-{ts}  grade={grade_label}\n### fails: {}\n### boot_crash={boot_crash}\n---\n",
        fails.join(", ")
    );
    let _ = std::fs::write(&arc_run, arc_text.as_bytes());
    let arc = format!("{build_root}/logs/serial-arc.txt");
    let idx_line = format!(
        "epoch-{ts} grade={grade_label} fails={} boot={boot_crash} arc=serial-arc-{ts}.txt\n",
        fails.len()
    );
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&arc)
        .and_then(|mut f| std::io::Write::write_all(&mut f, idx_line.as_bytes()));
    arc_run
}

/// attribute 子命令执行体（离线复核面）：--log 显式串口路径 >
/// LUMINA_ATTR_LOG > 失败转储 S8-serial-fail.log > boot-smoke.log 兜底；
/// --arc 置位即追加逐轮归档。返回 exit 码语义（0 = 非翻账域）。
pub fn cmd_attribute(log_path: Option<&str>, do_arc: bool, build_root: &str) -> bool {
    // 候选链序（首割翻账二例——缺标记域实录随批）：boot-smoke.log 恒新
    // （smoke 每轮「无论成败先落盘」覆写——最新轮事实源）先行；
    // S8-serial-fail.log 仅 exit≠33 域写入（缺标记域留存陈旧轮——兜底
    // 次位）；serial-arc.txt 为索引尾位。
    let candidates: [String; 3] = [
        format!("{build_root}/logs/boot-smoke.log"),
        format!("{build_root}/logs/S8-serial-fail.log"),
        format!("{build_root}/logs/serial-arc.txt"),
    ];
    let chosen: String = log_path
        .map(String::from)
        .or_else(|| {
            std::env::var("LUMINA_ATTR_LOG")
                .ok()
                .filter(|v| !v.is_empty())
        })
        .unwrap_or_else(|| candidates[0].clone());
    // 串口转储读面：字节读 + lossy 解码（QEMU 串口常含引导器/二进制
    // 噪声字节——严格 UTF-8 拒读域退役——首割实录随批翻账：attribute
    // 子命令首用即揭串口非 UTF-8 域）。
    let text = match std::fs::read(&chosen) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(e) => {
            eprintln!("[FAIL] attribute：串口输入不可读：{chosen}：{e}");
            eprintln!("       候选面：{}", candidates.join(" / "));
            eprintln!("       显式位：cargo xtask attribute --log <path>（或 LUMINA_ATTR_LOG）");
            return false;
        }
    };
    let (fails, boot_crash) = scan_serial(&text);
    let grade_label = grade(&fails, boot_crash);
    println!("== Lumina 归因器（M65-ATTRDX 笔151 证据面）==");
    println!("输入：{chosen}（{} B）", text.len());
    println!(
        "分级：{grade_label}（fails={}，boot_crash={boot_crash}）",
        fails.len()
    );
    if fails.is_empty() {
        println!("败件：无（全绿轮 / 标记缺席域——SELFTEST 行复核见分级文案）");
    } else {
        println!("败件名单判读：");
        for f in &fails {
            println!("  - {f} → {}", pool_verdict(f));
        }
    }
    if !fails.is_empty() {
        println!("逐件证据面：");
        for line in evidence(&text, &fails) {
            println!("{line}");
        }
    }
    if do_arc {
        let arc = write_arc(build_root, grade_label, &fails, boot_crash);
        println!("归档：{arc}（serial-arc.txt 索引随行）");
    }
    // exit 语义：翻账域（首割/引导快败）= 1；轮换/缺席/零败 = 0
    !(grade_label == GRADE_NEW_FAIL || grade_label == GRADE_BOOT_CRASH)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERIAL: &str = "\
LUMINA-BOOT-OK
LUMINA-CENSUS n8 p8 f0 ff0 v0x0 r0x0
LUMINA-T112-ARM armed=1
LUMINA-T112-WAKE wake=1
  [PASS] hygiene-batch-phase
  [FAIL] hygiene-batch
LUMINA-CENSUS n16 p15 f1 ff9 v0xffffffff r0x0
LUMINA-FAIL-EXIT code=1
";

    #[test]
    fn grade_matrix_four_labels() {
        // 轮换域：名单内全包
        assert_eq!(grade(&["hygiene-batch", "tcp-loop"], false), GRADE_ROTATION);
        // 引导快败族：boot 旗 + ≤2 败件
        assert_eq!(grade(&["mpmc-input-ring"], true), GRADE_BOOT_CRASH);
        // 新失败件：名单外
        assert_eq!(grade(&["brand-new-item"], false), GRADE_NEW_FAIL);
        // 混域：名单内外并存 = NEW-FAIL（all 闸）
        assert_eq!(
            grade(&["tcp-loop", "brand-new-item"], false),
            GRADE_NEW_FAIL
        );
        // 标记缺席域：零败件
        assert_eq!(grade(&[], false), GRADE_NO_MARKER);
        // boot 旗 + 3 败件 = 非快败族（>2 界外）→ 名单内 = ROTATION
        assert_eq!(
            grade(&["tcp-loop", "tcp-retx", "hygiene-batch"], true),
            GRADE_ROTATION
        );
    }

    #[test]
    fn rotation_pool_shape() {
        // M83 批③ cursor-sprite-render-plane 入池 22→23 随行（批③漏更断言
        // ——M84 批④补齐）。
        assert_eq!(ROTATION_POOL.len(), 23);
        let mut sorted = ROTATION_POOL;
        sorted.sort_unstable();
        let uniq = sorted.windows(2).all(|w| w[0] != w[1]);
        assert!(uniq, "名单成员须互异（轮换域名单纪律）");
        assert!(ROTATION_POOL.iter().all(|m| !m.is_empty()));
    }

    #[test]
    fn scan_serial_fails_and_boot() {
        let (fails, boot) = scan_serial(SERIAL);
        assert_eq!(fails, ["hygiene-batch"]);
        assert!(boot); // LUMINA-FAIL-EXIT 在案
    }

    #[test]
    fn evidence_three_plane() {
        let (fails, _) = scan_serial(SERIAL);
        let ev = evidence(SERIAL, &fails);
        let joined = ev.join("\n");
        assert!(joined.contains("fail=hygiene-batch pool[4]23"));
        assert!(joined.contains("[FAIL] hygiene-batch")); // ①本体
        assert!(joined.contains("LUMINA-T112-WAKE")); // ②最近前驱标记
        assert!(joined.contains("LUMINA-CENSUS n8")); // ③夹逼窗
                                                      // 缺席域：名单外败件零 [FAIL] 行 → 单行缺席证（零虚构）
        let ev2 = evidence(SERIAL, &["not-in-log"]);
        assert!(ev2.join("\n").contains("缺席"));
    }

    #[test]
    fn pool_verdict_new_candidate() {
        assert_eq!(
            pool_verdict("brand-new-item"),
            "NEW（既录名单外——首割候选）"
        );
        assert_eq!(pool_verdict("tcp-loop"), "pool[1]23");
    }
}
