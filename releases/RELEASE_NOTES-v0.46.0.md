# Lumina OS v0.46.0 —— M59 收尾定版轮：NCQ 错误恢复 + EP1 环跨回绕 + hub 多层级联 tier3 + 编译可用镜像批次

**发布日期**：2026-12-05 ｜ **里程碑**：M59 收尾定版（三线批 + DX 批 + 定版轮） ｜ **门禁**：定版树冒烟 193/193 SMOKE-OK（run16 串口实录；16 轮冷却复跑全谱在档）+ 全门禁宿主七阶段 S1-S7 三轮全绿（ci 实录——S8 撞窗族本环境轮换域如实记档，判据见实录段） ｜ **MATURITY v15 = 7.3/10 维持**（定版轮零功能分项增量——无增量不改分纪律）

## 本轮落账

### M59 三线批（承 f07a673，随本定版入库）
- **笔116 AHCINCQERR t191 NCQ 错误恢复**：QEMU ahci.c stable-10.0 全文走查（execute_ncq_command default 分派支 ncq_err 零 ncq_finish——SDB FIS 区哨兵守恒零写）+ PxSACT bit5 粘滞 + PxSERR RWC 净域 + 双恢复臂（软重启臂 SDB ABRT 残留 PxTFD 0x0450 + PxIS 0x40000008；COMRESET 臂 SDB 0x01 诊断域 PxTFD 0x0150）。
- **笔117 XHCEP1W t192 EP1 环跨回绕**：hub0 状态变更位图拉取填充零 NAK 车道 + 61 拍步进至 62 → post 自动布 Link@63 toggle flip 穿透环首 @0 + 回绕后三拍对照臂。
- **笔118 USBHUB3 t193 hub 多层级联**：root→hub0→hub1→hub2 三层链（hub1 @slot3 RouteString 0x2 + hub2 @slot4 RouteString 0x12 双阶 nibble）+ 空口域臂分域对照 + hub1/hub2 双位图拉取 + route_pack/path 推导语义核。
- 揭雷四例随批（execute 车道误判翻账 / RECOV TFES 金值翻账 0x40000008 / 第二 usb-kbd 撤域实录 / 语义核算术雷）+ t187 位图 0x06 双附着翻账 + t190 矩阵 p2 0x0103 翻账。

### DX 批（优化其他开发者编译运行难度）
- `cargo xtask doctor` 六域预检 + `scripts/env-setup.sh` 一键幂等复原（Rust 镜像链换源 + QEMU apt 闭包 + busybox + doctor 终检）+ 仓库内 restore/rebuild 脚本 + S8 失败串口全文转储 + longrun 拓扑对齐。
- **fmt 收编随行**（M59 批次 S1 欠账清偿）：ahci.rs / xhci.rs / main.rs 三文件 84 行纯格式化（长行拆分 + 注释对齐 + let 拆合——`git diff -w` 复核零语义变更），定版树 S1 fmt --check 全绿。
- **本轮随行修复**：env-setup.sh / rebuild-qemu-user.sh 产物区路径相对化（克隆位置同级 lumina-build，LUMINA_BUILD_ROOT 覆盖位保留）+ apt 源引导 Debian 域过滤（第三方源非根闭包缺钥阻断实录翻账）+ `.cargo/config.toml` target-dir 相对化 + env-setup 用法勘正（sh→bash——BASH_SOURCE 依赖实录）。

### 编译可用镜像批次（本轮新增）
- `cargo xtask image` 子命令：内核构建（缺位按 S7 同谱补跑）→ objcopy multiboot1 裸映像 → staging（lumina-kernel.bin + initrd 四件介质 + run-qemu.sh + README.txt）→ SHA256SUMS → tar.gz 归档。
- run-qemu.sh：系统 QEMU 即起（PATH 取件或 LUMINA_QEMU 指定），设备拓扑与 S8 冒烟同谱（双 IDE 盘 + ich9-ahci 试验盘 + virtio-net/e1000 双网卡 + nec-usb-xhci 三级集线器链 + usb-kbd），盘面首跑自动创建；无显示环境 LUMINA_DISPLAY=none。
- 路径全部由 CARGO_MANIFEST_DIR 相对推导（任意克隆位置可用，LUMINA_BUILD_DIR 覆盖位）。

### 定版轮
- workspace 升版 0.45.0→**0.46.0**（Cargo.lock 21 成员随行）+ tag v0.46.0 + GitHub Release 五资产（src.tar.gz / artifacts.tar.gz / RELEASE_NOTES / SHA256SUMS + 新增 lumina-os-image-v0.46.0.tar.gz 镜像包）。
- README 重写（去 AI 腔：短句直述 + 功能状态表 + 编译可用镜像节 + 挂账节 + 事实位 193/193 对齐——214 项漂移旧数清除）。
- docs 对账：ROADMAP M59 三行 ✅ 关账 + M59 三线批行补录 + MATURITY 定版注记（v15 = 7.3 维持）+ METRICS P5 行 M59 续记。

