# Lumina OS（曜光系统）

**100% Rust framekernel 桌面操作系统**——x86_64 长模式裸机内核 + 19 组件 crate
workspace。multiboot1 裸机启动（QEMU `-smp 2`）：物理帧管理、四级页表、双核
SMP、抢占式调度、ring3 用户进程、SYSCALL/SYSRET、能力化 IPC、swap 换页、
持久化存储全部在环；键盘/TTY、1080p 显示面（LFB/Surface 服务化/stage 合成
器）、virtio-net（UDP/TCP）在环；crystal 格式 v1 文件系统（WAL/快照）在环；
用户态桌面链在环——unix socket + Wayland wire 语义、ELF 播种 lane、常驻合成
器服务（WAYCOMP_SVC_ELF）、键鼠输入链全谱（含 ring3 aux 驱动进程）。

| 指标 | 现值 |
|---|---|
| 裸机自检 | **193 项**（QEMU 退出码 33 自动验收；M59 三线批暗账翻账——声明总数自基线漂移 +21，census 实测调用数单事实源对齐）；撞窗族冷却复跑口径在案——net/input/hygiene 时序族轮换如实记档） |
| CI 门禁 | CI-OK 11 阶段（宿主七阶段 + IDL/lint + 内核构建 + 冒烟 + 报告） |
| syscall ABI | v0.26（ERR_ACCES(16) 单码追加——exec 后进程组迁移禁令域 EACCES 语义面——M50-EEXEC65） |
| 编译进程链 | 九形（协议/shm/服务环/常驻/合成器/契约标本/argv/解析/驱动） |
| 双面板标记 | 405（S8 required 358 + longrun 366 双面同步——t191/t192/t193 十五件双面入列） |

## 快速开始（三步跑通冒烟）

```bash
git clone https://github.com/BeiXiangGuMao/LuminaOS.git && cd LuminaOS
sh scripts/env-setup.sh                      # 一键环境复原（幂等，已在位域跳过）
cargo run -p xtask -- smoke                  # lint + 构建 + QEMU 裸机自检（退出码 33 = 通过）
```

- `scripts/env-setup.sh`：Rust 1.99.0 工具链（镜像链自动换源）→ QEMU 用户态闭包
  （非 root apt 97 deb 解包）→ busybox 介质 → `cargo xtask doctor` 六域预检；
  环境异常时先跑 `cargo run -p xtask -- doctor` 按修复提示逐项处理。
- 工具链由 `rust-toolchain.toml` 锁定（rustup 检出即自动对齐 1.99.0）。
- 冒烟全口径：214 项自检 + 双面板 405 标记（S8 required 358 / longrun 366），
  约 7 分钟/轮；CI 全门禁用 `cargo run -p xtask -- ci`。

## 当前状态

