# Lumina OS v0.53.0 发布说明

**M68 转正批——m67fix 转正 + 单核/多核双域支持 + 启动速度优化（Fast Desktop 入口）**

- 发布日期：2026-12-17
- 前序版本：v0.52.0（tag `v0.52.0`，commit `123b869`；m67fix 增补资产 sha `1c853fcb…`）
- 本轮 tag：`v0.53.0`
- ABI：v0.27 维持（零新号）
- 自检基线：**223/223**（BIOS 域绿轮实录——BOOTPERF 122234ms，ISO sha `0da7c8be…`）；CI 双面板 S8 required **506** + longrun **514**

## 一、转正（承用户令「把 m67fix 转正」）

- **v0.53.0 = m67fix 修复域的转正定版**：M67 修复批（fe2584e：单核 t24 无界挂死根因修复 + 十处等待环预算收口）+ M68 批全部进入本版正式构建；**`lumina-os-v0.53.0.iso` 即正式交付镜像**——v0.52.0 Release 的 `-m67fix` 增补资产退役转正（保留作复现对照，发布页面已标注 superseded）。
- 升版 0.52.0 → 0.53.0（workspace 单事实源；内核横幅/ISO 名同源）。

## 二、单核/多核双域支持（承用户令「支持单核和多核」）

### 1. 桌面解耦（desktop 引导域产品语义翻案）

`desktop` 旗标域（ISO 引导默认）下，census 非全绿**不再拦截桌面**：

- 自检败项逐件可见原貌（`[FAIL]` 行 + `LUMINA-SELFTEST-FAIL n/223` + fail_map_dump
  账单——fail-visible 纪律零妥协），桌面照常入场（`LUMINA-DESKTOP-ON
  mode=resident degraded=true` 标注域）。
- 原「非全绿即 kernel_exit 拒桌面」闸 = 手跑/VMware/单核域桌面永不可达
  （t15 宿主 TLV 驱动依赖 + SMP 族单核必败 + 拓扑设备依赖——域外硬件非产品态
  缺陷）。**绿轮判据面零变化**：xtask 域 SELFTEST-PASS 223/223 独立承载，
  判据语义不变。
- 实录：222/223 轮 `SELFTEST-FAIL 222/223` → `DESKTOP-ON degraded=true` →
  BOOTPERF/RUNTIME/BEAT 全谱照发（桌面可用性与自检纪律分账）。

### 2. 拓扑感知收敛预算（单核域空转收口）

`converge_workers` 统一收敛辅助加 AP 缺位域预算封顶：单核引导（无 AP）时
预算统一压至 300 拍（3s；双核域预算原貌零接触）。原固定预算在单核域 =
纯空转（六超时 1200 拍/件 ×5 + t28 12000 拍合计 ~180s 引导空耗实录）。

### 3. net 族帧等待时基界（撞窗轮空转收口）

net 族 `pulse_rx_pop` 八处 40M 轮裸自旋加 200 拍时基界——撞窗轮实测燃烧
77s/件（t86/t89 画像实录），时基界后 fail-visible 快速收口（绿轮域帧正常
到达零扰）。

### 4. 单核域实录

- **fastboot 通道**：单核桌面抵达 4860ms（BEAT 心跳流活体——见「三、1」）。
- **全谱通道**：t74 管道/busybox 区 LOCK-STALL 死锁首见（sched 锁同核重入
  族——M67 t112 谱同族：LIN-DISPATCH-ERR errno=25 前驱实录；基线 v0.52.0
  对照轮 t211+ 零挂死——时间面漂移谱，独立诊断批次挂账）。**单核用户请走
  Fast Desktop 入口**（本版主路径——不触自检套件即无该死锁面）。
- 多核域（S8 判据域 -smp 2）全谱维持绿轮收口能力。

## 三、启动速度优化（承用户令「优化启动速度」）

### 1. Fast Desktop 双入口（ISO 引导菜单——主交付）

ISO 引导菜单提供两个入口（v0.53.0 起）：

| 入口 | BIOS（ISOLINUX） | UEFI（GRUB） | 行为 |
|---|---|---|---|
| 缺省（Full Self-Test） | 5s 自动引导 | 菜单 3s 自动 | 全谱 223 件自检 + 桌面（发布判据域） |
| Fast Desktop | `boot:` 提示符键入 `fastboot` | 菜单选择 | **跳过自检套件直入桌面** |

- fastboot 通道 = boot-face 最小集（中断/定时器/任务 + vmm/VFS/SVC + IPC
  服务环 + waycomp 合成器 + pmwin 闸 + aux 输入 + fb bring-up/stage）——
  三段初始化显式承接（缺位即挂死的三次首割实录全部翻账收口）。
- **实测：桌面抵达 4860-4880ms**（QEMU TCG 口径，单核/双核同谱；全谱域
  ~136-185s）——**~28 倍加速**。BOOTPERF/RUNTIME/BEAT 判据面原貌；
  `LUMINA-FASTBOOT-ON suite=skipped` 显形标注（零静默）。

### 2. BOOTPROF 逐件耗时台账（启动画像基础设施）

`LUMINA-BOOTPROF total=…ms top=t140:35447,t139:7959,…` 单行 TOP12——
启动优化后续批次的单事实源。本轮画像基线（全谱域）：

```
top=t140:35066, t139:7834, t111:7525, t118:6817, t138:6668, t43:4070,
    t210:3976, t132:2587, t165:2481, t120:2255, t106:2196, t133:1727
```

