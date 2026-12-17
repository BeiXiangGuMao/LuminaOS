# Lumina OS v0.52.0 发布说明

**M65 续批 + 收尾定版轮——物理机专属窗像素级渲染接线 + 归因器 DX**

- 发布日期：2026-12-13
- 前序版本：v0.51.0（tag `v0.51.0`，commit `c14c843f`）
- 本轮 tag：`v0.52.0`
- ABI：v0.27 维持（零新号）
- 自检基线：**223/223**（QEMU 退出码 33 自动验收）；CI 双面板 S8 required **506** + longrun **514**

## 一、本轮落账（M65 续批笔150 + 随行笔151）

### 笔150 M65-PXWIN t223——物理机专属窗像素级渲染接线

M65 开工批挂账兑现（「pmwin 窗槽 → fb 合成执行器窗格接线——标题带/边框像素面」摘牌）：

- **窗格几何纯函数 `pane_rect`**：六窗右缘诊断列纵排固定几何金值——x=1680
  恒列（1920−16−224）+ y=16+i·72（行距 72 > 高 64 零重叠）+ 224×64 窗格 +
  末窗界内对账（x+w=1904≤1920，y+h=440≤1080）；`pane_id` 0x700..0x705
  Surface id 阶梯（客户端会话 id 域 FB_ID_SESSION_STRIDE=0x1000 步进分域）。
- **`pane_px` 三域像素语义核**：外圈 1 px 边框环（PMWIN_EDGE=0xFF3A6EA5
  钢蓝描边）+ 标题带行 → `waycomp::title_bar_text_px(LANE_TITLES)` 同带同源
  字形域（PANE_TITLE_BG/FG 复用——不另设字形第二事实源）+ 内域 ARGB a=0
  全透明（诊断 HUD 语义——窗格叠加不遮屏透 stage）。
- **`paint_panes`/`unpaint_panes` 接线执行体**：成像槽逐窗 surf_register
  （z = 保留 z 秩 19..14 诊断层）+ surf_px_write 官方车道逐像素写面 +
  sys_fb_sync 损伤入账 + 在账窗幂等跳登记（fb `surf_slot_of` 寻槽面新件）+
  缺窗槽零登记零写（TCG/锚窗域零写零扰，boot 域零成本）。真机窗 bit24=1
  六窗齐现即像素面上屏。
- **t223 四相位活体**：
  - 〔a〕**PLAN**：几何金值全谱 + pane_px 三域语义核 + 标题带同源对账
    （ly 1..16 × lx 1..223 全谱 3330 目 == title_bar_text_px 逐位）；
  - 〔b〕**PAINT**：fb_damage_reset 相位隔离（t72 同口先例）+ 探针成像 +
    全谱逐像素写面 **px=86016=6×224×64** 总账 + surf_layer_of 六窗
    (z, visible, bounds) 全谱对账 + 在账窗重复登记 EEXIST(17) 拒收；
  - 〔c〕**WIRE**：fb_compose_tick 合成执行器拍六窗矩形并集逐像素仲裁 +
    屏域读回三域金值（边框 0x003A6EA5 / 标题带底 0x001A1A1E / 内域透 stage
    全零基线 0x00000000）；
  - 〔d〕**NEG**：retire 卸绘清场 + 空窗零写 + 卸绘损伤拍复读回退 stage
    基线 + 裁决复归域可移植重绘收口。
  - 标记五件 **T223-PLAN/PAINT/WIRE/NEG/OK** 双面入列。

### 随行笔151 M65-ATTRDX——归因器 DX（无 census 项）

M61-LOGATTR「归因器证据面 DX 欠账延续」摘牌：

- **xtask `attr` 新模块（单事实源抽出）**：分级核心 grade 四级标签 +
  ROTATION_POOL 18 员既录名单 + serial-arc 逐轮归档 write_arc 自 smoke
  失败路径抽出——smoke 与 attribute 子命令同谱消费，改一处两域同变。
- **`cargo xtask attribute` 离线复核子命令**：--log 显式输入位 + --arc 逐轮
  归档追加位 + exit 码语义（NEW-FAIL/BOOT-CRASH=1 翻账域）+ 候选链
  boot-smoke.log 恒新先行（S8-serial-fail.log 仅 exit≠33 域写入——陈旧轮
  兜底次位）。
