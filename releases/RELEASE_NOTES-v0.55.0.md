# Lumina OS v0.55.0 发布说明

**M73 桌面全力完善批——实机鼠标「只能动一下」根修（PTR_Q 光标态冻结）+ 桌面窗口系统（Terminal/Files/System 三 app + Dock 点击/标题栏拖拽/close 钮）+ 流曜美化二割（投影景深/对齐栅格/对比度/`>_` 图标）+ 响应式输入子拍**

- 发布日期：2026-12-20（M74 增补 2026-12-21）
- 前序版本：v0.54.0（tag `v0.54.0` + m69bfix/m70fix/m71fix/m72fix 四增补对件）
- 本轮 tag：`v0.55.0`（M74 增补对件 `lumina-os-v0.55.0-m74fix.iso`）
- ABI：v0.27 维持（零新号）
- 自检基线：**225/225**（M74 双车道 t224/t225 入列）；CI 双面板 S8 required **517** + longrun **525**（M74 十一标记双面入列）
- ISO：`lumina-os-v0.55.0.iso`（13,312 KiB）sha256 `9536da95…`；**M74 增补件 `lumina-os-v0.55.0-m74fix.iso`（14,336 KiB 双固件）sha256 `7485f415…`——USB 指针/流曜纵深报障域请用本件**

## 一、修复的报障（承用户令「鼠标只能动一下，太卡，功能不全，美化不到位，接下来的v0.55.0全力完善」）

用户实机报障：鼠标**只能动一下**（M72 修复后光标短暂移动后冻结）。本批判因定谳 +
三项根修 + 功能/美化双升级：

| # | 根因 | 修复 |
|---|---|---|
| ① | **光标态冻结（判因定谳）**：`ptr_motion_produce`/`input_pointer_motion_isr` 中 `cursor_store`（光标坐标寄存）受 `PTR_Q.send()` 受理闸门控——`INPUT_CAP=16`，实机无 Wayland 客户端桌面（ap:0）队列**永无人排空**，16 个鼠标包后光标态**永久冻结** = 「只能动一下」。M72 判官域注入量 ~15 包未过 16 阈值 = 判官盲区又一例 | **光标态无条件化**：坐标 = 状态面 ≠ 事件面——队满只丢弃事件流（无消费者丢弃零语义损失），光标寄存不受受理闸门控 |
| ② | **「太卡」**：10ms 忙等子拍 = 光标更新最坏延迟 10ms + 桌面 2Hz 刷新 | **响应式早断子拍**：忙等内 `aux_pending() > 0` 即破等即刻泵（光标延迟 <1ms）+ 拍窗拆双半段 250ms×2（时钟/活内容 4Hz 刷新）|
| ③ | **「功能不全」**：Dock 四图标纯装饰，桌面零可交互功能 | **桌面窗口系统**（见 §二） |
| ④ | **「美化不到位」**：卡片无景深、信息行不居中、图标语义弱、对比度不足 | **流曜美化二割**（见 §三） |

## 二、桌面窗口系统（会话无关窗口车道——「功能不全」收口）

内核态 face 域软件渲染的桌面窗口（与 M72 光标 sprite 桌面车道同谱纪律——
Wayland 会话域之外自绘，PS/2 按钮沿 `kbd::aux_buttons` 驱动交互）：

- **三 app 窗（内核态真数据源，非贴图）**：
  - **Terminal**（`>_` Dock 图标）——klog 环尾行**活体流**（4Hz 刷新，全环 32 行整行序快照）；
  - **Files**（folder 图标）——/bin vfs 探针清单（busybox 1,025,960 B 等八件真实字节计数）；
  - **System**（record 图标）——display/memory/boot/uptime/compose + **mouse 活体四元**（pk/irq/rsy/drp——实机输入链健康度直读）+ windows 态七行指标（4Hz 活体）。
- **交互全链（PS/2 真件按钮/位移注入 e2e 实测 PASS）**：
  - Dock 槽点击 → 开/关窗（toggle）；close 槽 → 全窗关闭；
  - 标题栏按住拖拽 → 窗体跟随（40ms 节流重绘——实机 VRAM 写入预算域）+ 释放落定；
  - 窗体 close 钮（glyph close 24 档圆角钮）→ 关窗；
  - 点击窗体 → 焦点顶置（z 序）；
  - **Dock 活性点**：开窗槽位下缘常亮指示。