（定版绿轮实录 total=118267ms——画像逐轮留档 iso-boottest-bios.log）

### 3. t140 settle 半窗化

t140 光标直迁域两处无条件 settle 窗 480 → 240 拍（t133/t135 120 拍 settle
先例域的保守中位）——绿轮 t140 维持 PASS。

### 4. xtask 实测位

- `LUMINA_ISO_SMP=1`：ISO 引导域 -smp 1 拓扑实测位（单核域验证轮用）。
- `LUMINA_ISO_WATCHDOG_SECS`：ISO 引导实测看门狗扩窗位（缺省 480s——
  单核全谱域扩窗验证轮用）。

## 四、实录（沙盒域差异如实记档）

- **宿主门禁 check 七段 7/7 PASS**（S1 fmt / S2 clippy / S3 build / S4
  test 642 例 / S5 doc / S5b idl / S5c lint 零违规）。
- **BIOS 域 ISO boot-test 定版绿轮**：判据三阶 PASS——**SELFTEST-PASS
  223/223 + BOOTPERF boot_ms=122234 + DESKTOP-BEAT×2（verdict 三真）**，
  本件 ISO sha `0da7c8be8341e1e116dfa77e3fd120dba61a57dfd8700ec18e2e48eda8b99205`
  （绿轮判据与本件 sha 逐位绑定）；对照前序 v0.52.0 全谱域 136-138s——
  本版全谱启动提速 ~11%（t140 settle 半窗 + net 族时基界 + 画像基础设施）。
- **批内撞窗轮实录**：同代码批内另有 3 轮 218-222/223——败项 = slirp 外发
  依赖族（net-backpressure-icmp `gw_echo=false` / tcp-loop `ext_syn tx=0` /
  tcp-retx ext 臂）+ ROTATION-POOL 既录残窗（mpmc / input-isr-arm /
  hygiene-batch 逐轮互异），重跑即绿轮收口（撞窗不改码纪律）。
- **环境域根因铁证（非代码回归）**：本沙盒回收后宿主 ICMP 全域封禁
  （`ping: socket: Operation not permitted` + `ping_group_range = 1 0`
  实录）——slirp 网关 ICMP 回声不可达；同代码批间沙盒（回收前）net 族
  全绿（135929ms 轮仅 input-isr-arm 单残窗）；内部回环族恒绿
  （udp-loop/virtio-net-bringup/net-arp-roundtrip PASS 实录）。
- **fastboot 四路实测**：ISO 菜单入口（BIOS `boot:` 键入）4880ms /
  -kernel 直启双核 4860ms / -kernel 直启单核 4860ms / 全服务谱
  （SVC-FBRINGS + WAYCOMP-BOOT + PMWIN-BOOT + AUX-BOOT-EXPLORER +
  FB bringup=ok）全显形。
- **单核域双轨实录**：fastboot 桌面 4860ms 主证；全谱 t74 死锁首见
  （sched 同核重入族——独立诊断批次挂账，基线对照轮 t211+ 零挂死记档）。

## 五、资产清单

| 资产 | 说明 |
|---|---|
| `lumina-os-v0.53.0-src.tar.gz` | 定版树源码包（git archive tag 快照） |
| `lumina-os-v0.53.0-artifacts.tar.gz` | 门禁日志（S1–S5 绿灯实录）+ boot-test 实录 + ci-summary 报告 |
| `RELEASE_NOTES-v0.53.0.md` | 本说明 |
| `SHA256SUMS` | 全资产校验和 |
| `lumina-os-image-v0.53.0.tar.gz` | 编译可用镜像（kernel.bin + initrd 四件 + run-qemu.sh + SHA256SUMS） |
| `lumina-os-v0.53.0.iso` | 可引导 ISO 镜像（13312 KiB，BIOS+UEFI x64 双固件 + **双入口引导菜单**：缺省全谱自检 / Fast Desktop ~5s 直入桌面；单核多核双域可用——桌面入口不再受自检败项拦截） |
| `lumina-os-v0.53.0.iso.sha256` | ISO SHA256 校验单件（随镜像成对交付） |

### 运行口径（VMware/手跑域）

- **处理器 1 核或 2 核均可**（单核推荐 Fast Desktop 入口——全谱自检域单核
  需时较长且 SMP 族单核必败属预期显形）；内存 ≥256M；固件 BIOS/UEFI 均可。
- 桌面不再受自检判据拦截：全谱入口自检败项照常逐件显形后桌面入场
  （`degraded=true`）；Fast Desktop 入口跳过自检直入桌面。
- 光盘刻录 + USB dd 双引导形态维持（isohybrid MBR + GPT ESP）。

## 六、挂账（已知未做）

- 全谱域 top-7 深优（t140 ~35s / t139 ~8s / t111 ~7.5s / t116-t118 ~7s /
  t138 ~6.8s——BOOTPROF 画像在档，后续批次逐件收口）。
- 单核域全谱 t74 死锁独立诊断批次（sched 锁同核重入族——M67 t112 谱同族
  挂账延续；单核桌面可用性已由 Fast Desktop 域覆盖）。
- slirp 外发依赖族在受限网络沙盒的绿轮收口（环境域——ICMP 封禁沙盒
  不可达；标准网络域全绿既录）。
- EFI 域绿轮（承前）+ 物理真机 ISO 引导验证（承前）。
- 残窗族 ROTATION-POOL 名单延续（18 成员既录名单内轮转域维持）。
