# Lumina OS · 曜光系统

> **100% Rust 打造的桌面操作系统，从裸机引导到 Wayland 桌面，一条工具链直达。**
> 无 Linux 内核、无 C 运行时依赖、无第三方 OS 组件——257 项裸机自检逐项验尸，
> 每一行金值都有串口证据可查。

[![selftest](https://img.shields.io/badge/selftest-257%2F257-brightgreen)](docs/MATURITY.md)
[![abi](https://img.shields.io/badge/ABI-v0.27-blue)](crates/bedrock/src/abi.rs)
[![rust](https://img.shields.io/badge/rust-1.99.0%20%2B%20no__std-orange)](rust-toolchain.toml)
[![qemu](https://img.shields.io/badge/boot-QEMU%20%7C%20multiboot1-9cf)](#快速开始)

---

## 它是什么

Lumina OS 是一台**完整可跑的桌面电脑**：x86_64 裸机 multiboot1 引导 → 双核 SMP
内核（四级页表 / 抢占调度 / swap 换页 / 能力化 IPC / ring3 进程）→ 用户态桌面链
（Wayland 合成器 waycomp / xdg_shell 窗口族 / 矢量字体 / 键鼠输入链）→ busybox
与 musl 动态程序在自研动态链接器 ld-lumina.so 上真执行（dlopen/dlsym/TLS/
PLT-GOT 全链）。存储走 AHCI NCQ、网络走 e1000 真件、输入走 xHCI USB——
每条车道都对仿真器件的真实字节流负责，**报告字节来自器件硬件域，不是内核合成**。

```
┌────────────────────────── ring 3 · 用户态桌面链 ──────────────────────────┐
│  waycomp 合成器   prism Wayland 协议   glyph 矢量字体   morse 键鼠翻译    │
│  busybox / musl 真件  ·  ld-lumina.so 动态链接器（dlopen/TLS/PLT-GOT）    │
│  lumina_window 堆叠序扩展协议（真公告 global + 客户端 raise/lower/activate）  │
├────────────────────────── 系统调用边界 · ABI v0.27 ────────────────────────┤
│  crystal 文件系统(WAL)   loom 工作区/平铺   cascade 布局政策   pulse TCP/IP │
├────────────────────────── ring 0 · 内核基座 ───────────────────────────────┤
│  ostd 硬件抽象   bedrock ABI/IPC   harbor 装载器   vmm 四级页表+swap      │
│  task 双核 SMP 抢占   cap 能力 IPC   fb 1080p LFB 合成执行器               │
│  klog 结构化日志环形账面（等级四域 + 域标签 + 时戳 + 楼层过滤）            │
├────────────────────────── 驱动真件车道 ────────────────────────────────────┤
│  AHCI：NCQ/FPDMA 队列 · multi-PRDT · 64 扇区齐宽满额批 · 错误恢复 · 双盘   │
│  xHCI：链式 TRB · 中断化 · 三级集线器级联 · usb-kbd/mouse 真件字节流       │
│  e1000：TX/RX 描述符环 · 中断面 · ConnTable 拥塞面（快速重传/SACK）        │
└───────────────────────────────────────────────────────────────────────────┘
```

**21 个 workspace 成员**（19 组件 crate + 内核 + xtask 构建器）——子系统按 crate
划分，桌面链全部跑在用户态，内核保持 framekernel 精瘦面。

## 数字说话

| 指标 | 值 | 证据面 |
|---|---|---|
| 裸机自检 | **257/257**（QEMU 退出码 33 自动验收） | census 逐件账单 + 串口短行内化 |
| CI 冒烟标记 | S8 required **675** + longrun **683** 双面板 | xtask 逐标记串口断言 |
| 宿主单元测试 | 全 workspace 绿（prism 76 / kernel 108 / …） | `cargo test` S4 门禁 |
| 系统调用 ABI | v0.27 | bedrock::abi 契约表 |
| 一轮冒烟 | 约 7 分钟（11 阶段 fail-fast） | `cargo run -p xtask -- smoke` |
| 真机窗口批次 | **R1-R8 实测回填在环**（协议档 v1.4） | docs/REALHW-WINDOW-M48.md |

少数时序敏感自检在宿主高负载下会轮换摆动（残窗族 22 成员既录名单，冷却复跑
口径在案，机器归因分级 ROTATION-POOL——非内核缺陷）。

## 功能状态

| 模块 | 状态 | 说明 |
|---|---|---|
| 内核基座 | ✅ 可用 | 内存/进程/SMP/IPC/syscall；swap 换页、进程组/会话、权限与 exec 记账 |
| 显示与绘制序 | ✅ 可用 | 1080p LFB；堆叠序 zorder 环 → 像素绘制 z 单事实源接线（点谁谁在顶）；**lumina_window v1 常驻真公告**（registry 六目 192 B）+ 客户端域显式堆叠序请求面（registry bind 真车道 + raise/lower/activate + 焦点跟随）；布局政策 Cascade/Tiled 金值；光标 sprite 顶层平面；**物理机专属窗像素级渲染接线**（pmwin 窗槽 → fb 合成执行器窗格：标题带/边框像素面 + 内域透明 HUD，t223 屏域读回金值）|
| USB（xHCI） | ✅ 可用 | 链式 TRB、中断化、三级集线器级联；HID 键盘/鼠标真件车道；**HID 通用描述符链走查**（复合 dongle/报告谱器件承载——固定偏移雷收口）+ **report descriptor 真件解析 + usage 键控精判**（X@1/Y@2/Wheel@3 精确偏移——真件 64 B 五钮三轴对账）；**RTL8152 USB 网卡全栈**（识别域〔VID/PID 识别闸 + bulk 端点三元组 + OCP 寄存器语义 + 真件挂载臂〕+ **数据面**〔RX/TX 聚合描述符 + up 序列 exit_oob→first_init→enable + **e1000 线路替身模拟域**——浏览器经 RTL8152 车道访问网址 e2e 实证 + 帧级端口分流承载 pulse/ConnTable/浏览器全栈〕+ **PHY 自协商**〔MDIO/MMD 寻址 + set_speed 十二拍补丁表 + 影子寄存器模拟〕+ **TX 多包聚合**〔突发簇一 URB〕+ **EP3 中断驱动**〔武装/单目收割零忙等〕） |
| 块设备（AHCI） | ✅ 可用 | 读写扇区、multi-PRDT、FLUSH；NCQ/FPDMA 深度队列与错误恢复；**64 扇区齐宽满额批车道**（8 目×4 KiB 单命令 DMA + 盘外 OOB 探针 fail-visible）；双盘并行车道 |
| 文件系统 | ✅ 可用 | crystal 格式 v1：WAL、快照、校验和 |
| shell 与用户程序 | ✅ 可用 | ash 交互 shell；busybox 静态运行；musl 动态程序真执行（自研 ld-lumina.so）；**桌面控制台 26 命令面**（文件族 pwd/cd/ls/cat/mkdir/rm/ren/touch/cp/mv + 历史环/Tab 补全 + **disk/mkfs 挂载链** + **ping/ifconfig 网络面**）；**文本编辑器 v6**（**语法高亮底纹**〔Rust 词法 26 词关键词谱 + 字符串/数字/注释四词类——同类段聚合 13 段容量闸 + 底纹带低浓度先绘 + Ctrl+L 开关〕 + 自由滚动 + 增量写 + 查找〔Ctrl+F 步进环绕高亮〕 + 查找替换〔Ctrl+R 双字段/Tab 切换/Enter 单发/Ctrl+A 全量——选区作用域〕 + 选区〔Shift 键族扩展/锚保持/Ctrl+A 全选/Esc 三层分层〕 + 行级剪贴板〔无选区谱〕 + 字符级剪贴板〔选区 Ctrl+C/X/V——跨行序列化/切接/多行原子插入〕 + 撤销栈〔Ctrl+Z 16 拍回滚——堆域快照环〕 + **重做〔Ctrl+Y 前滚——undo/redo 互逆对拍 + 分支退役〕** + 行号栏〔右对齐两列 + 滚动同步〕 + **行跳转〔Ctrl+G 行域——1 基行号/钳末行/视口跟随〕**）+ **文件管理器 v6**（**双窗格**〔Tab 开/切/Esc 分层 + A/B 并列独立目录域〕 + **属性面板**〔右列 168px 玻璃卡——目录聚合/选区聚合/首名项详查〕 + **跨窗格拖放**〔源/目标目录显参 + 同窗格原谱维持〕 + 滚动/重命名/右键新建/cp 复制〔目录树递归 + force/skip/keep 覆盖谱〕/mv 移动〔force/skip/keep 覆盖谱〕 + 多选〔Ctrl+点击/Ctrl+A 全选/Ctrl+C/V 跨目录漫游粘贴〕 + 范围选〔Shift+点击锚区间〕 + 拖放〔行拖至目录/上溯行 + **目录源递归搬移** + **Ask 覆盖确认通道〔overwrite y/n〕**〕）on LFS1〔**多源探测链——实机硬盘/AHCI/IDE/ramdisk 兜底**〕 |
| 网络 | ✅ 可用 | e1000 真件（**fastboot 桌面域武装——ping/ifconfig 实机即用**）；TCP 全谱（握手/重传/零窗探测/被动关闭/快速重传/SACK/连接表拥塞面）；内核 TCP 回显服务（大载荷 + RTO 重传臂 + 幽灵 SYN 硬化域四件）；DNS（CNAME/缓存）；**ping ICMP 回声命令面 + ifconfig 四元** |
| GPU 加速车道 | ✅ 可用（实验） | Fill/Blit/Blend 命令面；**桌面渲染接线〔Fill/Blend 批量执行核——与逐像素谱逐位恒等 + GPUDESK 周期证据行〕**；ICD 清单扫描（真机 ICD 收口挂账） |
| 物理真机 | 🔜 挂账 | R1-R8 真机窗口域实测已回填（v1.4）；物理机专属窗窗面成像 + 像素级渲染接线已落域（真机窗 bit24=1 六窗齐现即像素面上屏）；物理值随物理窗口批次清账 |

## 快速开始

```bash
git clone https://github.com/BeiXiangGuMao/LuminaOS.git && cd LuminaOS
bash scripts/env-setup.sh          # 一键环境复原：Rust 1.99.0 + QEMU 用户态闭包 + busybox 真件（幂等）
cargo run -p xtask -- smoke        # 内核 lint/build + QEMU 裸机自检（退出码 33 = 通过）
```

- 工具链由 rust-toolchain.toml 锁定，rustup 检出即自动对齐。
- 环境预检出问题先跑 `cargo run -p xtask -- doctor`，按修复提示逐项处理。
- 全门禁（11 阶段）用 `cargo run -p xtask -- ci`；只跑宿主快检用 `-- check`。
- 产物与源码分离：编译产物、日志、盘面统一落在克隆位置同级的 `lumina-build/`。

## 一键可执行镜像

```bash
cargo run -p xtask -- image
```

产物在 `lumina-build/artifacts/`：

- `lumina-os-image-v0.53.0.tar.gz`，解包后含：
  - `lumina-kernel.bin`——multiboot1 裸映像（32 位可装载）
  - `initrd/`——multiboot module 四件（busybox 静态、busybox-dynamic、musl
    loader、DejaVu 字体）
  - `run-qemu.sh`——一键启动；设备拓扑与 CI 冒烟一致（双 IDE 盘 + AHCI 试验
    盘 + 双网卡 + xHCI 三级集线器链 + usb-kbd + usb-mouse）
  - `README.txt` 与 `SHA256SUMS`

```bash
tar xzf lumina-os-image-v0.53.0.tar.gz && cd lumina-os-image-v0.53.0
sh run-qemu.sh                     # 图形窗 + 串口控制台（前台）
LUMINA_DISPLAY=none sh run-qemu.sh # 无显示环境
```

镜像不依赖沙盒：QEMU 从 PATH 取（或 `LUMINA_QEMU` 指定），盘面首跑自动创建。

## 一键可引导 ISO

```bash
cargo run -p xtask -- iso            # 构建 lumina-os-v0.53.0.iso
cargo run -p xtask -- iso --boot-test # 构建 + QEMU 双固件引导实测（BIOS+UEFI）
```

产物在 `lumina-build/artifacts/image/lumina-os-v0.53.0.iso`（约 13 MiB，
CD/DVD 刻录 + USB dd 双引导形态——BIOS + UEFI x64 双域：isohybrid MBR +
GPT ESP 随行）。ISO 内嵌 multiboot1 裸映像 + multiboot2 内核 ELF +
module 四件（与 image 包同谱），BIOS 引导器 = ISOLINUX `mboot.c32`，
UEFI 引导器 = GRUB EFI `multiboot2`（`EFI/BOOT/BOOTX64.EFI` memdisk cfg
内嵌 desktop 旗标）。`--boot-test` 判据三阶 = 串口 `LUMINA-CENSUS`（引导
链贯通）+ `LUMINA-BOOTPERF`（桌面常驻域抵达）+ `LUMINA-DESKTOP-BEAT`×2
（GUI 活体心跳）；性能/运行参数落 `logs/iso-bootperf-{bios,efi}.log`，
串口全文落 `logs/iso-boottest-{bios,efi}.log`。

### M69 双入口引导菜单（v0.54.0 起——缺省翻案 Fast Desktop）

ISO 引导菜单提供两个入口（BIOS `boot:` 提示符 / UEFI GRUB 菜单，**缺省
自动走 Fast Desktop**——菜单等待 1s）：

- **缺省入口（Fast Desktop）**：跳过自检套件，desktop-first 最小集
  （中断/定时器/任务/抢占 + vmm + fb 双车道链 + stage 成面 + 桌面
  face 上屏）直入桌面——**内核侧实测 ~360ms 桌面可见**（QEMU TCG 口
  径；菜单 1s + 内核 ~0.4s ≈ 总抵达 ~1.5s）。服务谱（VFS/织网/SVC/
  IPC/waycomp/aux/wheel）延后至桌面常驻环逐拍步进（~6.3s 收口），
  BEAT 心跳流不断流。
- **全谱自检入口**（BIOS 键入 `lumina` 回车 / UEFI 菜单第二项）：
  全谱 230 件自检 + 桌面常驻域（发布判据域）；自检非全绿时桌面仍
  入场（`degraded=true` 标注 + 逐件 `[FAIL]` 行 fail-visible 原貌）。

单核与多核均支持：**Fast Desktop 缺省入口即单核推荐主路径**（~360ms
桌面抵达、零自检依赖）；全谱自检域在单核下存在既录 SMP 族 fail-visible
败项 + sched 锁同核重入族死锁挂账（M67 t112 谱同族——独立诊断批次裁
决中），双核域全谱绿轮维持。

### 显示三车道链（M70 起——M71 规范收口）

内核 fb bring-up 链（车道优先序）：**MB2 引导器帧缓冲**〔GRUB EFI
GOP/VBE 固件祝福模式——真机 UEFI 域主车道，内核 MB2 头 framebuffer
请求 tag 触发图形模式交接；32bpp 掩码 xRGB 采纳契约〕→ **stdvga dispi**
〔QEMU 参考域〕→ **VMware SVGA II**〔PCI 15ad:0405——BAR0=I/O 端口对/
BAR1=VRAM（Linux vmwgfx 源谱定谳，M70 记档勘误）+ I/O 基址三梯
BAR0→BAR2→0x4560 + SVGA II ID 握手 fail-closed 兜底〕。**M71 规范
收口**（m70fix 后实机仍黑屏判因根修——svga_interface.txt/参考驱动/
vmwgfx 三源对账）：GFB 基址 = BAR1 + `SVGA_REG_FB_OFFSET` 读回（废弃
寄存器 FB_START 读写全退役）+ pitch 读回消费（PITCHLOCK 域真相源）+
几何梯子（1920×1080→800×600 逐级下探——实机 MAX 几何小屏域承载）+
TRACES 显式使能 + setmode 参考驱动化最小序列；三车道整拒域 fail-visible
显示横幅（MB2 fb 直绘 + VGA 文本双通道——黑屏→可判读翻案）+ panic
帧缓冲直绘。pitch/bpp/几何运行时化全链（4K 域 32 MiB 画布覆盖）。

### 桌面输入车道 + 流曜 face + 桌面窗口系统（M72–M75——实机鼠标根修×2 + 美术指南落地 + 窗口交互 + 交互控制台）

**M72 实机鼠标死锁根修**（判因定谳）：aux 消费泵 `aux_pump` 与光标
sprite 联动原唯一消费面 = waycomp 会话环——无 Wayland 客户端桌面
（实机 ap:0）accept 永久阻塞 → AUX_RING 溢出 → 光标死。修法 = 桌面
常驻环 **10ms 输入子拍轮询**（`desktop_input_poll`：aux 泵 + 光标
sprite 会话无关车道 `cursor_sprite_service` + Dock 悬停联动；
`LUMINA-INPUT-DESKTOP-LANE` 证据行）+ `aux_boot_settle` 应答窗超限
收口（实机 ACK/ID 节奏谱防御）+ 光标种子屏幕中心。

**M73 实机「鼠标只能动一下」根修**（判因定谳）：`ptr_motion_produce`/
`input_pointer_motion_isr` 中光标态寄存 `cursor_store` 受 `PTR_Q`（深
16）受理闸门控——实机无客户端桌面队列永无人排空，16 个鼠标包后光标
态**永久冻结**（M72 判官域注入量未过阈值的盲区）。修法 = **光标态
无条件化**（坐标 = 状态面 ≠ 事件面，队满只丢事件流不冻光标态）+
**响应式早断子拍**（忙等内 `aux_pending() > 0` 即破等即刻泵——光标
延迟 <1ms）+ 拍窗双半段 250ms（时钟/活内容 4Hz 刷新）。**长时饱和
e2e 实测**（300 包 × 10Hz 连续 30s = 18.75× 队深——光标位流全程推进
+1558px、尾段仍 +200px、终位像素精确落位，修复前 16 包即停摆）。

**M73 桌面窗口系统**（会话无关窗口车道——「功能不全」收口）：内核态
face 域软件渲染三 app 窗——**Terminal**（klog 环尾行活体流 4Hz）/
**Files**（/bin vfs 探针清单真实字节计数）/**System**（七行活体指标
含 mouse 四元健康度直读）；交互全链 = Dock 槽点击开/关窗 + close 槽
全关 + **标题栏拖拽**（40ms 节流重绘）+ 窗体 close 钮 + 点击焦点顶置
（z 序）+ Dock 活性点指示；渲染纪律 = 窗体自底面恢复（玻璃透纯桌面
渐变）+ z 序遮蔽闸（活内容仅顶层/无遮挡窗刷新）+ 区域恢复原语
`desktop_bg_restore`（壁纸 + 极光带逐像素数学重放）。**PS/2 真件交互
e2e 实测 PASS**（开窗/关闭/拖拽 +120px 落位/恢复全链像素断言）。

**流曜 Fluid Glass 桌面**（LUM-ART-003 落地首割 + M73 二割）：四停渐变
壁纸（深夜幕→曜紫→靛蓝→深海）+ 三条极光带 + Panel 48px（品牌/工作区
2×3 点阵/状态/时钟）+ Dock 72px 悬浮圆角玻璃舱（r-2xl + glyph 48 档图
标四枚〔terminal = `>_` 提示符纯形〕+ **macOS 式邻近放大〔悬停 1.05 峰值/邻槽半峰
1.025/|d|≥2 归一——单调衰减序〕** + 活性点）+
Hero 玻璃卡（wordmark + 渐变下划线 + **投影景深双层** + **信息块整块
居中**）+ 工作区活动点 BEAT 呼吸 + 标签/次级文本对比度提亮。暗色白纱
玻璃三档（Panel 13% / Dock 15% / 卡 19%——指南表 2-3）+ 高光描边；绘
制原语四件随批（stage_px_blend / stage_round_span /
stage_fill_round_blend / stage_round_stroke）。**窗口升入动画**（y_off 24→0 SNAPPY 弹簧步进——iOS 式入场动效）
+ **桌面渲染 GPU 命令管线接线**（Fill/Blend 行级批量执行核——GPUDESK
周期证据行）。桌面 face（M70 美化改版
→ M72 流曜重塑 → M73 窗口化）入场即真画面，BEAT 行 `ticks` 每拍递增
= GUI 活体自证。像素级验证域：`-vga vmware` 流曜全采样精确（含 M73
投影带/活性点暗态升谱）+ OVMF UEFI 回退谱 + 横幅车道 + 温复位二次引
导 + **PS/2 鼠标长时饱和/交互双 e2e**，全部 PASS（证据日志随 v0.55.0
交付）。

ISO 工具链 = xorriso 单一构建器（完整性闸 fail-visible——ISOLINUX 件闸 +
EFI 模块闸 + mtools 闸，零静默回退）。系统 PATH 与 `LUMINA_ISO_CLOSURE`
用户态闭包双域。无 root 环境缺工具时 `sh scripts/iso-closure.sh` 一次复原
（apt 闭包下载 + dpkg 解包，与 QEMU 闭包同谱——BIOS+UEFI 全谱：xorriso +
ISOLINUX + grub EFI 三件套 + mtools + OVMF）；`sh scripts/env-setup.sh`
的 iso 段自动回填。

### M76 六合一批：控制台纵深 + 文件面 + 系统控制 + 文件管理器 + 编辑器 + LFS1 持久化闭环（v0.57.0）

**控制台纵深**（M76-DEPTH）：命令历史环（8 条 ↑↓ 导航 + 草稿保持 + 逐顶
去重）+ Tab 补全（命令名谱 / `open` app 名 / CWD 目录项三源——唯一候
选替换 + 多义候选行）+ 参数谱（`DESKCON_CMDS` 十八命令名册单源：
`help` 清单 / `help <cmd>` 用法行 / 补全候选三面同源）+ 方向键电气域
（E0 双字节序列 → 哨兵 0x81..0x84）+ Ctrl 修饰面（Ctrl+S 保存键）。

**文件面 + 系统控制**：`pwd`/`cd`/`ls`/`cat`/`mkdir`/`rm` 六命令（单一
CWD 单事实源 + 词法规范化——`..` 鉗根/点段/斜杠收编/64B·16 段界）+
`reboot`（8042 复位脉冲——e2e 真复位域）+ `open`（五 app 开窗派发）+
`edit`（编辑器入口）。未挂载域 fail-visible 降级行。

**Files 窗升格文件管理器**（M76-FILEMAN）：/bin 静态清单退役——lfs1 域
CWD 头行 + `..` 上溯行 + 目录项行表（绘制/点击同源几何）+ 目录点击
浏览迁移 + 文件点击 → 编辑器打开（控制台/Files 窗双入口同源）。

**文本编辑器首割**（M76-DESKED，第五 app）：24×96 定容行缓冲 + 光标
四向迁移（跨行接续）+ 行内插入/退格/分行/合并 + 行容量/行界双闸 +
Ctrl+S 落盘（存在 truncate+write / 缺位 create+write）+ Esc 关窗 +
dirty 标 + 尾随滚动行窗。

**LFS1 持久化闭环**：crystal Lfs `format_or_open` 挂载（ATA 从盘真盘）
→ 编辑 → Ctrl+S → 8042 真复位 → 二次引导 → `cat` 读回逐位存续——
e2e 单进程双引导全链直证（`scripts/m76_deskfs_loop_verify.py`）。

### M75 三车道：交互控制台 + 热路径行段化 + 焦点铬语（v0.56.0）

**功能**——桌面交互控制台（M75-DESKCON）：Terminal 窗从 klog 只读面升格
**可交互控制台**——PS/2 键盘域全链接入（kbd 环排空；Terminal 开窗 ∧ 顶置
= 焦点域入行编辑器，echo 延迟 ≤10ms）+ 24 行回滚环 + 2Hz 闪烁光标块 +
**八命令面**（`help`/`ver`/`uptime`/`mem`/`boot`/`net`/`klog`/`clear` +
`echo`——内核态真数据源同 System/Network 窗）+ 提示符动态取色主强调
（壁纸派生）。e2e 实测：QEMU send-key 真键盘注入 `help` → 回显+输出双行
墨迹 1567px + 串口 `LUMINA-DESKCON help n=1`——19 判据全绿
（`scripts/m75_deskcon_verify.py`）。

**性能**——face 渲染热路径行段化（M75-PERF，零视觉变更）
：`desktop_bg_restore`（拖拽 25Hz/关窗/恢复热路径）行内绘制从逐像素带
跨度检查升格**段级批量**（`fluid_row_segments` 纯核规划——段数 ≤7，重
叠带位图级联承载）：拖拽路径 576×410 恢复域从 ~23.6 万次跨度判定收敛
~240 行 × ≤7 段批量写；Terminal 静息门控（seq 未变 ∧ 非聚焦 = 零重绘
——旧谱每 250ms 无条件整面重绘退役）。等价性由 t227 全区间逐点对账
（覆盖/半覆盖/负 bx/全外四谱恒等）+ vmware 全采样像素验证 + m73/m74
回归 e2e 三面收口。

**美化**——焦点铬语（顶置窗标题亮谱/非顶置暗谱——焦点归属可视直读）+
收钮悬停暖红态（`FLUID_CLOSE_HOVER` α110 盖印——破坏性动作可视预警；
静止域零成本）+ 控制台动态取色提示符。

## 工程纪律（为什么可信）

- **零 panic 载体**：no_std 优先；clippy 全集 `-D warnings`；unwrap/expect 生产
  路径禁令；`unsafe` 块逐行标注不变式。
- **fail-visible**：每条车道错误显形拒收，零静默吞错；census 逐件账单把败点
  内化进串口短行，批杀现场也能定位到件号。
- **标记驱动 CI**：每个能力域落域即落串口标记（LUMINA-T2xx-*），xtask 双面板
  逐标记断言——文档里写的每个"可用"都有对应串口证据行可查。
- **揭雷-翻账文化**：首割实录随批翻账（金值变更/语义升级全记录在 CHANGELOG），
  失败件机器归因分级（ROTATION-POOL / BOOT-CRASH / NEW-FAIL / NO-MARKER），
  轮换互异谱型逐轮归档，撞窗不改码。
- **实录收口**：定版树冒烟实录口径随 Release 发布——数字不粉饰，挂账如实列明。

## 挂账（已知未做）

- 物理真机启动验证（R1 bit24 物理判读 / R3 24h-72h 长稳 / R1′ 真机电域 /
  R4 真 ICD / R6 人手真件 / R8 真损域）——协议档 v1.4 车道面 + 窗面成像 +
  像素级渲染接线全部在环（TCG 探针域语义核同码恒绿），物理值随物理窗口
  批次清账。
- 真机 GPU ICD 非空清单收口（M52 QEMU Absent 域的物理收口）。
- 其余详见 docs/ROADMAP.md 挂账区。

## 文档

| 文档 | 内容 |
|---|---|
| [CHANGELOG.md](CHANGELOG.md) | 每批次变更与冒烟实录（揭雷/翻账全记录） |
| [docs/ROADMAP.md](docs/ROADMAP.md) | 里程碑计划与挂账区 |
| [docs/MATURITY.md](docs/MATURITY.md) | 成熟度五维评分 |
| [docs/METRICS.md](docs/METRICS.md) | 指标口径与代码承接登记 |
| [docs/REALHW-WINDOW-M48.md](docs/REALHW-WINDOW-M48.md) | 真机窗口批次协议档 v1.4（R1-R8 实测在环） |
| [docs/RUNBOOK.md](docs/RUNBOOK.md) | 环境复原与排障手册 |
| releases/ | 各版本发布说明（五资产：NOTES/镜像/src/SHA256SUMS） |

## 参与开发

- 每个开发批次跑冒烟并在 CHANGELOG 记录实录（标记、金值、问题翻账）。
- 提交前跑 `cargo run -p xtask -- check`（快检）或 `-- ci`（全门禁）。
- 自检扩容三处同步：内核 SELFTEST_TOTAL + census + xtask 双面板（详见
  tools/xtask/src/main.rs 头注）。

## License

Apache-2.0 OR MIT。仓库随附的第三方真件（DejaVu 字体、musl libc、busybox）
各自遵循其原始许可。