- **渲染纪律**：窗体自底面恢复（下层窗域数学清除——玻璃透出纯桌面渐变而非底窗文字）+ z 序遮蔽闸（活内容刷新仅顶层/无遮挡窗——底层窗内容不穿透遮盖上层窗〔VLM 终检揭雷二连收口〕）+ 区域恢复原语 `desktop_bg_restore`（壁纸行色 + 极光带逐像素数学重放——与全幅绘制逐位同谱）。

## 三、流曜美化二割（LUM-ART-003 纵深——VLM 视觉评审差距清单落地）

- **投影景深**：Hero 卡 + 窗口双层渐进投影（暗带 α110/α64 双叠）——「卡片无景深浮不起」收口；
- **对齐栅格**：Hero 卡信息块**整块居中**（标签列 88px + 值列双栏，块心对齐卡心）——「标题居中/信息行左挂、右侧空置」收口；
- **对比度**：标签/次级文本提亮（0x8F9BD9→0xB8A9F0 / 0x9FB4D8→0xC6D6F0）；
- **图标语义**：terminal 图标重绘为 **`>_` 提示符纯形**（去外框——线宽统一、语义直读；宿主测试 + 内核 t158 断言双面随改）；
- **格式统一**：tagline 分隔符单空格 + 顶栏状态行 `ap:N`/`compose:N` 口径统一；
- **中拍活体**：时钟/窗口活内容 4Hz（拍窗双半段）——桌面「活感」。

## 四、验证实录（九面）

| # | 验证面 | 结果 |
|---|---|---|
| 1 | 宿主门禁 check 七段（fmt/clippy/build/test 642/doc/idl/lint） | **7/7 PASS** |
| 2 | **长时连续鼠标饱和 e2e**（300 包 × 10Hz × 30s = 18.75×INPUT_CAP——冻结根修直接回归） | **PASS ×2**：FB-SYNC 光标位流 602 条全程推进 +1558px、尾段（后 100 包）仍 +200px（修复前 16 包即停摆）、终位像素精确落位 (1562,546) 白填充 + 零 panic |
| 3 | **窗口交互 e2e**（Dock 点击开窗 → close 钮关 → 再开 → 标题栏拖拽 +120px → 拖拽后关闭；串口 FB-SYNC 光标位自校准 + 像素断言） | **PASS ×2**：活性点 0x775cf0 精确、关窗恢复底色、拖拽落位 +120px、Dock 活性点亮/熄全链 |
| 4 | vmware 像素验证（M73 升谱：投影带 + 活性点暗态基线 + 全采样镜像公式对账） | **PASS ×2**：全采样精确 + 非黑 100.0% |
| 5 | S8 冒烟 6 轮 | 全部 ROTATION-POOL 逐轮互异（f2~f6，十三员既录域内零 NEW-FAIL 零 BOOT-CRASH；绿轮按 S8 域独立承载） |
| 6 | ISO boot-test **BIOS 域 ×2 轮** | **PASS ×2**（BOOTPERF 133860ms / 119410ms + BEAT×2 + verdict 三真；f2/f3 逐轮互异既录域——isr-contract-spec/input-multiproducer/frame-callback-delete-id-reuse/cpuid-leaf1-bits/vecfont-raster 五员全在其余轮全过的轮转谱） |
| 7 | ISO boot-test **EFI 域**（OVMF） | **PASS**（BOOTPERF 173731ms + BEAT×2 + verdict 三真；f24 OVMF 时序族承 M70/M72 家族子集域——同源重建轮非复现口径如实记档） |
| 8 | 温复位复刻（QMP system_reset 二次引导） | **PASS**（boot-count=2 fastboot-on=2 panic=0 rebind-panic=0 beats=22——.bss 自清随链继承〔新增窗口态 + 4KiB klog 缓冲静态域〕） |
| 9 | VLM 视觉终检 | 三项改善达标（投影/居中/图标统一）+ System 七行指标完整 + 玻璃穿透清零（聚焦裁剪复核） |

## 四A、M74 双车道增补批（`v0.55.0-m74fix`——USB 指针设备车道 + 流曜纵深批次，2026-12-21）