**M59 续批三笔落账（NCQ 深度扩域 + 集线器多端口 + 链式 TD 跨环回绕——M59-AHCINCQ2 笔113 / M59-USBHUB2 笔115 / M59-XHCWRAP 笔114）**：笔113 t188 NCQ 深度扩域〔8 tag 深队列双拍——拍 1 = 8 NCQ WRITE FPDMA（tag 0..7 @LBA 3100+tag×8 错域锚）SACT=0xFF RW1 预置 + CI=0xFF 单写八击发 + 排队即清 + SACT 全清 + 写后验 read_back_verify 逐窗对账；拍 2 = 8 NCQ READ FPDMA 同 8 窗回灌逐窗走查（8192 字全谱零失配）+ SDB finished 位图取证（8 位合法域 + PxIS.SDBS）+ 深队列语义核（0xFF 位图并集/8 命令表单帧布点 CT7=3072/NCS 界域）〕+ 笔114 t189 链式 TD 跨环回绕〔**命令环回绕**：TRB_NOOP（type 23）填充推进 idx 至 62 → 跨回绕三 NOOP（@62 → Link@63 post 自动布点 → 穿透 @0/@1——产者 Cycle 1→0 翻转 + xHC Deq 跨 Link toggle flip 消费）+ **EP0 链式 TD 跨回绕**：filler 三 TRB 步进推进 idx 至 {60,61,62} → 跨环 TD 三路（62 中穿透 / 61 尾穿透 / 60 链式四 TRB 穿透——Link 嵌 TD 域 + 0x12/0x01 数据金值对账）→ 回绕后对照臂（环首域 Cycle 翻转持久）+ **RingState::post 自动回绕基础设施**（环末 Link 布点 + toggle 翻转 + idx 归零——全环产者域参数化）+ 命令环 Link@63 参数化收口（M59 开工批 15 槽扩容遗迹翻账）〕+ 笔115 t190 集线器多端口域〔8 端口全谱扫描矩阵——wIndex 1-based 逐口 GET_STATUS（p1 attach = 0x0103 CONN|ENABLE|POWER + p2..8 空口 = 0x0100 POWER 恒置——usb_hub_reset 实录）+ 空口复位臂（SET_FEATURE(PORT_RESET, p2)——QEMU 无器件分支 no-op 实录零 change 副作用）+ 清域二次扫描（CLEAR_FEATURE(C_RESET) + p1..p3 复扫 change 归零幂等域）+ 多端口语义核（矩阵算术/扫描 TD 算术 8×4=32 TRB/DeviceRemovable 界域）〕。此前 **M59 开工批三笔落账（AHCI NCQ/FPDMA + xHCI 链式 TRB 纵深 + USB 集线器域开工——M59-AHCINCQ 笔110 / M59-XHICHD 笔111 / M59-USBHUB 笔112）**：笔110 t185 AHCI NCQ/FPDMA 队列域〔WRITE FPDMA QUEUED (0x61) @slot0 + READ FPDMA QUEUED (0x60) @slot1 同拍在飞双命令——SACT 双位 RW1 软件先置（AHCI 1.3.1 §5.3.3 发出序）+ CI=0x3 单写双击发 + **排队即清 CI**（QEMU process_ncq_command 实录判据——非 NCQ 完成时清，同拍回读 0x0 即排队语义铁证）+ SACT 全清有界轮询（SDB FIS 逐拍清位域）+ SDB FIS @FIS RX 0x58 取证（type 0xA1 + I 旗 0x40 + payload finished 位图）+ 双域对账（NCQ 读 t181 既写域回灌 + NCQ 写 LBA 3000 错域锚后验）+ FPDMA CFIS 打包/回解语义核（NCQFrame 口径实录——byte3 features=count 低域 / byte11 count 高域 / byte12 tag<<3；CAP.NCS=31→32 槽）〕+ 笔111 t186 xHCI 链式 TRB TD〔GET_DESCRIPTOR(config) 34 B = 8 B @bufA（CHAIN）+ 26 B @bufB 跨缓冲双 TRB 数据段（type3 QEMU TR_DATA 枚举实录 + CHAIN bit4 TD 界绑定 + Status 对向 OUT + IOC 单事件）+ 单目对照臂（config 前缀 9 B 单 TRB——链式/单目逐位对账）+ RING_N 16→64 扩容（集线器枚举链 ~21 目界内容纳）+ 链式 TD 语义核〕+ 笔112 t187 USB 集线器域开工〔usb-hub @根口 + usb-kbd@hub0.0 拓扑（QEMU usb_port_location i+1 下行 path "1.1" 实录口径）+ 器件类判读（bDeviceClass 0x09 分臂——GET_DESCRIPTOR device 18 B 链式 TD 首用）+ hub 类描述符（0x29 + bNbrPorts 8 + wHubCharacteristics 0x000a 金值）+ GetPortStatus 预读（attach 态 0x0101 + C_CONNECTION）+ SetPortFeature(PORT_RESET) 下游使能（QEMU PORT_RESET 臂实录）+ 状态变更位图拉取（EP1 IN 2 B 真件——bit1 端口 1 悬挂域）+ **RouteString 承载 Address Device**（dw1[23:16] 根口 + dw0 tier2 nibble = hub 端口+1——QEMU xhci_lookup_uport path 匹配实录）+ 下游 kbd 第二槽链（Enable Slot → Address → 器件描述符 → Configure EP1 Configured/Running 兑现）+ t179/t184 EP1 真件字节流经集线器路由域（active-slot 双臂）〕。此前 **M58 开工批三笔落账（multi-PRDT 分段车道 + FLUSH CACHE EXT + xHCI 中断化——M58-AHCIMPRD 笔107 / M58-AHCIFLUSH 笔108 / M58-XHCIIRQ 笔109）**：笔107 t182 multi-PRDT 分段车道〔8 目混合异宽分段 4K/2K/1K/512B 18944 B=37 扇区 WRITE/READ DMA EXT 回环——逐目独立帧 + 跨段全局字序图样 + 写/读双份 8+8 帧域隔离 + PRDTL=8 逐目 DBC 打包；mism=0 逐段走查实录〕+ 笔108 t183 FLUSH CACHE EXT (0xEA) 真车道〔无数据段命令域 PRDTL=0 + write→flush 持久化序 + flush 后只读回读对账 mism=0〕+ 笔109 t184 xHCI 中断化〔PCI INTx LevelLow 路由——t170 RouteProfile 预置域兑现：pin=1 line=10 entry_lo=0xa045 金值读回 + IMAN.IE/USBCMD.INTE/IMOD=0 三条件武装（QEMU hcd-xhci.c 源码实录：IP∧IE∧INTE→level）+ 桥钩子 IP 写 1 清位计数（e1k 中断面同谱——向量 0x45 与 0x44 分域）+ ERDP|EHB 消费侧回写清域纪律（raise pending 早退丢通知窗竞态翻账）+ QMP 注入臂 B → 真件报告中断交付域 irq=2 spur=0 + usage 0x05 → evdev 31 → wl 39 金值链（usage_to_evdev 顺序域同谱实录）〕。此前 **M57 开工批单笔落账（AHCI 读/写扇区真车道纵深——M57-AHCIRW 笔106）**：WRITE DMA EXT (0x35) → READ DMA EXT (0x25) 真件盘面 4 KiB 数据域回环（8 扇区单 PRDT 目 + LBA 1000 中段锚回环幂等 + 每命令单生命周期）+ LBA48 CFIS 真序打包核（Linux libata / QEMU handle_reg_h2d_fis 双源实录——LBA@4-6、device@7、LBA-exp@9-11、count@12-13）+ 命令头 W 位分道 + 图样发生器单事实源；揭雷两例随批（FIS 布局自造雷——PIO 512 B 假完成零搬运 + CT_OFF 二次偏移雷——FIS dump 三连 0xEC 实录，两雷均 trace 取证翻账收口）；T181 五件四轮冒烟全绿实录（mism=0 + 盘面逐字复核——残窗族 net/input/hygiene 轮换如实记档）。此前 **M56 DNS 纵深批**（笔105——pulse::dns RFC 1035 + CNAME 跟进链 + 应答缓存域）随行在案。更早 **M55 USB 栈重建批双笔落账（USB 栈重建批挂账兑现——xHCI 栈随沙盒回收失联的 salvage-m56 谱系重落域）**：笔102 XHCIRE97〔**xHCI bring-up 电气链**——crates/kernel/src/xhci.rs 新域：PCI class 0x0C0330 探针 + BAR0 16 KiB 恒等映射 + HCRST 全局复位固件遗态清雷（t176 SeaBIOS 遗态揭雷同谱）+ CAP/HCSPARAMS/HCCPARAMS/VERSION 读出 + DCBAA（64 目 + 输出上下文指针预布点）+ 命令环（Link TRB 自绕）+ 事件环（ERST 单段）装配 + USBCMD.R/S 车道启动 + PORTSC 端口走查（**步长 0x10/口**——QEMU usb_xhci_port_read 四字组实录）+ Enable Slot → Address Device → Configure Endpoint 三段命令链 + SET_PROTOCOL(boot)/SET_IDLE(0) 类请求击发——t178 四件〕+ 笔103 XHIDEV98〔**EP1 真件字节流车道**——EP1 IN 中断端点传输环（Normal TRB 单目 8 B + IOC）+ Transfer Event 有界轮询 + **宿主侧 QMP input-send-event 注入 'a'**（xtask 注入臂——T178-OK 显形触发 + 800 ms 持域按下/释放 + type:key QEMU 10 schema）→ usb-kbd boot 报告 8 B 真字节流 → morse::hid::HidState 统一消费面合流〔usage 0x04 → evdev 30 → wl 38 金值 + 全零释放沿回收 + 零报告零沿纪律〕——t179 四件〕；**揭雷族十三例**〔①PORTSC 步长 4B→0x10/口 ②tcp_frame_build dst_ip 硬编码（slirp 相 SYN 自发自收）③rx_wait 全帧切片使以太网 60B 垫字节混入校验域（IP 总长单事实源截断）④wr64_split 高位先行（QEMU CRCR/ERSTBA 环初始化挂高位写 handler——低位先行收口）⑤Address/Configure 命令 dword3[31:24] slot id 缺省（xhci_get_slot CC_TRB_ERROR）⑥DCBAA 输出上下文指针零布点 ⑦slot ctx Port Number 误落 dw1[31:24]（spec 正位 [23:16]）⑧QEMU 槽状态编码 ADDRESSED=2/CONFIGURED=3（源码实录）⑨ADD_EP1 位 2→3（EP1IN_IDX 算术）⑩QEMU configure 硬校验 ADD bits[1:0]==0b01（EP0 禁重加）⑪QEMU 门铃 EP 目标低 8 位（epid = val & 0xff——SeaBIOS val=3 佐证）⑫EP ctx type dw1[5:3]/burst[15:8]/maxpkt[31:16]（CErr 零布点防 burst 污染）⑬QMP input-send-event type:key（QEMU 10 schema kbd 拒收）——QEMU 10.0.13 hcd-xhci.c 源码实录随批在案〕；speed=3 实录域记录（QEMU usb-kbd 口报——FS 断言撤闸如实）+ SET_PROTOCOL 完成事件缺席挂账真机窗口批次；自检 177→**179**，双面板 332→**340**，xtask S8 required 285→**293**/longrun 293→**301**，ABI v0.26 维持；M53 断片重建随批如实落账〔salvage-m56 谱系 e1k.rs t171/t173 电气面 + prism::wayland t172/t174 状态族消费面（决策核 toplevel_state_decide + XDG_TOPLEVEL_STATE_*/XDG_TILE_BIT_* 域 + CompSession surface_states/activated/tiled/restored + set_tiled 政策域）全谱重落域并复跑全绿〕。 **M54 开工批三笔落账（用户点名 AHCI 电气 + HID 真件管道 + 跨核串口行级锁）**：笔99 SERLOCK94〔**跨核串口行级锁**——console.rs SERIAL_LINE_LOCK 行级锁 irqsave 语义〔持锁窗 cli 封中断 + 跨核自旋互斥 + ISR/panic raw 禁入纪律〕+ DualLog 行缓冲整行原子发射 + AP 直写域统一 serial_line_write/serial_line_locked_emit 车道 + smp.rs BSP/AP 并发行印竞速（各 24 目持锁发射 + 20k 拍驻留垫放大窗 + 双核互斥旗零同框 torn 恒零判据——**t124 撕行实录收口**，钉核任务臂为 AP 车道〔waycomp 常驻进程占据 idle 车道现实口径〕）——t175 三件〕+ 笔100 AHCIE95〔**SATA AHCI 电气批次**——kernel::ahci 新域：PCI class 0x0001_0601 探针 + BAR5 恒等映射 + PCI 命令字 MEM|BUS MASTER + GHC.AE + PI 走查 + PxSSTS.DET 扫描 + 每端口 DMA 单帧布局〔CLB 1 KiB @0 / FB 256 B @1024 / 命令表 @1280〕+ **IDENTIFY DEVICE (0xEC) 真车道**〔停车道清固件遗态→COMRESET→FRE|ST 全新启动→H2D FIS→PRDT 单目 512 B→DHRS/CI 清位→word57:58 LBA28 容量回读〕——xtask S8 真车道设备 ich9-ahci + ide-hd 显式几何（sectors==8192 金值）+ LUMINA_S8_AHCITRACE 取证门控——t176 四件〕+ 笔101 HIDPIPE96〔**HID 统一消费面**——morse::hid 新域：boot 报告解析闸（kbd 8 B/mouse 4B·3B）+ usage→evdev→wl 两级换算（hid-input.c 同谱）+ 键集边沿差分 + int8 补码解码 + HidEvent Key/Pointer 统一域 + ps2_to_event PS/2 合流桥臂 + 金值链（a-键 evdev 30→wl 38 + dx≥120 + 左键沿 + wheel + 传统 3B）+ 解析闸拒收 NEG 全谱；USB 真件车道挂账（xHCI 栈随回收失联——salvage-m56 归档在案，USB 栈重建批次兑现）——t177 四件〕；**揭雷族六例**〔CTBA 误落 status 域（HBA 从垃圾地址取 CFIS 命令静默弃置）+ SeaBIOS 固件遗态（ST|CR 双运行不停车道则命令表不重映射 + DRQ 残态搁置——停车道→COMRESET→全新启动序收口）+ LBA28 容量 word7 误取（word57:58 单事实源）+ VS BCD 域十进制直比（0x0031 BCD 31）+ 行锁时间基节拍十倍（now()=100Hz）+ AP idle 车道不可达（waycomp 常驻——钉核任务臂收口）〕；自检 174→**177**，双面板 321→**332**，xtask S8 required 274→**285**/longrun 282→**293**，ABI v0.26 维持。**M53 收尾定版 v0.45.0（B 线①②续作批 + 收尾）**：笔97 CONN84〔**e1000↔pulse ConnTable 连接表驱动纵深**——pulse::tcp 五面承接〔组帧面/查表面/状态面/闸面/定时面+记账面〕+ **三相回环之上的 TCP 全握手八拍**〔SYN→SYN-ACK→ACK→DATA 16 B 回显→FIN 对称拆→TimeWait 收敛→close_key 双槽——ConnTable 双槽表驱动回环孪生会话〕+ tap 直注 rx_dispatch 五闸——t173 五件〕+ 笔98 XDGACT85〔**状态族 activated/tiled 枚举域扩展**——决策核扩参〔焦点宣告 + tiled 边组逐位展开 + states 数组 4→8 槽〕+ flush_xdg sbits 扩域 + set_tiled 布局政策域 API + surface_activated/surface_tiled 访问器——t174 四件〕；**揭雷族五例**〔IP 校验域基线雷 + 发送滑窗 sent() 记账雷 + 陈旧 ack 官方闸雷 + configure 对解析锚定雷 + 串口长行腐蚀雷——五域收口〕；自检 172→**174**，双面板 312→**321**，prism 宿主 72→**74**，ABI v0.26 维持，MATURITY v15 = **7.3/10**，v0.45.0 定版（**工程前置随行**：提交人面修复——远端 269 笔 Z User 沙箱默认身份污染 filter-branch 条件重写主身份 + 六 tag 随迁 + API 复核清零；环境复原——QEMU 运行时复补 + busybox 复原 + Rust 工具链重建〕）。**M53 开工批双笔落账（B 线①②）**：笔95 E1KNET82〔**e1000↔pulse 接线**——真实 NIC 数据面接入协议栈消费面：TX 组帧车道〔pulse::udp/pulse::tcp 官方编码核 + 伪头校验和——vnet 同谱异件〕+ RX 分派闸〔ARP 族 + ICMP 三目 + UDP/TCP 官方解析核 + 校验和 fail-visible〕+ **三相电气回环**〔ICMP echo 反射 + DHCP offer bootp 域真消费 cookie/yiaddr 双对账 + TCP SYN→RST 无监听拒收 checksum/flags 取证——slirp n1 零宿主监听依赖〕+ 揭雷族五例〔IP 总长笔误/UDP 校验域偏移/TCP 验证闸数学/伪头源 IP/retx 恒真〕+ 线包级取证域 LUMINA_S8_PCAP1 门控——t171 五件〕+ 笔96 XDGSTAT83〔**xdg_toplevel 状态族消费面**——wire 面 SIG 五请求〔官方声明序 9-13〕+ 官方 state 枚举 + 决策核 toplevel_state_decide〔全屏优先/最大化屏域/常态 min-max 钳制〕+ 会话域五臂 + state_q 冲刷车道〔configure 对官方序出域〕+ 恢复几何快照 + minimized 记账 + commit 未 ack 官方闸——t172 四件〕；自检 170→**172**，双面板 303→**312**，prism 宿主 71→**72**，ABI v0.26 维持，v0.45.0 定版随 M53 收尾〕。**M52 五笔全谱闭账 + v0.44.0 定版**：收尾笔94〔零新批次纯对账——五笔闭账总账 + 三面同步〔SELFTEST 168→170 + 双面板 295→303 + prism 宿主 69→71〕+ MATURITY v14 7.2 维持〔功能 8.1 + 稳定 6.1 + 安全 7.3 + 治理 9.7 + 性能 5——等权合成 7.24 → 7.2 如实维持〕+ workspace 升版 0.44.0 + tag v0.44.0 双推 + GitHub Release 四资产随行；**环境复原揭雷域如实记档**——沙箱回收全量重建〔Rust 1.99.0 工具链四往返收口 + QEMU 10.0.13 用户态运行时重建 aliyun 双池 444 URI 闭包 + busybox 介质复原〕；挂账随行：真机三实测回填（R1/R2/R3 + R1′ level+low 口径复评击发）+ ICD 实装域 + GPU 加速车道执行面（真机窗口批次）〕。**收尾批双笔落账**：笔93 PCIQLR81〔**真机 PCI level+low 口径复评面**（M52 揭雷①挂账摘牌——crates/kernel/src/ioapic.rs RouteProfile 口径参数化〔EdgeHigh QEMU 实测金值域 / LevelLow 真机 PCI INTx 电域口径预置域 bit15|bit13=0xa000〕+ route_profile 写后读回分口径对账 + IOAPIC_PROFILE 取证戳 + IMC 设备源侧屏蔽安全窗〔零击发源——布尔电平模型零风暴纪律〕+ EdgeHigh 金值域复位回环——t170：lvl=0xa044 实写读回一致/prof=0→1→0/routed+2/NEG mask=1 badvec=1 badirq=1；**真机电域数值留真机**〔REALHW-WINDOW R1′ 复评协议档随真机窗口批次击发〕；揭雷族三例〔0x6000 断言笔误→0xa000 翻账 + 0x6044→0xa044 向量 + QFAM 标记行参数序〕〕+ 笔92 HWVULK80〔**硬件 Vulkan 队列**（笔91 ICD 挂账摘牌——crates/prism/src/gfx.rs 队列族语义面〔VkQueueFamilyProperties 同构 QF 位域三旗 + queueCount〕+ PhysicalDevice 枚举承载〔software_device device 0 单族三旗金值〕+ ICD 清单扫描面〔loader vkEnumerate 同构语义 v0——QEMU TCG 无 ICD Absent fail-visible 显形〕+ HwQueue〔ICD 前置闸 + 族旗闸 + Ready 放行 fence 单调 + Backend 软硬分流——软件执行核金值零扰〕——t169：flags=0x7 cnt=1/gate=2 pass=1 fence=1 reg=1；prism 宿主 69→71；ICD 实装域随真机窗口批次注入挂账〕）。**开工批三笔落账**：笔91 VULK79〔**GPU 加速车道（PR-P04 Vulkan 开工）**——crates/prism/src/gfx.rs（Vulkan vkCmd* 同构命令集 Fill/Blit/Blend + CmdBuf 定容记录面〔满容 BufFull 拒收 + reset 复用〕+ GfxQueue 顺序执行 + clip_rect 屏域裁剪 + **加速核三域**〔Fill 行级 slice fill 批量 + Blit split_at_mut 行块 copy_from_slice/重叠域 forward-copy 裁量 + Blend Q8 定点混合〕+ SubmitReport 确定性记账六元 + fence 账户面〔提交计数单调 + wait_fence drain 判定〕+ Canvas 三闸构造——t168 裸机活体〔金值 0x7F0055/0x7F0000 + 确定性感锚逐位一致 + fence〕；揭雷族三例〔per-pixel/blend x-y 实参倒置两连 + 确定性感锚域交叠翻账〕；硬件 Vulkan 队列挂账随笔92 HWVULK80 摘牌）+ 笔89 E1KIRQ77〔**e1000 中断面——IOAPIC 路由基础设施**（M51 挂账摘牌——crates/kernel/src/ioapic.rs：0xFEC00000 恒等映射 + VERSION/entries=24 读出 + 全表 mask 收敛 + route edge+high〔**揭雷① level+low QEMU GSI 布尔电平模型风暴 10000 IRQ/9999 spur 首割翻账**——ICR 读清→行线解拉无重投〕+ 写后读回五位域对账 + ostd Stub::IrqE1k 桩/LAPIC EOI 分域 + e1k ICR read-to-clear/IMS TXDW|RXT0/PCI int pin=0x1 line=11 事实源/IRQ 桩钩子通知域〔零环访问零分配——通知/数据双车道分域〕——t166：irq=0→2/txdw=+1/rxt0=+1/NEG mask=1 unmask=1 icr_clean=1〕）+ 笔90 POPCON78〔**popup 约束域收口**（M51 挂账三域摘牌——PosDef::place_in_bounds 官方施策序 flip→slide→resize 逐轴 + 屏域裁剪无条件施策 + 零界守卫 + flip_gravity 镜像族；v3 reposition 面〔set_reactive/set_parent_size/set_parent_configure + popup.reposition → repositioned(token)→configure(x,y) 官方序双事件 + WLCOMP_REPOS 戳〕；嵌套父域〔popup 父角色派生 + POPUP_NEST_MAX=4 深度闸〕+ popup_done 传递闭包〔worklist 不动点全链收场〕——t167：flip_y 施策金值 (495,0) + reposition 金值 (510,505) + 嵌套派生/闭包 ×2 + NEG 六目〕）——t166/t167 九新标记，双面板 282→291，prism 宿主 62→64，ABI v0.26 维持，自检 165→167（M51 四笔全谱闭账 + v0.43.0 定版之后；真机 F/G 与 PR-P04 硬件队列挂账分域随批——PR-P04 加速车道开工随批见笔91）。**M51 续作批双笔落账**：笔87 NIC76〔**真实 NIC 驱动 Intel 82540EM**——crates/kernel/src/e1k.rs（PCI 8086:100E 定点探针 + BAR0 MMIO 128 KiB 恒等映射 + CTRL.SLU/STATUS.LU 链路面 + **MAC 双车道**〔EERD 寄存器车道先行 + RAL/RAH 自动车道回退——QEMU 实测 EERD 不实现/EECD=0x188 首割实录→RAL 车道兑现〕+ TX/RX 描述符环 16 目 + 纯轮询数据面〔IMC 全屏蔽——MSI-X/IOAPIC 基础设施缺席如实挂账〕+ **ARP 电气回环**〔slirp n1 独立网段 who-has 10.0.2.2 → 真实 TX/RX 应答 spa==0x0A000202 + sha=52:55:0a:00:02:02 实录〕+ t165；揭雷族三例：EECD 硬闸误杀/QEMU EERD 缺席 RAL 兜底/车道实录金值随批〕）+ 笔86 XDGPOP75〔**xdg_popup 尺寸交互族**——xdg_positioner/xdg_popup 双接口 wire 面（官方声明序锚 + 编组回环 + placement 官方定位公式语义核）+ comp 会话域六闸（完整性/在册/枚举域/父角色/角色单占/grab 域）+ **size-configure 车道**（policy 钩子 request_configure + min/max 钳制消费域 clamp_minmax + ack 位节流 + last-sent 去重）+ **popup_done 派生域**（父窗收场 close 车道随行）+ **揭雷① wm_base opcode 序修正**（官方 XML create_positioner 缺位重编号——get_xdg_surface 1→2/pong 2→3 官方序对齐）+ t164；揭雷② t159 车道 size-configure ack 对齐 + 揭雷③ popup_done 寻址域 toplevel-id 化 + 揭雷④ clamp 金值 1000×900 预断翻账 1600×900 三例实录〕（先行的 M51 开工批：笔84 EXECDYN73〔**ring3 SYS_EXEC 动态分流**——EXEC_IMAGES 尾槽 /bin/busybox-dyn（ELF 链首 EXEC 槽）+ exec_load_switch PT_INTERP 动态分流臂（elf_dyn_interp_path 语义核 → vfs 读解释器 → build_user_space_elf_dynamic）+ **同任务 CR3 替换** musl ldso ring3 真执行——t162；揭雷 exit=0/t62 探针顺延两例实录〕+ 笔85 VECFONT74〔**矢量字体栅格化**——DejaVu Sans Mono 1.16 真件入库（343 KB）+ multiboot module 3 媒体通道 + glyph::vecfont（sfnt/glyf/cmap 语义面 + 二次贝塞尔 8 段定点细分 + 4×4 超采样非零缠绕 8bpp AA 扫描线）——L@24 nz=72/sum=15352 python 同源金值逐字节一致——t163〕；t162/t163 八新标记，双面板 265→273）。已定版 **v0.42.0**（M50 关账定版）。**M50 七笔落账**（EACCES exec 记账域〔**ABI v0.26**——ERR_ACCES(16)〕+ xdg_shell 电气闭环〔「合成器演示」→「可开应用窗」分水岭——真车道全生命周期 + 动态标题带〕+ 文本渲染面〔FONT8X16 双域同源〕+ musl 动态全链真件谱→真执行〔真实 musl ldso 机器码 ring3 电气贯通——ld-musl 1.2.4 + busybox-dynamic 1.36.1 双真件三模块媒体通道〕+ IOPB 挂 TSS 硬件面〔deny-by-default 端口白名单——ring3 直呼 in/out GP 零显形〕——t157-t161 五新号；真机 F/G/PR-P04 三项维持挂账；MATURITY v12 = 7.1/10〔等权合成公式复归——v10/v11 总评行勘误注在库〕）。此前已定版 v0.41.0（M49 关账定版）、v0.39.0（M47 关账定版）。**M47 三笔落账**（装载计划消费面 + ld-lumina.so 本体交付批 + dlopen 真消费面〔harbor::ld::exec——DT_NEEDED 装载序真消费 + ring3 自装载链〕
ld-lumina.so 交付批〔harbor::ld::exec——ET_DYN 结构判读 + 装载映射 +
GNU 哈希桶链 + 重定位四类写面 + TLS Variant II + init/fini 序 + dlopen
族 + H-P03 四段打点 + auxv 入口契约，t147 活体五相位〕+ 真机窗口实测
回填执行面〔ostd ReconRecord 双纪律闸——Recorded 锚窗拒收零虚构〕+
DPMS 背光语义面〔power PanelPower/backlight_pct/BACKLIGHT_RAMP〕+ 长
稳正式记录底稿〔docs/LONGRUN-RECORD-TEMPLATE.md〕；真机窗四项实测回填
挂账远线不变）。此前 **M43/M44/M45 三里程碑连续落账**（M43 六批 + M44 三批 + M45 四笔含**笔52 沙箱回收事故复刻批次** + 收尾关账）：真机窗口 bit24=1 实测对账全谱（CPUID 逐位对账 + ReconWindow 二态判读核 + 0x6E0 路由复证）、输入域零锁化（Vyukov 无锁 MPMC 环替换 SpinLock）、harbor 动态链接族开工（harbor::ld 语义核判读族 v0）。此前 **M42「用户态桌面进程/Wayland 合成器」里程碑**已逐笔落账 **35 笔**（四笔收官：滚轮/扩展包 + click-to-focus + repeat_info + 收尾对账）：

