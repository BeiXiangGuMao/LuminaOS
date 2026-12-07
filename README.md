# Lumina OS（曜光系统）

一个用 Rust 写的桌面操作系统，跑在 x86_64 裸机上。内核取 framekernel 结构：
物理页管理、四级页表、双核 SMP、抢占式调度、ring3 用户进程、SYSCALL/SYSRET、
能力化 IPC 都在内核内；存储、网络、显示、输入等子系统按 crate 划分，桌面链
（合成器、协议、字体、输入）跑在用户态。workspace 共 21 个成员（19 个组件
crate + 内核 + xtask 构建工具）。

目前所有验证都在 QEMU 上完成（multiboot1 启动、真件模拟层）；物理真机启动
尚未验证，见下方挂账。

## 功能状态

| 模块 | 状态 | 说明 |
|---|---|---|
| 内核基座（内存/进程/SMP/IPC/syscall） | 可用 | swap 换页、进程组/会话、权限与 exec 记账；ABI v0.26 |
| shell 与用户程序 | 可用 | ash 交互 shell；busybox 静态运行；musl 动态程序真执行（自研 ld-lumina.so：dlopen/dlsym/TLS/PLT-GOT） |
| 文件系统 | 可用 | crystal 格式 v1：WAL、快照、校验和 |
| 块设备（AHCI） | 可用 | 读写扇区、multi-PRDT 分段、FLUSH；NCQ/FPDMA 深度队列与错误恢复；双盘并行车道（端口 0/1 独立 DMA） |
| USB（xHCI） | 可用 | TRB/TD 数据车道、链式 TRB、中断化；集线器三级级联（RouteString）；HID 键盘真件车道；HID mouse 真件车道（根口枚举 + EP1 4 B 真件报告字节流——M62 笔137） |
| 显示与字体 | 可用 | 1080p LFB 显示面；矢量字体栅格化（抗锯齿）；GPU 加速车道（Fill/Blit/Blend 命令面） |
| 桌面链（Wayland 语义） | 可用（实验） | 用户态合成器 waycomp；xdg_shell/xdg_popup/窗口状态族；键鼠输入链（布局政策域挂账） |
| 网络 | 可用（实验） | virtio-net + e1000 真件驱动；UDP/TCP（握手、重传、零窗探测、被动关闭、快速重传、SACK、时间戳、连接表 + 拥塞面纵深——快速恢复槽位拍序/SACK 记账与裸洞判读随槽驻留）；内核 TCP 回显服务（e1000 4242 端口——slirp 外部域真会话承接：`-append netecho` 武装 + 大载荷承接〔重组窗 2 KiB〕+ 回显段 RTO 重传臂）；DNS 解析（CNAME 跟进、缓存） |
| 物理真机 | 未开始 | 见挂账 |

自检基线 211/211（QEMU 退出码 33 自动验收）；CI 冒烟标记 S8 required 448 +
longrun 456 双面板；一轮冒烟约 7 分钟。注：少数时序敏感自检在宿主高负载下
会轮换摆动（冷却复跑口径在案，非内核缺陷）。

## 快速开始

```bash
git clone https://github.com/BeiXiangGuMao/LuminaOS.git && cd LuminaOS
bash scripts/env-setup.sh          # 环境复原：Rust 1.99.0 + QEMU 用户态闭包 + busybox（幂等，须 bash）
cargo run -p xtask -- smoke        # 内核 lint/build + QEMU 裸机自检（退出码 33 = 通过）
```

- 工具链由 rust-toolchain.toml 锁定，rustup 检出即自动对齐。
- 环境预检出问题时先跑 `cargo run -p xtask -- doctor`，按修复提示逐项处理。
- 全门禁（11 阶段）用 `cargo run -p xtask -- ci`；只跑宿主快检用 `-- check`。
- 产物与源码分离：编译产物、日志、盘面统一落在克隆位置同级的 lumina-build/
  目录（源码树内不出现 target/）。

## 编译可用镜像

冒烟通过后，可一键打出可执行镜像包：

```bash
cargo run -p xtask -- image
```

产物在 lumina-build/artifacts/：

- lumina-os-image-v0.49.0.tar.gz，解包后含：
  - lumina-kernel.bin——multiboot1 裸映像（objcopy 产出，32 位可装载）
  - initrd/——multiboot module 四件（busybox 静态、busybox-dynamic、
    musl loader、DejaVu 字体）
  - run-qemu.sh——系统 QEMU 一键启动；设备拓扑与 CI 冒烟一致
    （双 IDE 盘 + AHCI 试验盘 + 双网卡 + xHCI 三级集线器链 + usb-kbd）
  - README.txt 与 SHA256SUMS

启动：

```bash
tar xzf lumina-os-image-v0.49.0.tar.gz && cd lumina-os-image-v0.49.0
sh run-qemu.sh                     # 图形窗 + 串口控制台（前台）
LUMINA_DISPLAY=none sh run-qemu.sh # 无显示环境
```

镜像不依赖沙盒环境：QEMU 从 PATH 取（或 LUMINA_QEMU 指定），盘面首跑自动
创建在 runtime/，删除即重置。

## 挂账（已知未做）

- 真机窗口批次注入域：物理真机三实测（R1/R2/R3）+ PCI level+low 口径复评
  （R1′）+ GPU ICD 实装。协议档见 docs/REALHW-WINDOW-M48.md；真机窗口批次
  击发与数值随实测回填。
- TCP 服务化车道续域：多连接并发（t194）、零窗探测（t195）、被动关闭
  收尾（t196）、快速重传/SACK（t197/t198）、slirp 外部真会话（t199）、
  大载荷承接（t202 重组窗 2 KiB）、回显段 RTO 重传臂（t203）均已兑现
  （M60 + M61）；余挂账为 ECHO_CONNS 幽灵 SYN 污染域（外部 SYN 源追查
  ——q_len/qbytes 值域静默实录在案）与 usb-mouse 真件车道（拓扑批裁决
  ——MaxSlotsEn 扩容连锁域）。
- xtask 冒烟/CI 路径常量去硬编码（image 子命令已按仓库根相对推导）。
- 其余：环境 B 绝对门禁、waycomp 布局政策域、状态族 suspended 枚举域等，
  详见 docs/ROADMAP.md。

## 文档

- CHANGELOG.md——每批次变更与冒烟实录
- docs/ROADMAP.md——里程碑计划与挂账区
- docs/MATURITY.md——成熟度评分
- docs/METRICS.md——指标口径与代码承接登记
- docs/RUNBOOK.md——环境复原与排障手册
- releases/——各版本发布说明

## 参与开发

- 代码纪律：no_std 优先；clippy 全集开启且 -D warnings；unwrap/expect 禁令
  （生产路径零 panic 载体）；unsafe 块内操作显式标注。
- 每个开发批次跑冒烟并在 CHANGELOG 记录实录（标记、金值、问题翻账）。
- 提交前跑 `cargo run -p xtask -- check`（快检）或 `-- ci`（全门禁）。

## License

Apache-2.0 OR MIT。仓库随附的第三方真件（DejaVu 字体、musl libc、busybox）
各自遵循其原始许可。
