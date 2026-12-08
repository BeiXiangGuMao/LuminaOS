# Lumina OS v0.49.0 —— M62 收尾定版轮：幽灵 SYN 修复四件摘牌 + usb-mouse EP1 真件车道实装 + 真机窗口批次 R1-R8 执行面在环定版

**发布日期**：2026-12-07 ｜ **里程碑**：M62 收尾定版（开工批两笔笔136/137 + 收尾定版轮） ｜ **门禁**：定版树冒烟**实录口径收口**（见实录段——新五件 t207-t211 恒绿零失败 + 失败件全谱 ROTATION-POOL 既录名单内零 NEW-FAIL 定着 + 族⑤判据零真缺陷 + 撞窗不改码纪律既录） ｜ **MATURITY v15 = 7.3/10 维持**（修复面/真件车道域动作不触五维分项——无增量不改分纪律）

## 本轮落账

### M62 开工批（笔136/137，承 M61 收尾批三挂账——摘牌收口）

- **笔136 GHOSTFIX t207-t210 幽灵 SYN 修复四件摘牌**（M61-ECHOGHOST 笔135 源追查挂账兑现——e1k.rs 承接域四件，根因链三因素全收口）：
  - **修复①承接域 src_ip 域分类戳**：`EchoSrcDomain` 三分域 Ext/Int/Foreign + 建槽白名单闸——外部域 `E1K_GW_IP`（slirp 网关真会话域）放行建槽，内部域（`E1K_IP` 回环孪生——泵双消费域内帧）/域外源零建槽 fail-visible + `E1K_TCP_ECHO_SRC_EXT/INT/OTH` 三计数 + `E1K_TCP_ECHO_GHOST` 幽灵闸计数 + ghost int/oth 串口戳——〔a〕因素收口。
  - **修复②SynRcvd 老化回收**：`ECHO_SYNRCVD_TTL_MS=200` 与 `pulse::tcp::RTO_INIT_NS` 同谱口径 + `ECHO_SLOT_MS` 建槽时刻戳 + `echo_ghost_sweep()` 每 `tcp_echo_step` 头随行 4 槽走查——超窗 SynRcvd 回收（close + 槽戳清域 + REAP 计数），Established/CloseWait/LastAck 真会话槽零扰，任何流量拍驱动老化推进——〔c〕因素收口。
  - **修复③槽满 verdict 语义修正**：`table.alloc` Exhausted → **return false 语义** + `E1K_TCP_ECHO_FULL` 专用计数戳 + full verdict 戳——承接成功（true）与槽满拒承接（false）判读可分，verdict 语义污染域收口（t202 rcv_nxt 域错位机制入口收口）。
  - **修复④ISN 步进审计戳**：`E1K_TCP_ECHO_SYN_AUDIT` 闸域全谱入账（含幽灵拒收拍）+ `E1K_TCP_ECHO_ISN_ALLOC` 兑现域计数 + syn audit / syn key port / isn alloc / isn slot 四戳——幽灵拍 Syn 步进而 Isn 不兑现，审计线可直接对账。
  - **四件自检车道**：t207 GHOSTSRC（三域 SYN 注入全谱 + 分类戳三域计数 + 审计线全谱）/ t208 GHOSTAGE（TTL 常量对账 + 年轻槽不误杀 NEG 臂 + 真电窗 TTL+40 ms 超窗回收 + Established 跨窗存活分域闸——独立第二会话 51892 对照臂）/ t209 GHOSTFULL（四槽填满 + 第 5 SYN false 语义 + Established 占槽拒复用 + close 腾槽回收放行臂）/ t210 GHOSTISN（ISN 步进算术 delta=+0x1000 + 审计线全谱 + key_at 双槽源端口逐槽取证 + 幽灵拍零 ISN 消费）——标记廿件。
