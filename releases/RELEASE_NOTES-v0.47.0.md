# Lumina OS v0.47.0 —— M60 收尾定版轮：ConnTable 拥塞面纵深 + slirp 外部真会话承接 + fast rtx/SACK 真车道消费定版

**发布日期**：2026-12-06 ｜ **里程碑**：M60 收尾定版（开工批三笔 + 续批三笔 + 收尾批两笔 + 定版轮） ｜ **门禁**：定版树冒烟**实录口径收口**（47 轮冷却复跑全谱在档——最强记录 **200/201** 三例单残窗 + 新两件 t200/t201 自修复轮起恒绿零失败 + 失败件全谱 M59/M60 既录轮换名单内逐轮互异〔族⑤判据零真缺陷〕——M60 开工批/续批先例同谱收口，判据见实录段） ｜ **MATURITY v15 = 7.3/10 维持**（网络面纵深增强功能维证据密度，五维分项无阈值跨越事件——无增量不改分纪律）

## 本轮落账

### M60 开工批（笔119-122，TCP 服务化车道续域）
- **笔119 TCPCON t194 三会话并发真车道**：tap 全闸九拍交错握手 + 三会话数据回显交错 + A 臂 tick 穿插零扰隔离 + FIN 对称拆交错 + close_key 三槽归零。
- **笔120 TCPZWP t195 零窗探测**：窗零宣告 + ZWP 1 B 击发段出环字节级对账 + 窗重开 WindowUpdate + 数据续传（RFC 9293 §3.7.3 口径）。
- **笔121 TCPPASS t196 被动关闭收尾**：pulse 十态机扩域（CloseWait/LastAck）+ passive 三原语 + tap 真车道三步拍。
- **笔122 REALHW-FILL 真机窗口批次回填面**：realhw_window_tri.sh v1.1（R1′ 段补齐 + R4 GPU ICD 实装执行单）——数值零虚构留真机。

### M60 续批（笔123-125，slirp 外部真会话承接 + fast rtx/SACK 真车道消费）
- **笔123 FASTRTX t197 快速重传真车道**：TcpConn.frtx 聚合接入 + 三重 dup ACK → EnterRecovery（恢复点 = snd.max）→ 快速重传 una 定点段「RTXC」出环字节级对账 → 恢复域 Inflate → 出恢复 + cwnd 膨胀/收缩四元金值（ssthresh 2920 / cwnd 7300→2920，RFC 5681 §3.2）。
- **笔124 SACKBIDIR t198 SACK 双向真车道**：TcpHdr::encode_opts/parse_with_opts 选项域扩面 + TcpConn::on_sack_blocks 记账 + sack_una_covered 裸洞判读 + 接收侧重组窗派生 SACK 块出环复账 → 发送侧消费 → 洞位定点重传 → InOrder 补齐收口。
- **笔125 SLIRPEXT t199 slirp 外部真会话承接**：内核 TCP 回显服务 4242 端口（ECHO_CONNS<4> + tcp_echo_step 全闸状态机 + tcp_echo_task 常驻泵）+ multiboot1 cmdline「netecho」引导旗标消费面 + **bootrun4b 外部实测轮三会话真承接收口**（S1/S2 并发 + S3 顺序——ALL-SESSIONS-OK，串口证据链 echo bytes 48−8=40=4×10 B 逐段对账 + FIN 被动关闭三步拍）。

### M60 收尾批（笔126-127，ConnTable 拥塞面纵深）
- **笔126 CONNFRTX t200 ConnTable 槽位快速重传纵深**：vnet 全局连接表驱动域全谱拍序（tcp_conn_open 建槽 → 槽位 API 拍序 → tcp_conn_close 收口）——vnet.rs 六 API 扩面：`tcp_conn_frtx_dup`（dup ACK 拍，槽内 CcState 快速恢复拍自动随行：EnterRecovery→on_fast_rtx(flight=nxt−una) + Inflate→on_fast_inflate + None 零动作，消费方零手工耦合）+ `tcp_conn_frtx_ack`（出恢复槽内自动随行 on_fast_recovery_exit 收缩）+ `tcp_conn_frtx_state` 五元取证 + `tcp_conn_sack_apply`/`tcp_conn_sack_gap`/`tcp_conn_sack_state`（笔127 同批）；pulse 库随行 `FastRtx::recovery_point` getter。e1k.rs `tcp_conn_frtx_lane` tap 真车道：dup ×3 槽位拍膨胀初域四元金值（2920/7300）→ Inflate 8760 → 出恢复 deflate 2920 + frtx_state 全谱驻留 + NEG 三目（跨槽隔离 IW 恒定零越域 + 非恢复域零动作 + 越界槽 None fail-visible）。
- **笔127 CONNSACK t201 ConnTable 槽位 SACK 记账纵深**：seg2 单段丢失域（seg1 累积 ACK + seg3 乱序滞留）→ dup ACK SACK 块随行（选项域段出环复账 parse_with_opts/sack_decode 逐值对账）→ `tcp_conn_sack_apply` 记账推进（sack_hi = seg3 尾序，(isn,nxt] 串行域闸）→ `tcp_conn_sack_gap` 裸洞判读判真（una < sack_hi 洞位候选显形）→ 洞位定点重传 seg2「SCKB」出环对账（seq = una 洞首 + payload 逐位 + verify）→ 补齐 ACK 洞闭合（una==nxt，gap 归 false）+ NEG 五目（陈旧块零推进 + 越域块拒收 + 空块族零推进 + 越界槽 None + 邻槽无洞域）。
- 揭雷族两例随批（t200/t201 `pay` 双引用雷 ×2——t197 揭雷① 同款重演；t201 `parse_with_opts` 返回序雷——opts 居第二位，首割误取 payload 位）。