- **阶段一**：用户态 fb 驱动进程移交链（SYS_DEV_PIO 端口裁量 + 常驻 fbdev 服务化）；
- **阶段二**：unix socket 域 + Wayland 协议语义面（AF_UNIX 流套接字 + wire 解析壳
  + SCM_RIGHTS fd 传递 + wl_shm 池域）；
- **阶段三**：合成器进程面——prism 仲裁 ring3 化、重排改写面、native 编译进程链
  （gen_m42_elf_lane.py 九形）、waycomp 主体 ELF 化迁移、boot 换防、输入链全谱
  （wl_seat 键盘/指针/轴族、evdev 键码、keymap、modifiers、多产者队列、ISR 转接
  臂五臂、阻塞等待）；
- **卫生与损伤批次**：argv 真消费、shm 池回收、服务 boot 重启面、毫秒时间源、
  damage 联合域 SYNC 矩形、commit 发布批量化、frame callback delete_id 复用、
  ELF 公告多注册、PS/2 aux（IRQ12）电气源接线、rdtsc lfence 序列化读、联合域
  上限细化、指针 16px 联动；
- **光标与驱动批次（笔㉙-㉛）**：光标 sprite 渲染面（compose 执行器顶层 sprite
  平面 + 热点对位联动）、aux 驱动进程 ring3 化（SYS_AUX_READ/SYS_PTR_INJECT 双
  号 + WaitWhat::AuxRead 阻塞读 + 接管态仲裁）、Enter/Leave 域联动（焦点切换
  取证计数 + 光标格直标强制入账）。