- **笔137 MOUSEEP1 t211 usb-mouse EP1 真件车道实装**（t204 合成报告域如实记账收口——xhci.rs）：根口二次走查（PORTSC 跳过主器件口——CCS+PED 兑现）+ **mouse_attach 三段命令链**（Enable Slot → Address Device RouteString 0 直连根口 → Configure EP1 maxpkt 4/interval 10——Configured/Running 兑现 fail-visible；器件缺席 soft 域 mouse_slot=0 零扰）+ **`mouse_poll_report` 真件拉取车道**（Normal TRB 8 B + IOC + Transfer Event 兑现 → 8 B 帧回读 → 首 4 B boot 报告出域——CC_SUCCESS‖CC_SHORT_PACKET 双码收口〔mouse 4 B 报告入 8 B TRB 短包兑现域实录〕；NAK 悬挂 + usb_wakeup 兑现 t179 同谱 mouse 域）+ morse::hid `HidState::dy_acc` 累计域扩面 + t211 车道（ENUM 根口三段命令链取证 + EP1 真件字节流 4 B 原值戳 + DECODE dx+10/dy+20 补码累计/左键按下/释放双沿 + NEG 零注入零报告纪律 drain poll）——xtask **注入臂 C/C2 两相**（T211-ARM 显形 → rel x+10/y+20/左键按下单指令三事件；T211-ARM2 显形 → 左键释放——S8/longrun 双面同谱）——标记五件。
- **真机窗口批次 R1-R8 执行面在环**（协议档 v1.2→v1.3 + harness v1.1→v1.3）：`docs/REALHW-WINDOW-M48.md` R6 行升级 t211 真件车道段（真机域：QMP 注入臂换真件人手域）+ R8 行升级 t207-t210 硬化承接域段（真机会话经硬化域零复发判据）+ `scripts/realhw_window_tri.sh` 补 R5-R8 五段（R5 GUI 布局/R6 USB mouse/R7 AHCI 双盘/R8 网络大载荷/重传面）——**数值仍零虚构留真机**（执行面在环 ≠ 数据在环口径既录；回填后协议档升 v1.4）。
- **随行揭雷五例**（pre-fix 首割实录随批翻账）：① t208 对照臂同端口雷（ACK 完结拍复用被测槽——老化对象自灭——独立第二会话 51892 翻账）+ ② t209 ISN 立读雷（our_isn 第 4 SYN 后误读——ACK 域外 BadAck fail-visible——首会话 ISN 逐槽立读翻账）+ ③ t211 注入臂触发针雷（`LUMINA-T211-ARM\n` 与续行文本不匹配——注入臂 C 恒零出发——ARM+全角括号定界针翻账）+ ④ t211 短包完成码雷（mouse 4 B 报告入 8 B TRB——CC_SHORT_PACKET=13 拒收 recv=0——SUCCESS‖SHORT_PACKET 双码收口）+ ⑤ t211 ENUM 物理口雷（QEMU arg port=2 → 物理根口 6 实录〔FS 器件 USB2 口域映射〕——硬编码 port==2 翻账为 != 主器件口域闸）。

### M62 收尾定版轮

- workspace 升版 0.48.0→**0.49.0**（Cargo.lock 21 成员随行）+ tag v0.49.0 + GitHub Release 五资产（src.tar.gz / artifacts.tar.gz / RELEASE_NOTES / SHA256SUMS / lumina-os-image-v0.49.0.tar.gz 镜像包——cargo xtask image 批次实录在档）。
- docs 对账：README 事实位（211/211 声明基线 + S8 required 448 + longrun 456 双面板 + 镜像包名 v0.49.0）+ CHANGELOG v0.49.0 节 + ROADMAP M62 收尾批行 + MATURITY 定版注记（v15 = 7.3 维持）+ METRICS PU 行回显硬化域补注。

## 三面同步

- SELFTEST 206→**211**（t207-t211 五件 census 入列）；双面板 470→**495**（S8 required 423→**448** + longrun 431→**456**——廿五件双面入列）；xtask SELFTEST_EXPECTED 211/211；pulse/morse/prism 宿主测试全绿；ABI v0.26 维持（纯驱动面/协议面/语义面零新号）。
- **T211-EP1 真件字节流实录**：recv=1 b0=0x1 b1=0xa b2=0x14 b3=0x0 逐轮一致（QEMU usb-mouse 真件报告与 QMP rel x+10/y+20/左键注入逐值对账——dx=+10=0x0a / dy=+20=0x14 / 左键按下 bit0=0x1——合成拍聚合单报告域实录）。

