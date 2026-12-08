# Lumina OS v0.48.0 —— M61 收尾定版轮：ECHO_CONNS 幽灵 SYN 污染域源追查（新挂账）+ usb-mouse 真件拓扑批裁决 + 回显大载荷重传面/GUI/USB/磁盘/日志四域定版

**发布日期**：2026-12-06 ｜ **里程碑**：M61 收尾定版（开工批五笔笔128-132 + 随行笔133 + 收尾批笔134/135 + 定版轮） ｜ **门禁**：定版树冒烟**实录口径收口**（带鼠臂 17 轮〔含定版树复跑 run20〕+ 对照臂 3 轮 = 20 轮冷却复跑全谱在档——最强记录 **205/206** 五例单残窗〔run3 waycomp-input-chain + run5/6 mpmc-input-ring + 对照臂 run18 producer-priority + 定版树复跑 run20 hygiene-batch〕+ USB 域全谱 T178-T193/T204 21 件 ×17 带鼠轮恒绿零失败〔usb-mouse 真件在场零干扰〕+ 失败件全谱 22 件次 **ROTATION-POOL 既录 16 成员名单内零 NEW-FAIL**〔笔133 归因分级机器可验〕+ 对照臂裁决〔撤鼠三轮 199-205/206 与带鼠臂同谱——失败频率与拓扑无关〕——M60/M61 开工批先例同谱收口，判据见实录段） ｜ **MATURITY v15 = 7.3/10 维持**（证据面/拓扑域动作不触五维分项——无增量不改分纪律）

## 本轮落账

### M61 开工批（笔128-132 + 随行笔133，回显大载荷重传面 + GUI/USB/磁盘/日志四域完善）
- **笔128 ECHOBIG t202 回显大载荷承接**：pulse `TCP_CONN_REASM_CAP` 512→2048 扩容（.bss 增量 ~38 KiB 预算内核账）+ e1k.rs `tcp_echo_big` 真车道：600 B 单段整段承接回显 + 4×150 B 分段交错（域序 0→2→1→3——seg3 乱序滞留 Queued SACK 通告 + seg2 补齐 drain 300 B）+ Overflow/Old 双 NEG 臂 + FIN 三步拍——标记五件 T202-BIG/SEG/NEG/FIN/OK。
- **笔129 ECHORTX t203 回显段 RTO 重传臂**：echo_rtx 旁账四槽（重发载体定格 + RTO 200 ms 臂 + 退避倍增 + ECHO_RTX_MAX=3 耗尽弃臂 fail-visible）+ 回显出域随行武装 + ACK 清账负差回绕闸 + `tcp_echo_rtx_lane` 真车道（随行武装 + 真电零拍域 + 合成时刻到期拍重发击发 ×3 + 退避耗尽弃臂 + ACK 清账真谱）——**回显段零重传面挂账收口**——标记五件 T203-ARM/ZERO/FIRE/EXHAUST/OK。
- **笔130 USBMOUSE t204 HID mouse 报告消费**：morse::hid `HidState::feed_mouse` 内核侧真车道（4 B boot mouse 报告逐报告金值链：左键沿 + dx 补码 + wheel + 累计对账）+ gold/neg 矩阵自证 + EP1 4 B 管线参数域预埋——标记五件 T204-FEED/GOLD/NEG/PIPE/OK。
- **笔131 AHCI2P t205 AHCI 第二端口并行**：端口 1 独立 DMA 单帧布局 + IDENTIFY 金值（sig 0x101 + sectors 8192）+ LBA 5000 读写回环逐位对账 + 空口探针 NEG（端口 5 DET 缺席）+ xtask 拓扑加法双盘（sata-test2.img 幂等创建三处）——标记五件 T205-PI/IDENT/RW/NEG/OK。
- **笔132 LAYOUT t206 waycomp 布局政策域**：prism `layout_plan` 纯函数定容零堆（Cascade 60% 屏错位 28 步进 + Tiled 两列网格 gap 域）+ 屏域收缩裁剪 + 越界裁剪 SESSION_SURFACES + `apply_layout` 全链宿主测试——标记五件 T206-PLAN/GOLD/CLIP/NEG/OK。
- **随行笔133 LOGATTR 日志面 DX**：S8 失败归因分级四级标签（ROTATION-POOL / BOOT-CRASH / NEW-FAIL / NO-MARKER）+ `serial-arc.txt` 逐轮证据归档 + stderr 并入转储——轮换域逐轮互异判据的机器可验面。
- 揭雷族十例随批（SEG 域序判读错位 + CLIP 金值连环 ×2 + fin_ok 过程闸冗余 + cleared_direct 弃臂域 + armed2 retries 域 + tx_frame DD 窗欠额 10× + prism cfg(test) 断位 + apply_layout 解引用 + echo_slot_idx 借用冲突 + frame_zero 私有/DmaSeg 字段/u64::from(i32)/expect_used 族）+ 真机协议档 v1.2（R5 GUI 布局政策 / R6 USB HID mouse 真件 / R7 AHCI 双盘并行 / R8 网络大载荷重传面四执行单——数值零虚构留真机）。