每笔带活体自检（t1-t177 续编）、双面板标记与 CI-OK 11 阶段门禁；取证证据链
全程落账，ADR 八项裁决在库（docs/adr/），五维成熟度 v7 = 7.0/10
（docs/MATURITY.md，v6 6.9 → v7 随 M45-收尾记分）。

## 系统架构

```
┌─────────────────────────── ring 3（用户态）────────────────────────────┐
│  busybox（Linux 兼容）    WAYCOMP_SVC_ELF（常驻合成器）   AUX_SVC_ELF   │
│  harbor libc 符号面       prism 会话面 + cascade 平铺    （aux 驱动）  │
│  conduit UAPI 快照        loom/glyph/aurora 应用面        SYS_PTR_INJECT│
└──────────────▲──────────────────────▲──────────────────────▲──────────┘
               │ SYSCALL/SYSRET        │ unix socket + Wayland │ SYS_AUX_READ
┌──────────────▼──────────────────────▼──────────────────────▼──────────┐
│                       kernel（ring 0 · framekernel）                   │
│  调度（per-CPU 四级队列） · 进程/能力（CAP_GRANT/REVOKE） · VFS         │
│  fb stage 合成执行器（damage 联合域 + sprite 平面） · unixsock 域       │
│  kbd/aux 双源输入（IRQ1/IRQ12 + ISR 转接臂 + 阻塞等待） · vnet UDP/TCP │
│  crystal 文件系统装配 · census 败点名 · 134 项裸机自检                  │
└──────────────▲────────────────────────────────────────────────────────┘
               │ unsafe 基元（SAFETY 四行模板，全仓唯一白名单层）
┌──────────────┴────────────────────────────────────────────────────────┐
│  ostd：hw 基元 · mm（帧/页表/heap） · sync · time（TSC/PIT） · task    │
└───────────────────────────────────────────────────────────────────────┘
            纯函数组件面（零内核依赖 · forbid unsafe 密度 0）：
   bedrock（ABI/TLV/LXE1） harbor（libc） conduit（UAPI 快照） crystal（FS）
   pulse（UDP/TCP） weave（包管理） morse quill power loom ripple glyph
   mirror（损伤跟踪） prism（z 序合成） cascade（外壳） aurora（应用框架）
   vanguard（能力模型） meridian（监管者/IDL）
```