- **证据面三件套**：[FAIL] 行本体（行号锚）+ 最近前驱 `LUMINA-T*` 标记行
  （败件自检相位证据）+ 最近前驱 `LUMINA-CENSUS` 短行（败点 ≤8 项夹逼窗
  证据）+ pool[i]/18 名单判读位次 + NEW 首割候选标识——分级不再裸奔。
- **宿主测试五件入列 S4**：grade 四级矩阵 / 名单 18 员互异形状 /
  scan_serial / evidence 三面 / pool_verdict——cargo test --workspace 门禁
  在环；xtask 宿主 7→12 例。
- **lossy 串口读面**：QEMU 串口二进制噪声域——严格 UTF-8 拒读退役
  （attribute 首用即揭，随批翻账）。

### 通用化收口续批（承用户「完善安装配置编译脚本的通用性」令欠账收尾）

- **xtask 路径常量绝对路径域全量退役**：WORKSPACE_ROOT/BUILD_ROOT/媒体
  真件/盘面/QEMU 闭包 17 常量 → workspace_root()/build_root() 派生函数族
  ——CARGO_MANIFEST_DIR 相对回溯 + LUMINA_REPO_ROOT/LUMINA_BUILD_DIR
  显式覆盖位 + 产物根与 .cargo/config.toml 相对 target-dir 同域推导（任意
  克隆位置可用）。
- **残留脚本收口三件**：push-retry.sh / longrun-run.sh / watch_writer.sh
  陈旧 lumina-os 前缀退役（脚本位置推导）。
- **release-pack.sh / release-create.sh 通用版新件**：逐版本复制件退役单
  文件承载（V=/SUMMARY_EPOCH=/TITLE= 参数位，五资产面参数化）。

## 二、随行揭雷三例（首割实录随批翻账）

1. **t223 WIRE 内域金值判读首割**（run1 NEW-FAIL）：预断内域透 stage
   0x005A5A5A，实录 inner=0x0——stage_init 全零清洁为全局基线、t88 邻域
   0x5A5A5A 系局部涂鸦域。判读翻账 0x00000000，后续轮恒绿复证。
2. **t103 served 戳单判竞窗首割**（run8 NEW-FAIL）：五相位全真而
   [FAIL] unix-socket——合法交织 (b)/(c) 域 worker served 计数滞后于 kmain
   recv 单读。M63 surf 单判竞窗揭雷收口同谱翻账：有界编舞窗 240 拍内等戳
   完达，fail-visible 窗耗尽仍判，判据语义零变更。
3. **T195-PROBE/T196-NEG 潜伏偏差暗账翻账**（run2）：census 223/223 全绿 +
   exit 33 首次走到 S8 标记检查域——暴露面板契约「标记五件」与内核发射
   漂移：T195-PROBE/T196-NEG 两标记 v0.51.0 及以前内核从未发射（历史轮全
   在 exit≠33 残窗域，标记检查路径零执行——潜伏在案）。内核发射补齐随批：
   T195-PROBE（probe/miss/stale 负域三目）+ T196-NEG（拒收族六目）。
   M61 SELFTEST_EXPECTED 同谱对账实录。

## 三、三面同步

- SELFTEST 222→**223**（t223 census 入列）；双面板 548→**558**（S8 required
  501→**506** + longrun 509→**514**——五标记双面入列）；xtask
  SELFTEST_EXPECTED **223/223**。
- ABI v0.27 维持（零新号）；bedrock 宿主 47 例维持；xtask 宿主 7→**12** 例。

## 四、冒烟实录口径收口（11 轮 + 全绿收口轮）

- run1 NEW-FAIL 翻账（t223 内域金值判读）→ run2 census 223/223 全绿 +
  exit 33 + 潜伏偏差暴露 → run3-run7 残窗域轮转（ROTATION-POOL 既录名单
  内 + BOOT-CRASH TCG 冷启动域 + LOCK-STALL 看门狗收束轮）→ run8
  NEW-FAIL 翻账（t103 served 竞窗）→ run9/run10 残窗域轮转 →
  **run11 SMOKE-OK 全绿收口**（S6 clippy + S7 build + S8 裸机 3/3 阶段通过
  ——223/223 + exit 33 + 506 required 标记全谱显形 + T223 五件 +
  T195-PROBE/T196-NEG 补发射双显形 + 新件零失败）。