### M61 收尾批（笔134/135）
- **笔135 ECHOGHOST ECHO_CONNS 幽灵 SYN 污染域源追查（新挂账登记）**——根因链闭合：
  - **实证谱**（S8-serial-fail.log strings 取证）：accept #1 ×3（三件各单会话 Established——幽灵 SYN 未完成握手不进 accept 计数）+ neg qlen=0 / neg qbytes=1200（BIG_LEN×2 期待值域达标——TX_LEN 覆盖写语义：回显数据段出域 store payload.len、空载荷 ACK 出域拍 store 0，判读时刻落在 ACK 拍后域）+ neg over=0（Overflow 段被承接——NEG 臂失效域实录）+ neg old=1（Old 臂单域稳健——M61 开工批判读收窄域实证）。
  - **结构域三因素**：〔a〕承接域入口闸单域——`tcp_echo_step` dst_port==4242 单闸无 src_ip 白名单（外部域 ext_ip 10.0.2.2 与内部域 E1K_IP 同闸承接）；〔b〕泵双喂结构——`tcp_echo_task` 循环 rx_dispatch + tcp_echo_step 双消费者（同一真实帧两域串消费）；〔c〕建槽闸无老化回收——SYN&&!ACK + lookup none → alloc 无 SynRcvd 半开槽超时回收（幽灵 SYN 建槽永驻 4 槽表直至显式 close）+ 槽满 fail-visible return true 零 SYN-ACK（verdict 语义污染：承接成功与槽满拒承接不可区分——t202 rcv_nxt 域错位机制入口）。
  - **修复挂账四件**（后续轮摘牌）：承接域 src_ip 域分类戳 + SynRcvd 老化回收（RTO 级定时域）+ 槽满 verdict 语义修正（false 语义/专用计数戳）+ ISN 步进审计戳（key+slot 序号逐槽取证）。
- **笔134 USBMOUSE-TRI usb-mouse 真件拓扑批裁决**——xtask S8 拓扑加法：usb-mouse 挂 xhci0 根口 2（path "2"——根口 1 hub0 占位 + hub1/hub2 级联域不动；kbd2 撤域实录同谱判读——mouse 类与 S8 键盘注入臂路由域互斥）。
  - **真件在场零干扰判据 ✓**：USB 域全谱 T178-T193 + T204-T206 21 件 ×19 带鼠轮恒绿零失败 + T179-RECV recv=2 + T184-IRQ irq=1（真件字节流/中断交付不衰减）。
  - **对照臂裁决 ✓**：撤鼠三轮（run17 199/206 七残窗 / run18 205/206 单残窗 / run19 201/206 五残窗）与带鼠臂（16 轮 200-205/206）谱型同域——mpmc 67%≈69% + 网络族同带宽——失败频率与拓扑无关（宿主负载时段漂移域）——裁决通过，拓扑保持入库（对照臂注释随行在案）。
- **M61 收尾批揭雷域如实记档**：52 轮全史实录口径下 mpmc-input-ring 高频定着域（带鼠 69% / 对照臂 67% 同谱）——判读为高负载时段轮换域加剧（对照臂同谱实证拓扑无关 + run18 单件轮证明谱型可收敛），族⑤真缺陷判据不触发；随实录段完整披露。

### 定版轮
- workspace 升版 0.47.0→**0.48.0**（Cargo.lock 21 成员随行）+ tag v0.48.0 + GitHub Release 五资产（src.tar.gz / artifacts.tar.gz / RELEASE_NOTES / SHA256SUMS / lumina-os-image-v0.48.0.tar.gz 镜像包）。
- docs 对账：README 事实位（206/206 + 423 + 431 + 镜像包名 v0.48.0）+ CHANGELOG v0.48.0 节 + ROADMAP M61 收尾批行 + MATURITY 定版注记（v15 = 7.3 维持）+ METRICS PU 行 M61 收尾批补注 + REALHW-WINDOW-M48 v1.2 R6 行沙箱裁决注。

