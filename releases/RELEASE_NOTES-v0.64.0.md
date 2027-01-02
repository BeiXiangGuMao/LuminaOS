# Lumina OS v0.64.0 发布说明

**M83 开发批——RTL8152 USB 网卡全栈：数据面（rx/tx 聚合 + up 序列 + e1k 帧级端口分流）+ e1000 线路替身模拟域（浏览器经 RTL8152 访问网址 e2e 实证）+ PHY 自协商（MDIO/MMD + 十二拍补丁表）+ TX 多包聚合 + EP3 中断驱动化**

- 发布日期：2026-01-01（含 M83 排障批①②③：实机 Settings/Browser 窗 panic 根修 + **System 窗 windows 行越界根修**〔批②——七窗标题累计超 64 B 容量〕+ Dock 七槽 + shutdown 回退域 + **全命令面/渲染面系统审计**〔批③——Dock 七槽谱四面 5 槽残留根修 + Browser 状态行增量失同步根修〕）
- 前序版本：v0.63.0（tag `v0.63.0`）
- 本轮 tag：`v0.64.0`
- ABI：v0.27 维持（零新号）
- 自检基线：**257/257**（M83 四件入列：t254 `rtl8152-dataplane` + t255 `rtl8152-sim-e2e` + t256 `rtl8152-phy-txagg-intr` + t257 `rtl8152-phy-patch-intr`）；CI 双面板 S8 required **675** + longrun **683**；自检账本容量 256→512 件
- ISO：`lumina-os-v0.64.0.iso`（15,360 KiB 双固件 BIOS+UEFI x64 + isohybrid USB 形态）sha256 `03cac8890a5fec1360335f1cd2791b47c8bc8f138441268b2804b36cd924ed67`（构建行 = 实文件 = .iso.sha256 三方逐位对账；同树双构建逐字节一致）

## 一、本轮主旨

承用户令的 M83 开发批：**RTL8152 数据面（rx 聚合与 pulse 接线），要
求可正常通过浏览器访问网址；模拟，首要任务确保浏览器可访问网址；
PHY 自协商、TX 多包聚合、中断 EP3 通知；完整 PHY 补丁表与中断驱动
化；完成 ISO 打包**——RTL8152 从“识别”升格“全栈数据面”：RX/TX 聚
合描述符、up 寄存器序列、帧级端口分流承载现有协议栈与浏览器；在
QEMU 域以 e1000 作线路替身建立模拟域，浏览器经 RTL8152 车道访问网
址 e2e 实证；PHY 自协商与十二拍补丁表、TX 多包聚合、EP3 中断驱动
化逐笔落地。

## 二、笔1：RTL8152 数据面（t254）

- **RX 聚合解析**：24 B rx_desc + 长度域掩码 + ETH_ZLEN 短包终止 +
  CRC 剥除 + 8 字节对齐步进 + 越界截断防御（r8152.c rx_bottom 同源）；
- **TX 聚合构建**：8 B tx_desc（opts1 = len|FS|LS）+ 帧本体；
- **OCP 访问器**：4 B 对齐 dword + 位移 + 字节使能 0x11/0x33/0xFF；
- **up 序列**：exit_oob → nic 复位 → FIFO 阈值 → RMS/TCR0 → RX 聚合
  使能 → RE|TE → MAC 落盘（19 拍）；
- **e1k 帧级端口分流**：NicPort——RTL8152 up 即接管 ARP/DHCP/ICMP/
  TCP/pulse/ConnTable/inet_fetch_http_body，浏览器 browser_fetch 零改
  动承载；e1000 缺省域字节谱零扰。

## 三、笔2：模拟域（t255）

- **e1000 线路替身**：聚合描述符格式/端口路由/队列逻辑全真，USB
  bulk 与 OCP 寄存器域由替身承载（tx 剥离描述符直发；rx 包装 rx_desc
  含 CRC 与短帧填充后解析）；
- **e1k 硬件直发/直收/MAC 三面拆分**：路由零介入防递归；
- **引导旗标 `rtl8152sim`**：ISO/QEMU 引导命令行加该旗标，桌面浏览器
  即经模拟的 RTL8152 车道访问网址；
- **浏览器 e2e 实证**：URL → 取流 → 200 OK → HTML 剥离 → 页装载
  rows=1，请求帧 13 个穿越聚合车道；ICMP 双向 rx+=12 证 RX 聚合路径。

## 四、笔3：PHY 自协商 + TX 多包聚合 + EP3 链路通知（t256）

- **MDIO/MMD 寻址**与自协商序列（PDOWN 清位 → 10/100 四相广告 → 千
  比特广告 → BMCR ANENABLE|ANRESTART|RESET → 复位等待）；
- **TX 多包聚合**：align4 步进 + 留队语义 + 器件侧解包模型 + 8 槽队列
  与冲刷策略（≥2 帧合并一个 URB——模拟域三帧一 URB 实证）；