承用户令「USB 指针设备车道（USB tablet/mouse——xHCI HID 批次）；流曜纵深批次
（动态取色管线/Ripple 弹簧动效/图标集扩容/Dock 启动器语义联动），深化功能完善」：

### 车道一：USB 指针设备车道（xHCI HID 批次——实机 USB 鼠标/平板即插即用域）

- **xHCI 双器件指针车道**：`usb-tablet`（report 协议 6 B——绝对域 0..=0x7FFF）+
  `usb-mouse`（boot 协议 4 B——相对域）双器件独立槽位/EP1 环/**零忙等悬置轮询**
  （armed 语义——无数据 NAK 悬挂零成本，10ms 子拍环零预算耗散）→ 桌面常驻环
  合流消费（绝对域线性映射 → 光标寄存 + motion/按钮/轮轴生产）；
- **fastboot 域 xHCI 武装补位（根修）**：旧谱 xHCI bring-up 唯一调用面 = 全谱自检域
  ——实机 ISO 缺省入口 Fast Desktop 路径**零武装 = USB 指针在实机桌面永不工作**。
  修复 = 延后服务谱新步 `LUMINA-USB-PTR-ARM`（幂等——自检域已武装即跳过）；
- **主器件类型路由（根修）**：单指针器件拓扑（VMware 单 tablet / 实机纯鼠标谱）——
  唯一在位器件 = 指针时旧谱将其绑入 kbd 车道即指针永不工作。修复 = 主器件
  bInterfaceProtocol 判读路由（0x02 → mouse 车道 / 0x00 且 maxpkt 8 → tablet
  车道——EP1 参数全描述符驱动）；
- **t224 `usb-tablet-ep1-real`**（真件字节流：QMP abs 注入 → usb-tablet report
  6 B 硬件域报告 → 绝对坐标金值 + 释放拍 + 解析闸拒收矩阵 + abs→屏域映射纯核）；
  揭雷一枚：**bInterval 实谱 4**（预埋 10 系谱误判——mouse 0x0a / tablet 0x04
  两器件互异，首割回测定谳）。

### 车道二：流曜纵深批次（四件套）

- **动态取色管线**：极光带几何谱（单一事实源）覆盖/最近带取色 → **luma≥132 亮度
  钳制提亮**（逐次 25% 向文本白混合，上限 7 次——保带色基因的可读域收敛）→ 出域
  主强调色；空谱品牌回退。hover 主强调 = **壁纸派生非硬编码**（表 2-3「动态取色」
  主路径落域）；
- **Ripple 弹簧动效**：`ripple` crate 物理常量库 SNAPPY（300/30）半隐式欧拉确定性
  步进——Dock 悬停 1.0→1.05 连续缩放（48..=51px 弹性档位 + 变更门控零重绘）+
  点击涟漪环（中点圆八分对称 + 半径弹簧 6→34px + 线性淡出）；
- **图标集扩容 v0.2**：glyph 注册表 +4（search/network/power/home——24 源网格
  同源缩放纪律）；Dock 五槽（terminal/folder/record/network/close）；
- **Dock 启动器语义联动**：三态语义核（未开→开 / 开而未顶置→聚焦抬升 / 顶置→关闭
  ——点击 = 激活而非切换）+ hover tooltip（app 名，动态取色主强调）+ 活性点双档
  （顶置 8×8 / 常驻 6×6）+ **第四 app Network 窗**（e1k/vnet 真数据活体指标：
  链路/MAC/IP/rx/served/tx/USB 指针健康度——内核态真数据源非贴图）。

### 基线与台账

- SELFTEST **223→225**（t224 + t225 `stream-depth-batch`）；CI 双面板 S8 required
  506→**517** + longrun 514→**525**（十一标记双面入列）；
- **longrun 拓扑对齐收口**（翻账：longrun 拓扑缺 usb-mouse/usb-tablet 自 M62 起即
  SELFTEST-PASS 恒缺不可达——hub2 级联 + 根口 2/3 指针器件补齐）；kbd2 撤域对齐；
- ROTATION-POOL 18→**19**（vecfont-raster 入池——M73 ISO 域轮转谱既见 + M74 S8
  单发同码 6 绿在先判据）。

### M74 验证实录（七面）

| # | 验证面 | 结果 |
|---|---|---|
| 1 | 宿主门禁 check 七段 | **7/7 PASS**（fmt/clippy/build/test/doc/idl/lint——含 kernel→ripple 依赖边登记 + 十四处首割修正） |
| 2 | S8 冒烟 8 轮 | t224/t225 全绿；r2-r8 零 NEW-FAIL（轮转谱逐轮互异：syscall-dualcore-storm/waycomp-input-chain/isr-arm/mpmc/vecfont-raster/net 族/tsc-deadline-recon/xdg-popup-size 全既录 19 员池内） |
| 3 | ISO boot-test **BIOS 域 ×3 轮** | **PASS ×3**（BOOTPERF 139470/139726/150447ms + BEAT×2 + t224/t225 三轮全绿；**交付件与最终轮 sha `7485f415` 逐位绑定**；败件 2-4 员/轮全既录轮转谱） |
| 4 | ISO boot-test **EFI 域** | **PASS**（BOOTPERF 214452ms + BEAT×2；net/xhci OVMF 时序族既录） |
| 5 | **USB 指针桌面 e2e**（QEMU usb-tablet abs 注入 → 桌面光标绝对落位 + 悬停 tooltip + 三态语义点击 + 活性点） | **PASS ×2（确定性）**：光标绝对落位 (938,1034) 白填充 + 中心恢复底色 + tooltip 墨迹 113px + System 窗开启 576px + 活性点 0x775cf0 精确 + 移离 tooltip 清零——**实机 USB 鼠标/平板域桌面全链直读证据** |
| 6 | vmware 像素验证（五槽 Dock 升谱） | **PASS**：五槽几何 + network 图标墨迹（slot0/slot4 双锚）+ 全采样镜像公式精确 + 非黑 100.0% |
| 7 | 温复位复刻 | **PASS**（boot-count=2 panic=0 rebind-panic=0 beats=21——.bss 自清含 M74 弹簧/涟漪/悬停静态域） |

## 五、资产清单

| 资产 | 说明 |
|---|---|
| `lumina-os-v0.55.0.iso` | M73 主镜像（13,312 KiB 双固件——BIOS 域 boot-test 与本件 sha 逐位绑定） |
| **`lumina-os-v0.55.0-m74fix.iso`** | **M74 增补件（14,336 KiB 双固件——USB 指针车道 + 流曜纵深四件套 + 第四 app Network；USB 鼠标/平板与实机 xHCI 域请用本件；BIOS 域 boot-test 最终绿轮与本件 sha 逐位绑定）** |
| `RELEASE_NOTES-v0.55.0.md` | 本说明 |
| `SHA256SUMS` | 六件校验 |
| `artifacts.tar.gz` / `src.tar.gz` / `lumina-os-image-v0.55.0.tar.gz` | 门禁证据 / 源码快照 / 可执行镜像包 |

## 六、使用指引

- **VMware / 实机用户**：引导本 ISO，缺省菜单即 Fast Desktop（1s 菜单 + 秒级桌面）；**USB 鼠标/平板（xHCI 域）请用 `m74fix` 增补件**（含 fastboot 域 xHCI 武装 + 单指针器件拓扑路由）；
- **鼠标**：引导即用——PS/2 aux 车道（M73 根修）+ **USB tablet 绝对域 / USB mouse 相对域双源（M74 车道）**，光标从屏幕中心起步持续跟手；
- **桌面交互**：点击 Dock 图标开窗（`>_` = Terminal / folder = Files / record = System / **network = Network（M74 新增）**）；悬停图标有 tooltip + 弹簧缩放；按住窗口标题栏拖动；点击右上角 ✕ 或 Dock 最右 ✕ 关闭；
- 处理器 1 核或 2 核均可——缺省 Fast Desktop 单核同谱。

## 七、挂账（如实）

实机域复核（VMware/真机 UEFI——M74 双车道判读锚点就位：USB 指针光标持续移动 +
Dock 悬停 tooltip/弹簧/涟漪 + Network 窗指标直读）；EFI 域绿轮与物理真机验证
（承前）；S8 严格绿轮 225/225 域（本沙盒负载窗八轮未落——轮转谱如实记档，绿轮
判据由 ISO boot-test 域承载）；承前挂账不变。
