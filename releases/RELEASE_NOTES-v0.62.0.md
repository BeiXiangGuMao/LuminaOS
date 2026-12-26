# Lumina OS v0.62.0 发布说明

**M81 六车道批——实机挂载链修复 + 网络命令面（ping/ifconfig）+ 编辑器 v5（redo/goto）+ 文件管理器 v5（目录拖放/Ask 覆盖确认）+ GPU 命令管线 + iOS 级桌面美化**

- 发布日期：2026-12-26
- 前序版本：v0.61.0（tag `v0.61.0`）
- 本轮 tag：`v0.62.0`
- ABI：v0.27 维持（零新号）
- 自检基线：**244/244**（M81 六件入列：t239 `disk-mount-chain` + t240 `net-ping-cmd` + t241 `desked-editor-v5` + t242 `fileman-v5` + t243 `gpu-desk-pipeline` + t244 `fluid-beauty-anim`）；CI 双面板 S8 required **613** + longrun **621**（M81 廿六标记双面入列）
- ISO：`lumina-os-v0.62.0.iso`（14,336 KiB 双固件 BIOS+UEFI x64 + isohybrid USB 形态）sha256 见 `lumina-os-v0.62.0.iso.sha256`（构建行 = 实文件 = .iso.sha256 三方逐位对账；BIOS 域 boot-test PASS 轮与本件 sha 逐位绑定）

## 一、本轮主旨

承用户令的六车道批：**解决 ISO 与硬盘实机情况下的挂载问题、完善
网络功能、编辑器 v5 / 文件管理器 v5、GPU 加速桌面、美化达到预定效
果**——桌面从「工具链完备」（v0.61.0）升格「实机即用 + 动效语言」：
挂载链从单源假设升级多源探测（实机硬盘/AHCI/IDE/ramdisk 兜底）、
ping/ifconfig 真命令面、编辑器 redo/goto 行域跳转、Files 目录拖放
与覆盖确认通道、桌面渲染走 GPU 命令管线（Fill/Blend 批量执行核）、
macOS 式 Dock 邻近放大 + 窗口升入动画。

## 二、车道一：实机挂载链（M81-DISK）

- **多源探测链**：从盘位全语义 / AHCI 第二序 / IDE magic 位 / 保
  护闸拒选 / 顺序敏感——五维决策矩阵（t239-PROBE 段全谱金值）；
- **LFS1 magic 闸 + MBR 签名闸**：非 LFS1 卷拒收（有主盘 MBR 拒
  收 + 半签名拒收）——误格式化保护；
- **ramdisk 兜底**：全探测空时 RAM 盘承接（RAM_BLOCKS 定容 + 块
  读写回环）；
- **命令面**：`disk`（块设备谱 + 挂载源回显）+ `mkfs`（AHCI 盘
  LFS1 格式化——danger 域显式提示）；
- **证据行**：`LUMINA-DISK <src>`。

## 三、车道二：网络命令面（M81-NET）

- **ping**：ICMP echo 构造核（type=8/code=0 + 校验和回写 +
  id/seq + 16B 载荷）+ **电气回环**（ARP who-has → echo request →
  slirp 网关反射——id/seq/载荷/校验和四闸）；
- **ifconfig**：e1k0 mac/ip/gw/link 四元回显（Network 窗同源数据
  的控制台消费面）；
- **fastboot 补位根修**（M74 USB-PTR-ARM 同谱雷）：旧谱 e1k
  bring-up 唯一调用面 = 自检域——实机 ISO 缺省入口（fastboot 桌面）
  零武装 = ping/ifconfig 永不工作；延后服务谱新增步 7 武装（幂等
  + `LUMINA-E1K-ARM` 证据行）；
- **证据行**：`LUMINA-PING gw=10.0.2.2 ok=<0|1>`。

## 四、车道三：编辑器 v5（M81-DESKED）

- **redo 前滚**：**Ctrl+Y（0x19）**——undo 步退后前滚（undo/redo
  互逆对拍）；新变更拍 redo 道退役（前滚拒收——分支一致性）；
- **goto 行域跳转**：**Ctrl+G（0x07）**进入底注行编辑（"goto:
  <row>"）——1 基行号跳转 + 越界钳末行 + 行 1 归首 + 视口跟随 +
  空输入退域零跳；
- **证据行**：`LUMINA-DESKED-REDO n=<k>` /
  `LUMINA-DESKED-GOTO row=<r> n=<k>`。