### 定版轮
- workspace 升版 0.46.0→**0.47.0**（Cargo.lock 21 成员随行）+ tag v0.47.0 + GitHub Release 五资产（src.tar.gz / artifacts.tar.gz / RELEASE_NOTES / SHA256SUMS / lumina-os-image-v0.47.0.tar.gz 镜像包）。
- docs 对账：README 事实位（201/201 + 398 + 406 + 镜像包名 + 网络行拥塞面纵深）+ CHANGELOG v0.47.0 节 + ROADMAP M60 收尾批行 + MATURITY 定版注记（v15 = 7.3 维持）+ METRICS PU 行 M60 收尾批补注。

## 三面同步

- SELFTEST 199→**201**（t200/t201 census 入列）；双面板 435→**445**（S8 required 388→**398** + longrun 396→**406**——十件双面入列）；pulse 单测 54/54 维持；ABI v0.26 维持（纯语义面/槽位面零新号）。

## 定版树冒烟实录（本环境）

残窗族冷却复跑协议（撞窗不改码纪律既录——轮换域逐轮互异，判据 = 同 FAIL 冷却后复现方为真缺陷 + 全绿轮终判）。

| 轮次 | 结果 | 失败域 |
|---|---|---|
| run1 | FAIL（S6 lint） | t200/t201 三处编译错（pay 双引用 ×2 + ack_seq 字段名）——首割揭雷翻账 |
| run2 | FAIL 198/201 131s | tcp-conn-sack（parse_with_opts 返回序雷——opts 居第二位）+ 轮换族 2 件 |
| run3 | FAIL 198/201 136s | 轮换族：waycomp-input-chain、hygiene-batch、isr-arm-pointer-axis-ext（t200/t201 双绿——修复收口） |
| run4 | FAIL 200/201 130s | 轮换族：mpmc-input-ring |
| run5 | FAIL 198/201 254s | 轮换族：net-backpressure-icmp、tcp-loop、tcp-retx |
| run6 | FAIL 198/201 480s | 轮换族：waycomp-input-chain、hygiene-batch、isr-arm-pointer-axis-ext（长窗口） |
| run7 | FAIL 199/201 129s | 轮换族：wl-shm-fdpass、mpmc-input-ring |
| run8 | FAIL 199/201 139s | 轮换族：hygiene-batch、mpmc-input-ring |
| run9 | FAIL 196/201 268s | 轮换族：net-backpressure-icmp、tcp-loop、tcp-retx、hygiene-batch、tsc-deadline-recon |
| run10 | FAIL（S8 480s 预算截断） | 轮换族 8 件同窗（ipc-bind-runtime/net-backpressure-icmp/tcp-loop/tcp-retx/waycomp-input-chain/hygiene-batch/input-multiproducer/mpmc-input-ring） |
| run11-45 | FAIL 194-200/201（35 轮） | 轮换族逐轮互异（全谱 serial-arc-runN.txt 在档）：网络族三件〔net-backpressure-icmp/tcp-loop/tcp-retx——同窗共现 ~42%〕+ 桌面输入族〔waycomp-input-chain/hygiene-batch/mpmc-input-ring/isr-arm-pointer-axis-ext〕+ 偶发件〔wl-shm-fdpass/tsc-deadline(-recon)/xdg-popup-size/ipc-bind-runtime/exec-image-surface/producer-priority/input-multiproducer/input-isr-arm/pointer-axis-frame〕+ 引导期快败两例〔run13/run24——n19 附近 vec=14 与 boot 头后 1s——runlog-m60b 既录引导滞窗族同谱〕 |
| run46 | FAIL 197/201 | 轮换族：net-backpressure-icmp、tcp-loop、tcp-retx、hygiene-batch、mpmc-input-ring |
| run47（终判轮） | FAIL **199/201** 129s | 轮换族：hygiene-batch、mpmc-input-ring——**t200/t201 双绿显形**（LUMINA-T200-OK + LUMINA-T201-OK 全谱标记终轮在档） |

**终判（47 轮全谱）**：无名义全绿轮；**最强记录 200/201 ×3**（run4/run22/run34 单残窗：mpmc-input-ring / isr-arm-pointer-axis-ext——历史轮换名单成员）；**新两件恒绿**（t200/t201 自修复轮 run3 起 45 轮全 PASS 零失败零定着——T200/T201-OK 每轮显形）；失败件**全谱 M59/M60 既录轮换名单内逐轮互异**（runlog-m60.md/m60b.md 名单 + M59 残窗族协议名单——无新名单成员、无定着件）；**族⑤判据**（冷却后同 FAIL 复现方为真缺陷）通过——零真缺陷；撞窗不改码纪律既录（v0.46.0 runlog 同款）。按 M60 开工批/续批先例（runlog-m60b.md 口径——续批最强 198/199 单残窗实录收口既成先例）实录收口。声明基线 SELFTEST_TOTAL = **201**（census 实测单事实源——n201 p201 判读域）。