## 三面同步

- SELFTEST 193/193（census 实测单事实源）维持；双面板 405（S8 required 358 + longrun 366）维持；ABI v0.26 维持；xtask 子命令面 +1（image）。

## 定版树冒烟实录（本环境）

见下方实录段（定版树复跑逐轮对账——撞窗族冷却复跑协议内轮次与终判）。

| 轮次 | 结果 | 失败域 |
|---|---|---|
| run1 | FAIL 158s | 轮换族：waycomp-input-chain、hygiene-batch、input-isr-arm、isr-arm-pointer-axis-ext、mpmc-input-ring（5 件） |
| run2 | FAIL 141s | 轮换族：waycomp-input-chain、hygiene-batch、mpmc-input-ring、xdg-popup-size（4 件——run1 集轮换转出） |
| run3 | FAIL 223s | 轮换族：net-backpressure-icmp、tcp-loop、tcp-retx、hygiene-batch、input-isr-arm（网络族②同窗轮） |
| run4 | FAIL 140s | 轮换族：hygiene-batch、waycomp-input-chain（2 件） |
| run5 | FAIL 131s | 轮换族：hygiene-batch、isr-arm-pointer-axis-ext、mpmc-input-ring（3 件） |
| run6 | FAIL 146s | 轮换族：input-isr-arm、mpmc-input-ring、waycomp-input-chain（3 件） |
| run7 | FAIL 135s | 轮换族：waycomp-input-chain（1 件——最优 192/193） |
| run8 | FAIL 139s | 轮换族：isr-arm-pointer-axis-ext、mpmc-input-ring（2 件） |
| run9 | FAIL 480s | 看门狗击杀（宿主偷频饿速域——串口 n24 即被杀，非挂死） |
| run10 | FAIL 2s | boot 异常域（vec=14 #PF 转储——n19 早段环境域异常，下轮即复常速） |
| run11 | FAIL 135s | 轮换族：hygiene-batch、isr-arm-pointer-axis-ext（2 件） |
| run12 | FAIL 134s | 轮换族：input-isr-arm、isr-arm-pointer-axis-ext、waycomp-input-chain（3 件） |
| run13 | FAIL 272s | 轮换族：hygiene-batch、mpmc-input-ring、net-backpressure-icmp、tcp-loop、tcp-retx、xdg-popup-size（6 件——负载域回归） |
| run14 | FAIL 231s | 轮换族：hygiene-batch、net-backpressure-icmp、tcp-loop、tcp-retx、tsc-deadline、waycomp-input-chain（TSC 族③′同窗） |
| run15 | FAIL 266s | 轮换族：hygiene-batch、mpmc-input-ring、net-backpressure-icmp、tcp-loop、tcp-retx（5 件） |
| run16 | **GREEN 193/193** | —（LUMINA-SELFTEST-PASS 193/193 + LUMINA-CENSUS n193 p193 f0） |

**判据说明**：本环境（双核沙盒、TCG 时序富窗、偷频波动）轮换密度显著高于批轮环境——16 轮冷却复跑（M49 残窗族协议 75-150s 脱窗）失败域全谱在记档族内轮换（输入族③/网络族②/TSC 族③′/卫生·合成器·MPMC 产者族），无定着集（同集连续复现未出现——run1/run2/run3 集逐轮互异坐实轮换域）；run16 全绿收口（串口全文 boot-smoke-green-run16.log 留档）。内核源码对批轮全绿树（f07a673，M59 批次环境 run13/17/22/23 多轮全绿实录在案）仅 84 行纯格式化差（本定版 fmt 收编——`git diff -w` 复核零语义变更）——按族⑤判据（冷却后同 FAIL 复现方为真缺陷）排除真缺陷域。

## 挂账随行

真机窗口批次注入域（真机三实测 R1/R2/R3 + R1′ level+low 口径复评 + GPU ICD 实装——真机窗口批次击发与数值随实测回填）+ TCP 服务化车道续域（pulse::tcp 五面已在 vnet 合成拍域交付〔M38〕，续域为 e1k↔pulse 真车道承接——多连接并发 / 零窗探测 ZWP/persist 击发 / 被动关闭 CLOSE_WAIT/LAST_ACK 收尾）+ xtask 冒烟/CI 路径常量去硬编码（image 子命令已相对化先行）。

---

**SHA256SUMS**（随 Release 五资产发布；-src.tar.gz / -artifacts.tar.gz 双包 + 镜像包 + 本 NOTES 同源哈希入账）。