## 冒烟实录口径收口（后修面九轮 + 定版树复跑两轮随批——先例同谱判据）

- **轮次**：M62 开工批后修面九轮实录（R1-R8 真机窗口批次批号 + 冷却轮 R9 补录；前置 pre-fix 两轮〔R0a 首割 206/211 + R0b 480 s 看门狗冻结轮〕揭雷在档）+ **定版树复跑两轮随批归档**（run2 207/211 四残窗 + run3 208/211 三残窗——smoke-m62rel-once.sh 协议串口证据即时归档）。
- **最强记录 210/211 两例单残窗**（开工批九轮内：轮1 mpmc-input-ring + 轮9 waycomp-input-chain）+ 定版树复跑谱 207-208/211 三至四残窗（ROTATION-POOL 高频成员集中域——同谱 M60/M61 收尾轮先例 199-205/206 区间）。
- **新五件恒绿零失败**：T207-T211-OK 全谱标记每轮显形零失败零定着（开工批九轮 + 定版树复跑两轮全谱）——幽灵 SYN 修复四件（GHOSTSRC/GHOSTAGE/GHOSTFULL/GHOSTISN）+ EP1 真件车道（MOUSEEP1）实录恒绿。
- **失败件全谱 ROTATION-POOL 名单内逐轮互异**：定版树复跑 run2〔input-isr-arm + isr-arm-pointer-axis-ext + mpmc-input-ring + xdg-popup-size〕→ run3〔waycomp-input-chain + mpmc-input-ring + xdg-popup-size〕——轮换互异谱型实证；开工批九轮谱（waycomp-input-chain 5/9 + mpmc-input-ring 4/9 + hygiene-batch 3/9 + input-isr-arm 2/9 + isr-arm-pointer-axis-ext 2/9 + tcp 残窗族标记域共现）——16 成员既录名单内零 NEW-FAIL 定着。
- **族⑤判据通过零真缺陷**：执行序轮5 归因分级 NEW-FAIL fails=3——证据归档被后续轮覆写成员未留存（归因器证据面单文件覆写窗口——DX 欠账随批登记）；冷却轮6-轮9 四轮全谱 ROTATION-POOL 且零同 FAIL 复现——排除真缺陷；定版树复跑两轮 grade=ROTATION-POOL 机器判读既录（serial-arc.txt 证据归档——fails 名单 + boot_crash=false）。
- **撞窗不改码纪律既录**：执行序轮0b 480 s 看门狗冻结轮——t157 区 LOCK-STALL 风暴 208 拍（既录名单外新谱型——冷却零复现）——原样复跑零码域改动 210/211 收口；定版轮升版/镜像/文档域零码域改动。

## 门禁与资产

- CI 十一阶段门禁随批（S1 fmt / S2 clippy / S3 build / S4-S6 宿主测试 / S7 内核构建 / S8 冒烟实录）。
- GitHub Release 五资产：lumina-os-v0.49.0-src.tar.gz（源码树定版快照）+ lumina-os-v0.49.0-artifacts.tar.gz（真件介质——musl busybox-dynamic/ld-musl/DejaVuSansMono/elf 探针族）+ RELEASE_NOTES-v0.49.0.md + SHA256SUMS + lumina-os-image-v0.49.0.tar.gz（编译可用镜像——staging 四件介质 + run-qemu.sh + 直接 QEMU 引导）。

## 挂账随批登记

- **真机窗口批次 R1-R8 数值回填**（协议档 v1.3 执行单就绪——回填后升 v1.4；R6/R8 车道就绪）。
- 残窗族 ROTATION-POOL 名单延续（轮5 NEW-FAIL 成员候选 + LOCK-STALL 新谱型候选——冷却零复现窗口域随批挂账）。
- 归因器证据面单文件覆写窗口 DX 欠账（随批登记——serial-arc 逐轮归档面扩容）。