依赖方向单向：ostd → {harbor, vanguard} → bedrock → kernel；组件面零内核依赖；
unsafe 全仓仅四层白名单（ostd / harbor 分配器契约 / kernel::boot / bedrock::sync）。

## 特性一览

**内核基础**
- multiboot1 裸机启动 → x86_64 长模式；VGA/串口双通道早期控制台
- 物理帧管理 + 四级页表 + #PF 驱动按需分页（Vanguard 能力门禁）
- SMP 双核：LAPIC + ACPI MADT 探测 + INIT-SIPI 启动 AP + IPI TLB 批量击落
- 抢占式调度：LAPIC 定时器统一抢占源 + per-CPU tick 账户 + 三抢占源分层
- ring3 用户进程 + SYSCALL/SYSRET + swapgs 纪律（per-CPU syscall 栈）

**进程 · 调度 · 存储**
- 四级就绪队列 + 优先级老化与饥饿防护；SYS_CAP_GRANT/REVOKE/GET_PID 句柄表
- swapd 异步换页 + 零 I/O 快路径 + 页表级 swap 回收全链
- VFS：目录/文件创建 + 持久化存储面（LFS1 盘上格式）+ 稳定 cookie readdir
- fsck-lite 崩溃一致性 + mount 占用检查 + Weave 包源映像（LWP1）
- busybox Linux 兼容：ELF64 静态直载 + fork/execve/wait4 进程族 + syscall
  转换层首批硬需集 + multiboot module 制备（t82 活体全链）

**用户态桌面链（M42，35 笔）**
- unix socket 域：AF_UNIX 流套接字 + 阻塞 accept/EOF 终结 + SCM_RIGHTS fd 传递
- Wayland 语义面：wire 解析壳 + wl_seat 键盘/指针/轴族 + keymap/modifiers/repeat_info 公告
- 常驻合成器：WAYCOMP_SVC_ELF ring3 承接会话环 + boot 换防 + 重启面（bounded-retry）
- 输入链：多产者队列 + ring3 守护 + ISR 转接臂五臂全谱 + PS/2 aux IRQ12 双源
- 滚轮/焦点批次：IntelliMouse 击键命令链（ACK 预算过滤——电气源首实证）+ click-to-focus 焦点迁移联动（按钮域）
- ring3 aux 驱动：AUX_SVC_ELF（编译进程链第九形驱动形）+ SYS_AUX_READ 阻塞读
  + SYS_PTR_INJECT 授权生产 + 接管态仲裁（boot 双轨回归锚）
