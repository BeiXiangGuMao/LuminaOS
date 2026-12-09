# Lumina OS · 曜光系统

> **100% Rust 打造的桌面操作系统，从裸机引导到 Wayland 桌面，一条工具链直达。**
> 无 Linux 内核、无 C 运行时依赖、无第三方 OS 组件——219 项裸机自检逐项验尸，
> 每一行金值都有串口证据可查。

[![selftest](https://img.shields.io/badge/selftest-219%2F219-brightgreen)](docs/MATURITY.md)
[![abi](https://img.shields.io/badge/ABI-v0.26-blue)](crates/bedrock/src/abi.rs)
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
│  lumina_window 堆叠序扩展协议（客户端 raise/lower/activate 显式请求面）    │
├────────────────────────── 系统调用边界 · ABI v0.26 ────────────────────────┤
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
| 裸机自检 | **219/219**（QEMU 退出码 33 自动验收） | census 逐件账单 + 串口短行内化 |
| CI 冒烟标记 | S8 required **485** + longrun **493** 双面板 | xtask 逐标记串口断言 |
| 宿主单元测试 | 全 workspace 绿（prism 75 / kernel 108 / …） | `cargo test` S4 门禁 |
| 系统调用 ABI | v0.26 | bedrock::abi 契约表 |
| 一轮冒烟 | 约 7 分钟（11 阶段 fail-fast） | `cargo run -p xtask -- smoke` |
| 真机窗口批次 | **R1-R8 实测回填在环**（协议档 v1.4） | docs/REALHW-WINDOW-M48.md |

少数时序敏感自检在宿主高负载下会轮换摆动（残窗族 16 成员既录名单，冷却复跑
口径在案，机器归因分级 ROTATION-POOL——非内核缺陷）。

## 功能状态

| 模块 | 状态 | 说明 |
|---|---|---|
| 内核基座 | ✅ 可用 | 内存/进程/SMP/IPC/syscall；swap 换页、进程组/会话、权限与 exec 记账 |
| 显示与绘制序 | ✅ 可用 | 1080p LFB；堆叠序 zorder 环 → 像素绘制 z 单事实源接线（点谁谁在顶）；**lumina_window 客户端域显式堆叠序请求面**（raise/lower/activate 真车道 + 焦点跟随）；布局政策 Cascade/Tiled 金值；光标 sprite 顶层平面 |
| USB（xHCI） | ✅ 可用 | 链式 TRB、中断化、三级集线器级联；HID 键盘/鼠标真件车道；**HID report descriptor 真件解析 + usage 键控精判**（X@1/Y@2/Wheel@3 精确偏移——真件 64 B 五钮三轴对账） |
| 块设备（AHCI） | ✅ 可用 | 读写扇区、multi-PRDT、FLUSH；NCQ/FPDMA 深度队列与错误恢复；**64 扇区齐宽满额批车道**（8 目×4 KiB 单命令 DMA + 盘外 OOB 探针 fail-visible）；双盘并行车道 |
| 文件系统 | ✅ 可用 | crystal 格式 v1：WAL、快照、校验和 |
| shell 与用户程序 | ✅ 可用 | ash 交互 shell；busybox 静态运行；musl 动态程序真执行（自研 ld-lumina.so） |
| 网络 | ✅ 可用 | e1000 真件；TCP 全谱（握手/重传/零窗探测/被动关闭/快速重传/SACK/连接表拥塞面）；内核 TCP 回显服务（大载荷 + RTO 重传臂 + 幽灵 SYN 硬化域四件）；DNS（CNAME/缓存） |
| GPU 加速车道 | ✅ 可用（实验） | Fill/Blit/Blend 命令面；ICD 清单扫描（真机 ICD 收口挂账） |
| 物理真机 | 🔜 挂账 | R1-R8 真机窗口域实测已回填（v1.4）；物理机专属窗（bit24 判读/24h 长稳/真电域）随物理窗口批次清账 |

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

- `lumina-os-image-v0.50.0.tar.gz`，解包后含：
  - `lumina-kernel.bin`——multiboot1 裸映像（32 位可装载）
  - `initrd/`——multiboot module 四件（busybox 静态、busybox-dynamic、musl
    loader、DejaVu 字体）
  - `run-qemu.sh`——一键启动；设备拓扑与 CI 冒烟一致（双 IDE 盘 + AHCI 试验
    盘 + 双网卡 + xHCI 三级集线器链 + usb-kbd + usb-mouse）
  - `README.txt` 与 `SHA256SUMS`

```bash
tar xzf lumina-os-image-v0.50.0.tar.gz && cd lumina-os-image-v0.50.0
sh run-qemu.sh                     # 图形窗 + 串口控制台（前台）
LUMINA_DISPLAY=none sh run-qemu.sh # 无显示环境
```

镜像不依赖沙盒：QEMU 从 PATH 取（或 `LUMINA_QEMU` 指定），盘面首跑自动创建。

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

- lumina_window 常驻公告面 + 真客户端 bind 车道（客户端域续批——常驻公告
  156→192 B 六目翻账预告；本批协议面/合成车道已全谱在档）。
- klog 行格式化出域消费面 + ts_ms 直读面（本批账面/过滤/快照已落域）。
- 物理真机启动验证 + 物理机专属窗（R1 bit24 物理判读 / R3 24h-72h 长稳 /
  R1′ 真机电域 / R4 真 ICD / R6 人手真件 / R8 真损域）——协议档 v1.4 已把
  车道面全部回填在环，物理值随物理窗口批次清账。
- 真机 GPU ICD 非空清单收口（M52 QEMU Absent 域的物理收口）。
- xtask 冒烟/CI 路径常量去硬编码（image 子命令已按仓库根相对推导）。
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