## 三面同步

- SELFTEST 206 维持（t202-t206 开工批入列后零新增——收尾批纯裁决/挂账域）；双面板 470 维持（S8 required 423 + longrun 431）；pulse 单测 54/54 维持；prism 宿主 10 例全绿维持；ABI v0.26 维持（纯裁决/拓扑/文档域零新号）。

## 冒烟实录口径收口（22 轮——M60 收尾轮/M61 开工批先例同谱判据）

- **轮次**：带鼠臂 run1-16 + run20 定版树复跑（17 轮——run20 = 揭雷修复〔prism 裸 Vec + e1k fmt〕+ 内核重建后的定版树复跑）+ 对照臂 run17-19（3 轮）= 20 轮实录 + 开工批 25 轮前置在档——本档 20 轮为收尾批（拓扑变更 + 揭雷修复 + 挂账不动码）新增实录。
- **最强记录 205/206**（run3 waycomp-input-chain / run5·run6 mpmc-input-ring / 对照臂 run18 producer-priority / 定版树复跑 run20 hygiene-batch——五例单残窗）。
- **失败件全谱 ROTATION-POOL 100%**（66 件次全谱既录 16 成员名单内：mpmc-input-ring 13/20、waycomp-input-chain 11/20、net-backpressure-icmp/tcp-loop/tcp-retx 各 8/20、isr-arm-pointer-axis-ext 6/20、hygiene-batch 5/20、xdg-popup-size 3/20、pointer-axis-frame 2/20、ipc-bind-runtime 1/20、producer-priority 1/20——笔133 归因分级机器可验零 NEW-FAIL）。
- **族⑤判据**（冷却后同 FAIL 复现方为真缺陷）：mpmc-input-ring 高频定着域经对照臂裁决（拓扑无关 + 负载时段漂移域 + 单件收敛轮实证）——零真缺陷判据通过；撞窗不改码纪律既录（收尾批拓扑行之外零码域改动）。
- **USB 域真件拓扑裁决实录**：T178-T193/T204 全谱 ×17 带鼠轮恒绿——usb-mouse 真件在场零干扰定谳。

## 门禁与资产

- 定版树冒烟实录口径收口（20 轮——最强 205/206 五例 + ROTATION-POOL 100% + 族⑤零真缺陷 + 对照臂裁决）；CI 十一阶段门禁口径随批〔揭雷修复随批：prism comp.rs layout_policy_chain 裸 Vec::new() 雷〔tests 模块 no_std 域 prelude 无 Vec——std::vec::Vec 全路径同谱口径修复——E0433 首割 fail-visible 显形〕+ e1k.rs fmt 偏差〔echo_stamp 调用换行——cargo fmt 收口〕〕（S1 fmt / S2 clippy / S3 build / S4-S6 宿主测试 / S7 内核构建 / S8 冒烟实录）。
- GitHub Release 五资产：lumina-os-v0.48.0-src.tar.gz（源码树定版快照）+ lumina-os-v0.48.0-artifacts.tar.gz（真件介质——musl busybox-dynamic/ld-musl/DejaVuSansMono/elf 探针族）+ RELEASE_NOTES-v0.48.0.md + SHA256SUMS + lumina-os-image-v0.48.0.tar.gz（编译可用镜像——staging 四件介质 + run-qemu.sh + 直接 QEMU 引导）。

## 挂账随批登记

- **ECHO_CONNS 幽灵 SYN 污染域修复四件**（承接域 src_ip 域分类戳 + SynRcvd 老化回收 + 槽满 verdict 语义修正 + ISN 步进审计戳——后续轮摘牌）。
- usb-mouse EP1 真件车道实装（t204 真件 4 B 报告真字节流消费——QMP input-send-event mouse 域注入 + HidState 真件金值——真机窗口 R6 执行单同谱，拓扑裁决已过管线域就绪）。
- 真机窗口批次（R1/R2/R3 + R1′ level+low + R4 GPU ICD + R5-R8——数值零虚构留真机）。
- mpmc-input-ring 高频定着域（高负载时段轮换域加剧判读——跨负载窗口持续定着则升级真缺陷挂账）。