- 光标渲染：compose 执行器顶层 sprite 平面（16×16 箭头 + 热点对位 + 屏域钳制）
  + 焦点切换 Enter/Leave 域联动（格直标强制入账）
- 损伤域：联合域 SYNC 矩形 + commit 批尾单合成 + 上限近邻吸附细化 + 指针 16px 联动
- 时间域：TSC 校准毫秒源（lfence 序列化读）+ wire 事件毫秒戳
- **harbor 机械执行面（M46）**：harbor::ld::exec 机械执行语义核 v0
  （ET_DYN 结构判读 + 装载映射计划面 + 分级缓冲 + GNU 哈希桶链决议 +
  重定位四类写面〔RELATIVE/GLOB_DAT/JUMP_SLOT 惰性/COPY〕+ TLS
  Variant II 布点 + init/fini 互逆序 + dlopen 族 + H-P03 四段打点 +
  auxv 入口契约——t147 活体 147/147）

**可靠性 · 取证**
- #PF 专项取证面（五级现场分级）+ pf-hunt 大批次守候（断点续跑 + 时间预算收批）
- census 败点名内化：无锁原子计数 + 首败签名/rip，串口丢线盲区闭环（遗言面）
- IntWindow 调度锁纪律：42 调用点全量审计，同核 tick↔锁互等死锁族根因封死
- 钉扎拾取护槽三件：Type A/B 簇败族结构性根因收口

## 部署指南

### 1. 准备工具链

Rust stable 1.99.0（`rust-toolchain.toml` 锁定；rustup 会自动按清单补装
rustfmt/clippy 与 `x86_64-unknown-none` 目标）：

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
rustc --version    # 期望 1.99.0
```

国内网络可用 rsproxy 分发源：`RUSTUP_DIST_SERVER=https://rsproxy.cn`
（RUNBOOK §一核对单第 1 项口径）。

### 2. 准备 QEMU 运行时（无 root 解包树）

内核冒烟需要 `qemu-system-x86_64` + seabios，以用户态 dpkg -x 解包树承载
（不写系统目录）：

```bash
sh scripts/rebuild_qemu_runtime.sh          # TUNA 闭包 + dpkg -x → lumina-build/runtime/
# 核对：lumina-build/runtime/qemu-root/extracted/usr/bin/qemu-system-x86_64 --version
```

### 3. 制备 busybox 静态介质

t82/t83/t95 等兼容链活体依赖静态 busybox（无 INTERP 的静态 ELF）：

```bash
sh scripts/busybox-fetch.sh                # SJTU 镜像（BUSYBOX_MIRROR 可覆写）
# 核对：lumina-build/runtime/busybox/busybox 存在且 file 无 INTERP
```

### 4. 构建与门禁

```bash
cargo build --workspace                    # 全仓构建（源码树零产物——target 重定向 lumina-build/）
cargo run -p xtask -- smoke                # 内核 lint + build + QEMU 裸机自检（首次全量重编约 1-2 分钟）
cargo run -p xtask -- ci                   # 完整 11 阶段门禁（推荐提交前跑）
```

门禁期望输出（末三行）：

```
[PASS] S8-smoke (≈55 s)
CI-OK：全部 11 阶段通过（含 S9 报告）
LUMINA-SELFTEST-PASS 134/134
```

### 5. 裸机启动（手动复现冒烟链路）

```bash
cargo build -p lumina-kernel --features boot --release --target x86_64-unknown-none
objcopy -O binary \
  /home/z/my-project/lumina-build/target/x86_64-unknown-none/release/lumina-kernel \
  /home/z/my-project/lumina-build/target/x86_64-unknown-none/release/lumina-kernel.bin

qemu-system-x86_64 -L <seabios> -L <qemu-data> \
  -kernel lumina-kernel.bin -m 256M -display none -no-reboot \
  -serial file:boot.log -device isa-debug-exit,iobase=0xf4,iosize=0x04
# 退出码 33 = 134 项自检全过；boot.log 末行 LUMINA-SELFTEST-PASS 134/134
```

### 6. 环境核对单（开窗前置）

完整七项核对单（工具链/QEMU/seabios/busybox/11 阶段基线/t73 粘滞窗/磁盘余量）
与失败处置见 **docs/RUNBOOK.md §一**；长稳双面板（24h/72h）开窗规程见同文档
§二-§三。

## 门禁命令速查

```bash
cargo run -p xtask -- ci         # 11 阶段全量门禁（fail-fast，提交前必跑）
cargo run -p xtask -- smoke      # 仅内核：lint + build + QEMU 冒烟
cargo run -p xtask -- check      # 仅宿主快速门禁（fmt + clippy + 测试 + 文档 + IDL + lint）
cargo run -p xtask -- lint       # 依赖矩阵对照 + unsafe 白名单扫描（allowlist.toml 引 ADR）
cargo run -p xtask -- idl-gen    # IDL 契约 → 生成物落位
cargo run -p xtask -- idl-check  # 生成物与契约字节级比对
cargo run -p xtask -- longrun    # S10 长稳双面板（LUMINA_LONGRUN_SHORT=1 短窗实证）
```

## 目录结构（源码 / 编译产物 / 日志三分离）

```
lumina-os/                 ← 源码树（保持干爽，永不出现编译产物）
├── Cargo.toml             workspace：19 组件 crate + kernel + xtask
├── CHANGELOG.md           版本变更记录（v0.16.0 起详条目 + 早期沿革回溯补记）
├── LICENSE                MIT
├── releases/              各版本发布说明（v0.18.0 ~ v0.27.0）
├── .cargo/config.toml     target-dir → 源码树之外；内核目标 rustflags
├── rust-toolchain.toml    锁定 stable 1.99.0 + rustfmt/clippy
├── rustfmt.toml           行宽 100（DEV-002 4.1）
├── targets/               x86_64-lumina.json 自定义目标规范
├── crates/                20 crate（19 组件 + kernel）——逐组件定位见下表
├── tools/xtask/           CI 门禁编排 + IDL 生成器
├── docs/                  SPEC/DEV/ART/PORT 四手册 + ROADMAP/METRICS/
│                          MATURITY/RUNBOOK + adr/ 八篇裁决
└── scripts/               pf-hunt 守候、QEMU 运行时重建、ELF 编译链、报告图生成

lumina-build/              ← 编译产物 + 日志 + 报告（源码树外，不入库）
├── target/                cargo 产物（.cargo/config.toml 重定向至此）
├── runtime/               QEMU 解包树 + busybox 介质
├── pf-evidence/           pf-hunt 逐轮证据
└── logs/ + reports/       devlog + 每步命令日志 + ci-summary 报告
```

### 组件 crate 速览

| crate | 定位 | 关键词 |
|---|---|---|
| ostd | unsafe 基元层（全仓唯一白名单层） | hw · mm · sync · time · task |
| kernel | 内核映像（framekernel 本体） | 调度 · VFS · fb 合成 · 输入 · 134 项自检 |
| bedrock | 磐基契约层 | syscall ABI · TLV · LXE1 · 同步原语 |
| quill | 终端文本规程纯函数 | console 翻译核 · tty 行分类 |
| harbor | libc 符号面（forbid unsafe） | errno · string · ctype · stdlib |
| vanguard | 能力模型 | 权限位 · 派生收窄 · 注入矩阵 |
| meridian | 监管者 | dispatcher · IDL 契约闸 |
| conduit | Linux UAPI 快照 | 20 结构布局双闸 · errno/flags 转换器 |
| crystal | 文件系统 | 格式 v1 · WAL · COW B-tree · O(1) 快照 |
| pulse | 网络协议面 | UDP/TCP 编解码 · 端口表 |
| weave | 包管理 | 语义版本 · 代际事务 · 对象库 · LWP1 |
| morse | 键盘翻译纯函数 | scancode set 1 · evdev |
| power | 电源策略纯函数 | 三阶段策略 · 低电量回退 |
| loom | Elm 架构 | Model/Msg/update/view · 约束求解 |
| ripple | 弹簧动画 | 170/26 · 300/30 半隐式欧拉 |
| glyph | 图标渲染 | 24/48/96 同源缩放 · IconDef |
| mirror | 损伤跟踪 | 并集合并 · 近邻吸附 · 16px 网格 |
| prism | 显示栈合成 | z 序仲裁 · 交盒裁剪 · Stack::blend |
| cascade | 外壳语义 | 四态机 · 工作区 · master-stack 平铺 |
| aurora | 应用框架 | .luapp 校验 · 六态生命周期 · SDK |