## 五、车道四：文件管理器 v5（M81-FILEMAN）

- **目录拖放**：目录源拖入目录行 = **跨父递归搬移**（源树摘除 +
  目标树/内容读回 + 树回显 "ok 2f"）；
- **Ask 覆盖确认通道**：拖放目标名占用 → **Ask 待裁态**（Files
  底注 accent 亮谱行 "overwrite <name>?  y/n"）→ **y = force 覆
  写**（内容替换）/ **n / Esc / 点击 = 取消**（源保留）；目录源
  force 并入（既有树合并 + 子文件覆写 + 源树摘除）；异型 force 拒
  收；
- **证据行**：`LUMINA-DESKFS-DROP n=<k> ok=<0|1>`（目录拖放）+
  `LUMINA-DESKFS-OVR op=<a|y|n> ok=<0|1> n=<k>`（Ask 通道三沿）。

## 六、车道五：GPU 命令管线（M81-GPU）

- **prism::gfx 真提交**：Fill×2 + Blend + 全出界 Clip →
  SubmitReport 六元金值 + fence 单调 + drain 判定；
- **行级批量执行核**：`stage_fill_rect_batch` 与逐像素谱**逐位恒
  等** + Blend Q8 定点混合数学恒等（含跨页段）；
- **桌面渲染接线**：桌面 Fill/Blend 记录 → 批量执行 → 五元记账 →
  帧收口清空——`LUMINA-GPUDESK frames=<k> executed=<e> fills=<f>
  blends=<b> clips=<c>` 周期证据行（每 32 帧发射）；
- **NEG 域**：全出界 clip 计账零像素 + CmdBuf 满容 BufFull 拒收 +
  空缓冲提交零执行。

## 七、车道六：iOS 级美化（M81-BEAUTY）

- **Dock macOS 式邻近放大**：悬停槽 1.05 峰值 + 邻槽半峰 1.025 +
  |d|≥2 归 1.0 + 无悬停全域 1.0 + 单调衰减序；
- **SNAPPY 弹簧**（300/30 半隐式欧拉）：静息判定 + 确定性收敛
  （< 400 步）——悬停缩放/涟漪/升入动画同源；
- **窗口升入动画**：y_off 24→12→0 金值 + 武装→子拍步进→收敛清
  零态机（开窗动效——iOS 式入场）。

## 八、随批根修与雷收口

- **t161 musl 死点定谳根治**（M81 续批域）：`.kernel_heap`
  0x600000→**0xA00000**、16→**12 MiB**——QEMU multiboot 将 initrd
  模块排布于最后文件段后，M80 基线 ld-musl 尾距堆基仅 0x2898B，
  M81 代码 +15KB 即越界被堆开机清用覆写 → 解释器尾段零化 → ring3
  NULL 解引确定性死点；挪堆基后模块余量 ~4MiB（M80 基线树同环境引
  导绿对照实证 + 帧基挪位两轮无效排除法）；
- **七处字面量长度雷程序化审计收口**（disk/ping/goto 证据行与回
  显——含 `[..N]` 起始切片形态）；
- **e1k fastboot 补位**（本发布说明三节——实机直证）。

## 九、测试实录

- 宿主门禁 check 七段 **7/7 PASS**；
- S8 冒烟多轮：census 243-244/244 域、**T239-T244 六自检全绿**、
  败件全既录池内零 NEW-FAIL（残窗族逐轮互异轮转谱）；
- ISO BIOS boot-test **PASS**（BOOTPERF 282536ms + beat×2 + 237/
  244 败件七员全池内）；
- ISO EFI boot-test **PASS**（BOOTPERF 196871ms + beat×2 + 218/
  244 OVMF 时序族既录谱）；
- **m81 e2e PASS 15 判据**（证据族 6：PING ok=1 / REDO / GOTO /
  SAVE×5 / DROP ok=1×2 / OVR op=y ok=1 + 像素族 9：ping 回显 /
  ifconfig 四元 / 编辑器 redo 墨迹 / goto 行位指示 / Ask 覆盖确认
  行 accent / ls + cat 双读回）——`m81_desk_v5_verify.py` 新建；
- crystal 宿主例维持。

## 十、挂账

实机域复核（ping/ifconfig/disk 命令 + Ask 通道 + Dock 放大谱判读
锚点就位）+ GPU 硬件队列（QEMU ICD 缺席域——真机窗口批次）+
编辑器 v6 / 文件管理器 v6 远线 + 承前挂账不变。