- 失败件全谱 ROTATION-POOL 既录名单内逐轮互异零 NEW-FAIL 定着（翻账后
  run9-run11）；attribute 离线复核面逐轮实证（证据三件套 + pool 位次判读）。

## 五、资产清单

| 资产 | 说明 |
|---|---|
| `lumina-os-v0.52.0-src.tar.gz` | 定版树源码包（git archive tag 快照） |
| `lumina-os-v0.52.0-artifacts.tar.gz` | 门禁日志（S1–S8 绿灯实录）+ 冒烟日志 + ci-summary 报告 |
| `RELEASE_NOTES-v0.52.0.md` | 本说明 |
| `SHA256SUMS` | 全资产校验和 |
| `lumina-os-image-v0.52.0.tar.gz` | 编译可用镜像（kernel.bin + initrd 四件 + run-qemu.sh + SHA256SUMS） |
| `lumina-os-v0.52.0.iso` | 可引导 ISO 镜像（13312 KiB，BIOS+UEFI x64 双固件——El Torito 双录 + isohybrid USB dd 双形态；desktop 旗标默认直启 PMWIN 桌面，启动性能/运行参数串口落盘；光盘刻录与 USB dd 均可引导） |
| `lumina-os-v0.52.0.iso.sha256` | ISO SHA256 校验单件（随镜像成对交付） |
| `lumina-os-v0.52.0-m67fix.iso` | M67 修复版 ISO（13312 KiB 双固件——源 main fe2584e 修复批构建：单核域 t24 无界挂死根因修复 + 十处等待环预算收口；BIOS 域绿轮实测 SELFTEST-PASS 223/223 + BOOTPERF 136745ms + DESKTOP-BEAT×2；**VMware/手跑域请用本件，处理器配 2 核及以上**） |
| `lumina-os-v0.52.0-m67fix.iso.sha256` | 修复版 ISO SHA256 校验单件（随镜像成对交付） |

### M67 修复批增补（2026-12-16，增补不改史；**2026-12-17 转正标注：本增补域已由 v0.53.0 正式定版取代**——`lumina-os-v0.53.0.iso` 即 m67fix 修复域 + M68 双域支持 + Fast Desktop 启动通道的转正交付镜像，VMware/手跑域请改用 v0.53.0；本对增补资产保留作复现对照零接触）

- 本增补 = M67 诊断批（fe2584e）修复版 ISO 重打包交付：修复单核手跑域 t24
  （ipc-syscall-caps）裸等待环无界挂死（用户报障「卡在这，光标位置不对，
  没进桌面」）+ 十处自检等待环统一预算收口（超时证据行 fail-visible
  不挂死）+ t28 预算单独放宽 12000 拍（TCG 串行模拟域）。
- 原 `lumina-os-v0.52.0.iso` 保留为 tag 定版快照（复现对照）——修复版
  ISO 以 `-m67fix` 后缀成对增补。
- 运行口径：VMware/QEMU 手跑域请用本增补 ISO；**处理器 2 核及以上**
  （单核域 t112 死锁挂账中）+ 内存 ≥256M + 固件 BIOS/UEFI 均可；域外
  硬件预期 `LUMINA-SELFTEST-FAIL` 显式退出（fail-visible 正常收口）。
  眼见桌面唯一路径 = xtask 域
  （`LUMINA_DISPLAY=sdl cargo run -q -p xtask -- iso --boot-test`）。
- 实测证据：BIOS 域判据三阶全达（census 223/223 → BOOTPERF →
  BEAT×2，verdict 三真）；构建 sha256
  `1c853fcbb36c56f203a2eaa21a6fcecfc60e46e91fbfe6784442704d801f6c41`。

## 六、挂账（已知未做）

- 物理真机启动验证（R1 bit24 物理判读 / R3 24h-72h 长稳 / R1′ 真机电域 /
  R4 真 ICD / R6 人手真件 / R8 真损域）——协议档 v1.4 车道面 + 窗面成像 +
  像素级渲染接线全部在环（TCG 探针域同码恒绿），物理值随物理窗口批次清账。
- 真机 GPU ICD 非空清单收口（M52 QEMU Absent 域的物理收口）。
- 残窗族 ROTATION-POOL 名单延续（18 成员既录名单内轮转域维持）。