## 文档体系（唯一事实源）

| 文档 | 编号 | 说明 |
|---|---|---|
| 《指标与规范手册》v1.2.0 | LUM-SPEC-001 | 指标、接口 ABI、验收门禁（事实源） |
| 《系统开发指南》v1.2.0 | LUM-DEV-002 | 工作流、编码规范、组件实战 |
| 《美术设计指南》v1.2.0 | LUM-ART-003 | 流曜（Fluid Glass）视觉规格 |
| 《语言移植与支持指南》v1.0.0 | LUM-PORT-004 | 内核原生 ABI 的语言接入 |
| 组件开发细则（15 册） | LUM-DEV-〈组件代码〉-001 | 单组件深度细则 |
| ROADMAP / METRICS / MATURITY / RUNBOOK | — | 里程碑台账 · 指标映射 · 成熟度 · 长稳规程 |

冲突裁决：细则可更严不可更宽；数值冲突以 SPEC 为准（互引约定见 SPEC 0.5 节）。

## 版本谱系（v0.2.0 → v0.27.0 全谱 tag）

| 版本 | 里程碑 | 要点 |
|---|---|---|
| v0.2.0 | M2（回溯过程记录版） | multiboot1 裸机启动闭环，七项自检全绿 |
| v0.3.0–v0.8.0 | M3–M8 | 内存/中断/任务 → SMP → per-CPU 调度 → swap → syscall 栈 |
| v0.9.0 | M9 | 进程模型 + 换页异步化 + 优先级老化 |
| v0.10.0 / v0.10.1 | M10 + hotfix | tick 账户 / 阻塞态 / waitpid 雏形 |
| v0.11.0–v0.15.0 | 真链早期定版 | 云盘包重建（VFS 骨架移植入真链） |
| v0.16.0–v0.18.0 | M15–M17 | 目录面深化 · TSC 纳秒 · 文件创建 + Weave 映像 + 栈增长 |
| v0.18.0 | M17 | 持久化存储面 + readdir 稳定 cookie + mount 占用检查 |
| v0.19.0–v0.21.0 | M18–M20 | #PF 取证面五级 → 家族三根因 → 根因闭环（取证→标本→对号→修复） |
| v0.22.0 | M21 | 钉扎拾取护槽 + pickup_sentinel + Harbor free-list |
| v0.23.0 | M22 | 稳定性收口季：census 败点名内化 + 六族根因收口 + [B] 猎场 v2.2 |
| v0.24.0 | M24 | 服务边界元年：ADR 八篇 + Meridian 首割 + IDL 纪律 + lint 台账 |
| v0.25.0 | M25–M27 | Conduit 20 结构双闸 → Crystal FS 首割 → 网络栈收口（UDP/TCP） |
| v0.26.0 | M29–M31 | Harbor libc 首版 → 桌面骨架（Loom/Cascade/Glyph）→ 自举预备 |
| v0.27.0 | M32–M41 | 九里程碑连发（Aurora SDK → busybox 兼容 → 服务化 → TCP → fb 电气化 → 竞态根治）+ M41 收官 + 八步发布流水线闭环 |
| v0.38.0 | M46 | harbor 机械执行面四笔（ld-lumina.so 交付批 + 真机回填执行面 + DPMS 背光语义面 + 长稳记录底稿）；自检 146→147，双面板 195→201 |
| v0.41.0 | M49 | 五候选全开工轮（harbor 收口〔dlclose/fini/TLS 执行域——六族全谱闭环〕+ 基准族 H-P02/H-P03/H-P05 + 进程组/会话域 + TCP 重传面补全 + 残余窗口族定性）；自检 152→156，ABI v0.25，双面板 229→245 |
| v0.42.0 | M50 | 桌面可用性跃迁轮（EACCES exec 记账域〔ABI v0.26〕+ xdg_shell 电气闭环〔可开应用窗〕+ 文本渲染面 + musl 动态全链真件谱→真执行〔真实 ld-musl ring3 电气贯通〕+ IOPB 挂 TSS 硬件面）；自检 156→161，ABI v0.25→v0.26，双面板 245→265，MATURITY v12 7.1〔等权复归口径〕 |
| v0.43.0 | M51 | 用户态 exec 动态族 + 矢量字体栅格化 + xdg_popup 尺寸交互族 + 真实 NIC 驱动轮（musl SYS_EXEC 动态分流〔ring3 端到端〕+ glyph::vecfont 8bpp AA + positioner/popup 双接口 + size-configure 车道 + e1000 全链 + ARP 电气回环）；自检 163→165，ABI v0.26 维持，双面板 273→282，MATURITY v13 7.2〔等权合成〕 |
| v0.44.0 | M52 | e1000 中断面 + popup 约束域收口 + GPU 加速车道 + 硬件 Vulkan 队列 + 真机 PCI 口径复评面轮（IOAPIC 路由基础设施〔GSI 风暴揭雷翻账 edge+high〕+ place_in_bounds 官方施策序 + v3 reposition + Vulkan vkCmd* 同构三域 + HwQueue ICD 前置闸 + RouteProfile 口径参数化〔0xa000〕）；自检 167→170，ABI v0.26 维持，双面板 291→303，MATURITY v14 7.2 维持〔分项如实升〕 |
| v0.45.0 | M53 | e1000↔pulse ConnTable 连接表驱动纵深 + 状态族 activated/tiled 枚举域扩展轮（pulse::tcp 五面承接〔组帧/查表/状态/闸/定时+记账〕+ 三相回环之上的 TCP 全握手八拍〔ConnTable 双槽回环孪生会话〕+ 决策核焦点/tiled 扩域〔states 数组 4→8 槽〕+ set_tiled 布局政策域 API）；自检 172→174，ABI v0.26 维持，双面板 312→321，prism 宿主 72→74，MATURITY v15 = 7.3〔分项如实升〕 |
| v0.40.0 | M48 | PLT/GOT 惰性绑定电气执行 + dlsym 跨模块查找电气面 + init_array 执行域 + 真机三实测开工；自检 149→152，ABI v0.24，双面板 213→229 |
| v0.39.0 | M47 | 装载计划消费面 + ld-lumina.so 本体 + dlopen 真消费面三笔；自检 148→149，ABI v0.24，双面板 207→213 |
| 开发线 | M42 用户态桌面链 | **35 笔逐笔落账**（三阶段 + 卫生/损伤/光标/驱动/滚轮/焦点/键盘语义批次）；自检 100→134，ABI v0.23，双面板 130 标记 |
| 开发线 | M43–M45 | **M43 六批 + M44 三批 + M45 四笔**（输入链收口/真机窗口对账/MPMC 零锁化/harbor 语义核开工）；自检 134→146，双面板 130→195，v0.37.0 定版 |
| 开发线 | M46 harbor 机械执行面 | **四笔落账**（LDEXEC49 交付批 + RECON50 回填执行面 + DPMS51 背光语义面 + LONGRUN52 记录底稿）；自检 146→**147**，双面板 195→**201**，v0.38.0 定版 |
| 开发线 | M47 装载计划消费面 + dlopen 真消费面 | **两笔落账**（LDCONS53 双电气域 ABI v0.24 + exec_plan 消费面 + ld-lumina.so 本体真件 + DLOPEN54 dlopen 真消费面〔DT_NEEDED 装载序 + ring3 自装载链〕+ liblumina-core.so 依赖库真件）；自检 148→**149**，双面板 207→**213**，v0.39.0 定版 |
| 开发线 | M54 开工批 | **笔99 SERLOCK94 + 笔100 AHCIE95 + 笔101 HIDPIPE96 三笔落账**（跨核串口行级锁 irqsave——t124 撕行收口 + SATA AHCI 电气 IDENTIFY 0xEC 真车道 sectors==8192 金值 + HID 统一消费面 boot 报告翻译面——PS/2 合流桥臂；USB 真件车道挂账如实）；自检 174→**177**，双面板 321→**332** |
| 开发线 | M55 USB 栈重建批 | **笔102 XHCIRE97 + 笔103 XHIDEV98 双笔落账**（xHCI bring-up 电气链〔probe→HCRST→DCBAA/命令环/事件环→R/S→端口走查→三段命令链〕+ EP1 真件字节流车道〔QMP 注入 'a' → usb-kbd boot 报告 8 B 真字节流 → morse::hid 合流 usage 0x04→evdev 30→wl 38〕；QEMU hcd-xhci.c 源码实录揭雷十三例随批）；自检 177→**179**，双面板 332→**340** |
| 开发线 | M56 DNS 纵深批 | **笔105 DNSDEEP99 单笔落账**（pulse::dns RFC 1035 解析面〔报文头 12 B 位域 + 查询组帧 RD=1 + QNAME 标签编码/解码——指针压缩 0xC0 严格前向 + 跳数界 16 + 输出界 64 B〕+ CNAME 跟进链 ≤8 跳链成员闭包 + 应答缓存域定容 8 目 TTL 过期四相计账；宿主 cargo test pulse::dns::tests 双核同源）；自检 179→**180**，双面板 340→**344** |
| 开发线 | M57 开工批 | **笔106 AHCIRW 单笔落账**（AHCI 读/写扇区真车道纵深——WRITE DMA EXT (0x35) → READ DMA EXT (0x25) 真件盘面 4 KiB 数据域回环〔8 扇区单 PRDT + LBA 1000 中段锚 + 每命令单生命周期〕+ LBA48 CFIS 真序打包核〔Linux libata/QEMU 双源实录〕+ 命令头 W 位分道 + 图样发生器单事实源；揭雷两例随批〔FIS 布局自造雷 + CT_OFF 二次偏移雷——FIS dump 实录翻账〕）；自检 180→**181**，双面板 344→**349** |
| 开发线 | M58 开工批 | **笔107 AHCIMPRD + 笔108 AHCIFLUSH + 笔109 XHCIIRQ 三笔落账**（multi-PRDT 分段车道〔8 目混合异宽 4K/2K/1K/512B 18944 B=37 扇区 WRITE/READ DMA EXT 回环——跨段全局字序图样 + 双份帧域隔离 + 分段算术语义核〕+ FLUSH CACHE EXT 真车道〔无数据段命令域 + write→flush 持久化序 + flush 后只读回读对账〕+ xHCI 中断化〔PCI INTx LevelLow 路由——pin=1 line=10 entry_lo=0xa045 金值 + INTE/IE/IMOD 三条件武装 + 桥钩子 IP 清位计数 + ERDP|EHB 消费侧回写纪律 + QMP 注入臂 B 真件报告中断交付 irq=2 spur=0 + usage 0x05 → evdev 31 → wl 39 金值链〕）；自检 181→**184**，双面板 349→**363** |
| 开发线 | M59 开工批 | **笔110 AHCINCQ + 笔111 XHICHD + 笔112 USBHUB 三笔落账**（AHCI NCQ/FPDMA 队列域〔双 FPDMA 同拍在飞——SACT RW1 先置 + 排队即清 CI 实录判据 + SDB FIS 0xA1/0x40/payload 取证 + 双域对账 mism=0 + NCQFrame 口径语义核〕+ xHCI 链式 TRB TD〔34 B 跨缓冲双 TRB 数据段 + CHAIN bit4 TD 界 + 单目对照臂逐位对账 + RING_N 16→64 扩容〕+ USB 集线器域开工〔usb-hub 拓扑 + bDeviceClass 0x09 判读分臂 + hub 描述符/端口域/位图拉取 + RouteString 承载第二槽 Address——QEMU xhci_lookup_uport path 匹配实录 + t179/t184 真件车道经集线器路由域〕）；自检 184→**197**，双面板 363→**376** |
| 开发线 | M59 续批 | **笔113 AHCINCQ2 + 笔114 XHCWRAP + 笔115 USBHUB2 三笔落账**（NCQ 深度扩域〔8 tag 深队列双拍写读——SACT=0xFF 全队列位图 + 排队即清 + 8192 字全谱零失配 + SDB finished 位图合法域取证 + 8 命令表单帧布点算术〕+ xHCI 链式 TD 跨环回绕〔命令环 NOOP 填充回绕（type 23 即时消费域）+ EP0 链式 TD Link 嵌域三路穿透 + post 自动回绕基础设施（环末 Link 布点 + TC toggle 翻转 + idx 归零）+ Link@63 参数化收口（扩容遗迹翻账）〕+ USB 集线器多端口域〔8 端口全谱扫描矩阵（p1=0x0103/p2..8=0x0100 金值）+ 空口复位臂 no-op 实录 + 清域二次扫描幂等域〕）；自检 197→**211**，双面板 376→**390** |
| 开发线 | M53 开工批 | **笔95 E1KNET82 + 笔96 XDGSTAT83 双笔落账**（e1000↔pulse 接线——TX 组帧/RX 分派闸/三相电气回环；xdg_toplevel 状态族消费面——SIG 五请求 + 决策核 + 会话域五臂 + state_q 冲刷）；自检 170→**172**，双面板 303→**312**，v0.45.0 定版随 M53 收尾 |