- **EP3 链路通知**：端点装配 + INTR_LINK → PLA_PHYSTATUS 链路/速度
  判读 + 模拟域 e1000 链路状态映射。

## 五、笔4：完整 PHY 补丁表 + EP3 中断驱动化（t257）

- **r8153_hw_phy_cfg 十二拍逐行转写**：ADC 配置 → PDOWN 清位 → V03
  门控 EEE → 电源/降速三 RMW → SRAM 阻抗 → PHY 电源 → SRAM LPF/幅度
  ×3 → RESET 旗；类型化步骤表 + 影子寄存器模拟器 + 真机执行器；
- **EP3 中断驱动化**：阻塞轮询退役，改武装一次 + 事件环单目收割
  （xHCI 中断通知触发、零忙等、ISR 零锁纪律）；
- **自检账本 512 件扩容**（总数 257 越过旧 256 界——首割揭雷翻账）。

## 六、排障批（随版发布）

- **实机 panic 根修**：Settings 窗 wallpaper 回显行与 Browser 窗状态行的
  字面量长度雷三枚（`b"  (cmd "` 7 B 误按 8 / `b"wallpaper <0-3|name>)`
  21 B 误按 22 / `b" bytes "` 7 B 误按 6）——改按字面量实长写入；程序化
  扫描器全内核审计后复扫归零；
- **Dock 七槽**：Tasks 与 Browser 两窗入坞（新增 tasks/browser 两枚图标
  + 槽→窗映射），解决“软件没出现在桌面或下栏”；
- **shutdown 回退域**：S5 写入后机器未关机即有界等待 + 传统电源端口
  三谱回退 + 显式回显，取代静默无反应；
- **System 窗越界根修（排障批②）**：七窗标题累计 65 B 超 `vb[64]` 容量
  ——打开 System 窗即 panic（main.rs:28931 实录）；缓冲扩至 128 并加
  容量守卫，同类小缓冲审计归零；
- **全命令面/渲染面系统审计（排障批③）**：审计器两枚（累计越界族 +
  拷贝/增量失同步族）全内核扫描，人工核毕 20+16 命中 → 两真族根修：
  ① **Browser 窗状态行增量失同步**——`b" bytes "` 拷贝已按 7 B 但计
  数器残留 `n += 6`，尾空格被字节计数首位覆写渲染成 `bytes1024` 丢分隔
  空格，改 `n += kb.len()` 同步；② **Dock 七槽谱四面 5 槽残留**——
  批①扩名册/几何/点击/活性点四链后，绘制环（`0..5`）、悬停弹簧四数
  组（`[f64; 5]`）、点击涟漪闸（`slot >= 5` 即杀 + 活性点 `slot < 4` 直
  索引窗号巧合域）、tooltip 闸（`< 5`）四面仍按旧五槽——全量重绘后
  Tasks/Browser 图标空置、悬停无提示无弹簧、点击无涟漪；新立
  `FLUID_DOCK_SLOTS` 名册长度单源常量四面统一（含活性点改
  DOCK_SLOT_WIN 映射承载）；另构造性安全位六处（cp/mv/证据行/时钟
  缓冲容量 ≥ u64 最坏单行累计）；残窗池 22→23（cursor-sprite-
  render-plane 入池——复跑翻绿 + 基线对照逐轮互异 + 码域零交叠三判据）。
  命令面 32 命令全核：网络三命令预算有界无卡死族，七窗内容函数全界内。

## 七、测试实录

- 宿主门禁 check 七段 **7/7 PASS** + clippy 零告警 + xtask 12/12；
- S8 冒烟四轮 + 基线对照轮：T254-T257 四自检标记恒绿 + T225（dock
  slots=7）/T247 四段恒绿 + 败件全既录池内零 NEW-FAIL（批③轮含干净
  v0.64.0 基线对照轮四败件全池内——逐轮互异环境域轮转谱，机器归因
  ROTATION-POOL）；
- ISO v0.64.0 双域 boot-test：BIOS PASS（169082 ms）+ EFI PASS
  （227990 ms）——判据三阶（census / BOOTPERF / DESKTOP-BEAT×2）见
  download/ 日志；
- 可复现性：同树双构建 sha256 逐字节一致（03cac889 ×2）。

## 八、挂账

- 真机域七槽 Dock 实测（图标全绘/悬停 tooltip/弹簧拉升/涟漪/双击
  tasks 槽活性点映射——S8 自检域不含 GUI 运行时行为面，QEMU 无头域
  零覆盖，VMware 窗口复核）；
- 真机域 RTL8152 四面实测（up 序列 OCP / 数据面 bulk URB / 十二拍
  PHY 补丁 / EP3 中断通知）——QEMU 零覆盖，真机窗口复核；
- RTL_VER 版本判读面（V03 门控 v0 以参数承载）；
- 字面量长度雷扫描器 + 失同步扫描器入库 xtask lint 门禁候选（S5c
  扩面）；
- 承前挂账不变（GPU 硬件队列 / 实机域复核 / S8 严格绿轮域）。