最新发布：**[Release v0.45.0](../../releases)**——src / artifacts / RELEASE_NOTES /
SHA256SUMS 四资产。M51 用户态 exec 动态族/矢量字体/xdg_popup 尺寸交互族/真实
GPU 加速车道/popup 约束域/e1000 中断面三域进度随里程碑收口定版（HEAD 门禁 CI-OK 全绿，冒烟 168/168）。

## 工程纪律

- **unsafe 收口**：全仓 unsafe 仅存在于 `ostd`、`harbor` 分配器契约、
  `kernel::boot` 启动汇编与 `bedrock::sync`（登记例外）四层白名单内，逐处
  携带 SAFETY 四行注释；14 协议与策略 crate `forbid(unsafe_code)` 密度 0；
  `unsafe_op_in_unsafe_fn = deny` 全仓生效。
- **生产路径零 unwrap/expect**：workspace clippy `unwrap_used/expect_used = deny`，
  测试模块显式豁免（DEV-002 第四章）。
- **panic = abort**：release 配置全局生效。
- **依赖方向**：ostd → {harbor, vanguard} → bedrock；用户态 crate 零内核依赖。
- **可复现数值**：Ripple 弹簧、Loom 网格、Glyph 档位与美术指南逐项一致，改动须联合评审。

## License

以 [MIT License](LICENSE) 发布。Copyright (c) 2026 BeiXiangGuMao（Lumina OS 项目）。
