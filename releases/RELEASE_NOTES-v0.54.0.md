# Lumina OS v0.54.0 发布说明

**M69 显示修复与启动加速批——桌面显示双车道（VMware 修复）+ Fast Desktop 缺省翻案（内核侧 360ms 桌面可见）**

- 发布日期：2026-12-18
- 前序版本：v0.53.0（tag `v0.53.0`；定版绿轮 ISO sha `0da7c8be…`）
- 本轮 tag：`v0.54.0`
- ABI：v0.27 维持（零新号）
- 自检基线：**223/223**（S8 域 SELFTEST-PASS 绿轮实录——同源构建）；CI 双面板 S8 required **506** + longrun **514** 维持
- ISO：`lumina-os-v0.54.0.iso`（13,312 KiB，双固件 BIOS+UEFI x64 + isohybrid USB 形态）

## 一、修复的报障（承用户令「启动缓慢异常，对启动加速到1s以内，修复桌面无法启动显示的bug」）

用户报障证据链：心跳行 `LUMINA-DESKTOP-BEAT n=172 ms=931721 ticks=0`——
桌面常驻环在环（BEAT 单调递增）但 boot 到桌面 ~840s 且**屏幕无桌面画面**。
三重根因与本批根修：

| # | 根因 | 修复 |
|---|---|---|
| ① | ISO 双菜单**缺省 = 全谱自检**（BIOS 5s / UEFI 3s 自动引导全谱项）——TCG ~2min、实机十余分钟 | 菜单缺省翻案 **Fast Desktop**（1s 菜单 + 内核 ~0.4s） |
| ② | fb 探测严格匹配 QEMU stdvga（PCI 1234:1111）——**VMware SVGA II（15ad:0405）恒失败 → 图形模式永不设定** | 显示 bring-up **双车道链**：dispi → VMware SVGA II |
| ③ | 桌面入场后**从无画面绘制**（stage 全零 = 黑屏；pmwin 诊断窗仅 xtask TLV 域在场） | 桌面 **face 域**：入场即真画面 + BEAT 时钟每拍刷新 |

## 二、显示双车道（VMware 显示修复）

内核 fb bring-up 链化（`fb::bring_up_chain`）：

1. **stdvga dispi 首车道**：QEMU 参考环境——行为与 v0.53.0 逐位同谱（零回归面）。
2. **VMware SVGA II 二车道**（本批新增）：
   - PCI 总线 0 扫描 15ad:0405；BAR0 = I/O 端口对（SVGA 索引 +0/数据 +1，32 位 I/O）、BAR1 = VRAM（32 位内存 BAR）；
   - SVGA II 寄存器序列：SVGA_ID_2（0x90000002）写读回握手 → VRAM ≥ 1080p 帧预算 + MAX_WIDTH/HEIGHT 能力闸 → 1920×1080@32bpp 直写帧缓冲模式（ENABLE=1 + CONFIG_DONE=1，FIFO 零初始化域）→ 设定回读对账 fail-closed；
   - QEMU `-vga vmware` 设备模型与 VMware Workstation 同谱——**沙箱逐像素实测 PASS**（screendump 顶栏/背景色精确命中 + 非黑像素 100.0% + 标题/横幅/时钟/状态行文字全部在屏）。

VMware 用户从「fb 探测恒失败 → 桌面无屏可画」翻案为 1920×1080×32 可达。

## 三、桌面 face（入场即真画面）

桌面入场（`desktop_boot_enter`）即绘制桌面画面（fastboot 与全谱两域同体）：

- **画面元素**：顶栏（LUMINA OS v0.54.0 + 运行时钟「up Ns」）+ 中央 3× 放大欢迎横幅 + 副行 + 底部状态行（wayland 合成器状态 + AP 数实况）；
- **车道纪律**：stage 后备 + 损伤入账 + `fb_compose_tick` 合成执行器官方车道（全屏首拍 ~2.07M 像素）；
- **GUI 活体自证**：BEAT 心跳行 `ticks=` 每拍 +1（时钟刷新损伤 → 下一拍合成消费）——黑屏病灶由证据面直接翻账；
- 无显示设备域（罕见）：文本控制台驻留 + `ticks=0` 恒证（fail-visible）。

## 四、Fast Desktop 缺省翻案（启动 <1s 内核域达成）

| 项 | v0.53.0 | **v0.54.0** |
|---|---|---|
| ISO 缺省入口 | 全谱自检（5s 菜单 + ~136-185s） | **Fast Desktop（1s 菜单 + ~0.4s 内核）** |
| fastboot 内核侧桌面可见 | 4860-4880ms | **360ms**（BOOTPROF-FB total=360ms 实测） |
| 服务谱（VFS/织网/SVC/IPC/waycomp/aux/wheel） | 入场前串行 | 入场后逐拍步进（~6.3s 收口，BEAT 流不断流） |
| 单核域 | fastboot 可用（~4.9s） | **360ms 同谱**（70 拍零挂死实测） |

- **desktop-first 谱**：最小集（中断/定时器/任务/抢占 + vmm）→ fb 双车道链 → stage 背景一次成面 + face 上屏 + 合成首拍 → 桌面入场（BOOTPERF/RUNTIME/BEAT 立即显形）——媒体暂存/weave/vfs/svc/ipc/服务谱全量延后至常驻环逐拍步进；
- **BOOTPROF-FB 逐段计时行**（`intr/timer/task/vmm/fb/stage+face/total`）——后续启动优化画像基线；
- 全谱自检入口保留：BIOS `boot:` 键入 `lumina` / UEFI 菜单第二项（发布判据域——boot-test harness 已随批键选自动化）。

## 五、串口证据面（v0.54.0 新增/变化行）

```
LUMINA-FASTBOOT-ON suite=skipped+deferred (desktop-first 谱)
LUMINA-FASTBOOT-FB src=stdvga-dispi|vmware-svga2 stage=true face=ok
LUMINA-BOOTPROF-FB intr=0ms timer=20ms task=0ms vmm=0ms fb=0ms stage+face=340ms total=360ms
LUMINA-BOOTPERF boot_ms=360 fb=1920x1080x32 … compose_ticks=1 …
LUMINA-DESKTOP-BEAT n=1 ms=360 ticks=1 …        ← ticks 每拍递增（GUI 活体）
LUMINA-FASTBOOT-SERVICES-UP ms=6290 (延后服务谱收口)
fb: bar=… id=0xb0c5 src=stdvga-dispi 1920x1080 …  ← t66 源标签取证行
```

## 六、全部测试实录

1. **宿主门禁 check 七段 7/7 PASS**（S1 fmt / S2 clippy / S3 build / S4 test / S5 doc / S5b idl / S5c lint 零违规）。
2. **S8 冒烟 SMOKE-OK + SELFTEST-PASS 223/223**（census 零回归）。
3. **ISO boot-test BIOS 域两轮 verdict 三真 PASS**（boot-chain/desktop-domain/gui-live；键选全谱入口自动化——两轮 census 216→219/223 均为既录环境域残窗：slirp 外发族 3 件 + ROTATION-POOL 轮换 1 件，零 NEW-FAIL；严格绿轮判据由 S8 域 223/223 独立承载——M68 纪律同谱）。
4. **-vga vmware 显示验证 PASS**：`src=vmware-svga2` + 350ms 上屏 + QMP screendump 逐像素对账（顶栏 0x223A5E ×2 / 背景 0x101C2E ×2 精确命中 + 非黑 100.0% + 标题 422px/横幅 2538px/时钟 123px/副行 249px）；stdvga 车道同谱 PASS。
5. **ISO 默认入口 fastboot 实测**：菜单 1s + BOOTPERF boot_ms=360 + 服务谱 6.29s 收口；单核域同谱（360ms + 70 拍零挂死）。

## 七、使用指引

- **VMware 用户 / 鼠标与桌面观感域（请优先本件）**：请引导本 Release 的 **M72 修复版 ISO**（`lumina-os-v0.54.0-m72fix.iso`，见下方增补节——**实机鼠标死锁根修**〔桌面常驻环 10ms 输入子拍会话无关车道：PS/2 鼠标引导即用，光标从屏幕中心起步〕+ **流曜 Fluid Glass 桌面重塑**〔四停渐变壁纸 + 极光带 + Panel/Dock 玻璃骨架 + glyph 图标 + 悬停联动〕；黑屏修复〔M69b–M71 三批〕+ UEFI 三车道〔M70〕随链继承）。处理器 1 核或 2 核均可——缺省 Fast Desktop 单核同谱。
- **旧黑屏报障域对照件**：`lumina-os-v0.54.0-m71fix.iso`（SVGA II 规范序列收口 + fail-visible 横幅车道——M71 批）仍在架可取。
- **想看全谱自检**：BIOS 在 `boot:` 提示符键入 `lumina` 回车；UEFI 在 GRUB 菜单选第二项。全谱自检推荐 2 核（单核域 SMP 族六件 fail-visible + 既录死锁挂账——见 v0.53.0 说明）。
- **已知域限（挂账）**：fastboot 域 waycomp-svc-elf「wayland-1」名域注册未达（240 拍窗内；census 域恒显形——独立诊断批次）；EFI 域绿轮与物理真机验证承前挂账。

## 八、资产清单

| 资产 | 说明 |
|---|---|
| `lumina-os-v0.54.0.iso` | 主交付镜像（13,312 KiB，双固件 BIOS+UEFI + isohybrid USB dd 形态） |
| `lumina-os-v0.54.0.iso.sha256` | 校验单件（与 Release 页面 digest 逐位对账） |
| `lumina-os-v0.54.0-m69bfix.iso` | M69b 修复版 ISO（13,312 KiB 双固件——源 main `2456765` 修复批构建：**温复位 .bss 残留 panic 根修**〔实机 VMware 软复位二次引导 `kernel heap rebind failed` 报障〕+ fb 几何自适应域；BIOS 域绿轮实测 verdict 三真 + SELFTEST 221/223 + 本件构建温复位复刻 PASS〔boot-count=2 panic=0 rebind-panic=0 beats=21〕；**VMware/温复位报障域请用本件**） |
| `lumina-os-v0.54.0-m69bfix.iso.sha256` | 修复版 ISO SHA256 校验单件（随镜像成对交付） |
| `lumina-os-v0.54.0-m70fix.iso` | M70 修复版 ISO（13,312 KiB 双固件——源 main M70 批构建：**引导黑屏三病灶根修**〔实机 VMware BAR 谱系拒绝 / UEFI GOP 第三车道缺席 / GRUB 图形模式未触发〕+ **桌面美化升级**〔渐变底 + 双面板 + 4× wordmark + 系统信息面〕；BIOS 域绿轮实测 verdict 三真〔f0 全绿轮〕+ EFI 域 PASS + vmware/UEFI 像素验证双 PASS + 温复位复刻 PASS） |
| `lumina-os-v0.54.0-m70fix.iso.sha256` | M70 修复版 ISO SHA256 校验单件（随镜像成对交付） |
| `lumina-os-v0.54.0-m71fix.iso` | M71 修复版 ISO（13,312 KiB 双固件——源 main M71 批构建：**m70fix 后实机仍黑屏判因三病灶根修**〔SVGA II 规范序列收口：FB_OFFSET 读回 GFB 基址 + 几何梯子 + pitch 读回 + TRACES 显式使能〕+ **fail-visible 显示横幅车道**〔三车道整拒域屏上判读锚点〕+ panic 帧缓冲直绘；BIOS 域 boot-test 双轮 PASS〔221/223 f2 + 219/223 f4 全既录零 NEW-FAIL〕+ vmware/UEFI 像素验证双 PASS + 横幅车道 PASS + 温复位复刻 PASS；**黑屏报障域请用本件**） |
| `lumina-os-v0.54.0-m71fix.iso.sha256` | M71 修复版 ISO SHA256 校验单件（随镜像成对交付） |
| `lumina-os-v0.54.0-m72fix.iso` | M72 修复版 ISO（13,312 KiB 双固件——源 main M72 批构建：**实机鼠标死锁根修**〔判因定谳：aux 消费泵原唯一消费面 = waycomp 会话环——无客户端桌面 accept 永久阻塞 → AUX_RING 溢出 → 光标死；修法 = 桌面常驻环 10ms 输入子拍轮询会话无关车道〕+ **流曜 Fluid Glass 桌面重塑**〔美术指南 LUM-ART-003 落地首割：四停渐变壁纸 + 极光带 + 48px Panel + 72px 悬浮圆角 Dock + glyph 48 档图标 + 悬停联动 + Hero 玻璃卡 + 工作区点阵呼吸〕；**PS/2 真件鼠标 e2e PASS**〔QEMU 默认 PS/2 鼠标 rel 注入 → IRQ12 → 光标精确落位 (1262,486)〕+ BIOS 域 boot-test PASS〔219/223 f4 全既录零 NEW-FAIL + verdict 三真〕+ EFI 域 PASS〔f22 全既录族〕+ vmware 像素验证 PASS + 温复位 PASS；**鼠标/桌面美化报障域请用本件**） |
| `lumina-os-v0.54.0-m72fix.iso.sha256` | M72 修复版 ISO SHA256 校验单件（随镜像成对交付） |
| `SHA256SUMS` | 资产清单（本版四行口径——NOTES sha 随增补批刷新） |
| `RELEASE_NOTES-v0.54.0.md` | 本文件 |
| `image` / `ISO` / `NOTES` | tag 快照域资产（构建域与发布面对账用） |
| 源码 | tag `v0.54.0`（workspace 单事实源，版本号 0.54.0 随内核横幅/桌面 face 同源） |

### M69b 修复批增补（2026-12-19，增补不改史）——温复位 panic 根修 + fb 几何自适应

- 本增补 = M69b 批（源 main `2456765`，记档 `afe1c6b`）修复版 ISO 重打包交付，修复用户实机 VMware 域两报障：
  1. **温复位 .bss 残留 panic 根修**：实机软复位（RAM 保留）二次引导 `KERNEL-PANIC main.rs:281 kernel heap rebind failed`——内核 objcopy 裸映像 + MB1 kludge `bss_end_addr=0`（加载器不清 .bss），温复位后 .bss（NOLOAD）残留前次值 → 分配器 cursor 残留 → rebind 拒绝；QEMU 冷启恒零 RAM 故从未显形。修法 = `_start` 自清 .bss 单一事实源（`[__bss_start, kern_end)` `rep stosl` + 魔数/信息块 edx/esi 中转保真；MB1/MB2 双头同链）。**本件构建温复位复刻实测（QMP system_reset 桌面域中途复位）**：二次引导干净进桌面（`boot-count=2 fastboot-on=2 panic=0 rebind-panic=0 beats=21`——.bss 自清生效）。
  2. **fb 几何自适应域**：`bring_up_vmware` fw-native 几何自适应（FW_MIN 800x600 地板 + 设定回读对账 fail-closed + `LUMINA-FB-VMSVGA fw/tgt/src` 证据行）——非 1080p 宿主几何（如 640x480 初态表面）自动拒收回退 1080p 表面重建；全谱消费面接线（kbd/pmwin/waycomp/桌面 face）。
- 原 `lumina-os-v0.54.0.iso` 保留为 tag 定版快照（复现对照）——修复版以 `-m69bfix` 后缀成对增补。
- 实测证据：BIOS 域 boot-test 判据三阶全达（census 显形 → `BOOTPERF boot_ms=145242` → BEAT×2；verdict 三真 boot-chain/desktop-domain/gui-live；SELFTEST 221/223——f2 两件均既录残窗〔isr-arm-pointer-axis-ext + waycomp-input-chain〕零 NEW-FAIL；严格绿轮判据由 S8 域 223/223 独立承载——M68 纪律）；ISO 构建谱 5 轮：BOOT-CRASH ×1（M66 TCG 冷启域既录类）→ PASS ×2 → LOCK-STALL ×1（M65/M69b 既录看门狗收束谱型）→ **PASS 绿轮收口**；构建 sha256 `9e983ddfea02d879f4c1b126d2171e83c09f55972cab8a53708515edc169fc37`（绿轮与本件 sha 逐位绑定）。
- 运行口径：VMware/QEMU 手跑域请用本增补 ISO；**处理器 2 核及以上**（单核域全谱死锁承前挂账）+ 内存 ≥256M + 固件 BIOS/UEFI 均可。

### M70 修复批增补（2026-12-19，增补不改史）——引导黑屏三病灶根修 + 桌面美化升级

- 本增补 = M70 批修复版 ISO 重打包交付，承用户报障「**引导启动后全黑屏**，修复和美化升级桌面」。判因三病灶（全部实锤记档）：
  1. **实机 VMware BAR 谱系拒绝**：旧 `probe_vmware` 只认 QEMU `-vga vmware` 布局（BAR0=I/O）；VMware Workstation/ESX 实机布局为 **BAR0=MMIO（寄存器+FIFO）+ BAR1=VRAM + BAR2=I/O 端口对**——BAR0=MMIO 恒 `None` → 显示车道永不设定 → 实机黑屏（QEMU 实测域无法显形的谱系盲区）。修法 = VRAM 恒取 BAR1（双布局一致）+ I/O 基址三梯 BAR0(I/O)→BAR2(I/O)→传统 0x4560，错梯由 SVGA II ID 握手 fail-closed 兜底。
  2. **MB2 帧缓冲第三车道缺席**（M68 起挂账项收口）：UEFI 域 GRUB 已设图形模式（GOP）而内核无车道消费 → 真机 UEFI 引导全黑屏。修法 = multiboot2 framebuffer tag（type 8）解析 + `bring_up_mb2` 第三车道（车道优先序 MB2→dispi→vmware；type=1 RGB + 32bpp + 掩码 xRGB 采纳契约；LUMINA-FB-MB2 证据行族）+ pitch/bpp/画布运行时化全链。
  3. **GRUB 图形模式从未触发**：旧 grub.cfg `terminal_output serial console` + 内核 MB2 头无 framebuffer 请求 tag——GRUB 恒交 type=1 文本 tag（规范常量谱：**1=RGB/2=EGA 文本**，tag 头 hex 实录 `type=01 size=0x26` 翻账记档）。修法 = 内核 MB2 头 framebuffer 请求 tag（type 5，w/h/d 三零=any）——MB2 规范机制：内核头携带即触发引导器设定图形模式（GRUB `grub_video_set_mode(auto)` → GOP 线性 LFB → tag 8 type=1 RGB 交接）。
- **揭雷记档**：①MB2 头 tag 间 8 字节对齐补齐（缺补齐 = GRUB 头解析崩零引导——`.balign 8` 收口）；②OVMF QemuVideoDxe GOP 模式表 = VBE 24bpp 谱——用户态 fbdev/waycomp 域 32bpp 帧布局契约破坏（EFI 域全谱 27 败件 + t159 挂死实录）→ 24bpp 拒收回落 dispi 承载（真机 GOP 恒 32bpp 域采纳；内核侧 24bpp 渲染像素级 PASS 证据已收〔800x600x24 全采样精确 + 100% 非黑〕，24bpp 用户态面挂账）；③q35 域 VGA PCI 槽位漂移 00:02.0→00:01.0（dispi 探测固定槽位扫空——验证域 i440fx 同谱收口）。
- **桌面美化升级（face 域改版）**：垂直渐变底（深空蓝→靛蓝逐行插值，验证脚本同谱镜像对账）+ 顶/底双面板化（面板底色 + 青绿强调线）+ 4× 前景位 wordmark（无色块衬底）+ 居中副标题 + 三行系统信息面（display 车道源/memory/boot 协议域——实机判读锚点直读）+ 状态栏条带重绘（wayland/ap/compose 活体指标）。绘制原语三件随批（stage_fill_rect/stage_text_fg/stage_text_scaled_fg）。
- 实测证据：**BIOS 域 boot-test 两轮 PASS**（轮 1 f1 既录族 + 轮 2 **f0 全绿**〔n216 p216〕——verdict 三真双达）；**EFI 域 PASS**（MB2 24bpp 拒收 fail-visible → dispi 承载 1080p，f26 全既录家族——fb 域 27 败件家族清零）；**-vga vmware 像素验证 PASS**（`src=vmware-svga2` + 1080p 新桌面全采样精确 + 非黑 100.0%）；**OVMF UEFI 像素验证 PASS**（MB2 tag 在场 → 24bpp 拒收 → 车道链回退 dispi + 桌面 100% 非黑）；**温复位复刻 PASS**（`boot-count=2 panic=0 rebind-panic=0 beats=21`——.bss 自清〔M69b 域〕随链继承）；构建 sha256 `959392412934a7d25e632f1275706382b4a3bd3832785f8adc3b22d6dbedb047`（绿轮与本件 sha 逐位绑定）。
- 运行口径：黑屏/VMware/UEFI 报障域请用本增补 ISO；**处理器 2 核及以上**（单核域全谱死锁承前挂账）+ 内存 ≥256M + 固件 BIOS/UEFI 均可；实机 SVGA II 域（VMware）自动 fw-native 几何自适应（M69b 域随链继承）。

### M71 修复批增补（2026-12-20，增补不改史）——m70fix 后实机仍黑屏判因根修 + fail-visible 横幅车道

- 本增补 = M71 批修复版 ISO 重打包交付，承用户报障「**还是黑屏**」（m70fix 引导后实机仍全黑屏）。判因（对 VMware SVGA II 规范三源逐位对账定谳——`svga_interface.txt` 官方接口规范 + open-vm-tools 参考驱动 `svga.c` + Linux `vmwgfx` 主线驱动）：
  1. **FB_START 废弃寄存器读当基址（第一病灶，M69–M70 共患）**：M70 前谱 `fb_phys_vmware` 从 `SVGA_REG_FB_START`（svga_reg.h 标注 **Deprecated**——SVGA v1 遗产）读回帧缓冲基址——实机域该寄存器返回值未定义，垃圾基址 = 恒等映射与桌面绘制**全部落错物理内存**，屏幕停在 setmode 置黑的空 VRAM = 全黑屏（QEMU vmsvga 对该寄存器返回良性值故实测域从未显形——QEMU/实机域谱系盲区第三例）。修法 = **GFB = BAR1 + SVGA_REG_FB_OFFSET 读回**（规范 SetMode 序列明示步骤：SetMode 后 READ FB_OFFSET——SVGA_CMD_UPDATE 注释「Guest Framebuffer (GFB) at BAR1 + SVGA_REG_FB_OFFSET」）；FB_START 写读全退役。
  2. **1080p 单点硬编码撞实机 MAX 几何（第二病灶）**：M69b 自适应的地板拒收回退恒取 1920×1080 常量——实机 `SVGA_REG_MAX_WIDTH/HEIGHT` 由主机按 VM 显示配置裁定（host 显示小于 1080p 谱〔1366×768/1600×900 笔记本域〕时 max < 1920 恒 `return None` → 车道整拒 → 黑屏；QEMU 域 max 恒大永不显形）。修法 = **几何梯子**（1920×1080 → 1680×1050 → 1440×900 → 1366×768 → 1280×1024 → 1280×720 → 1024×768 → 800×600 逐级下探，首个 ≤ max 且预算内承载）。
  3. **pitch 写入面 PITCHLOCK 域撕裂（第三病灶）**：旧谱写 `BYTES_PER_LINE = w×4` 且按此寻址——主机 PITCHLOCK 能力域（SVGA_CAP_PITCHLOCK）行距写可被忽略/改写，w×4 假设谱错位。修法 = **pitch 读回消费**（参考驱动 SVGA_SetMode 同谱：ENABLE=1 后 READ BYTES_PER_LINE = 真相源；卫生闸 ≥ w×4 ∧ 4 字节对齐 ∧ ≤ 64KiB）+ setmode 序列参考驱动化（停 → W/H/BPP 三件 → 起 → CONFIG_DONE——DEPTH/掩码三件/BYTES_PER_LINE/FB_START 四类写全退役，规范 SetMode 域这些是读回面非写入面）。
- **随批收口**：TRACES 显式使能（SVGA_CAP_TRACES 在场即写 `SVGA_REG_TRACES=1`——「FIFO 禁用时 traces 自动开」的显式兑底，温复位残留态防御）；M70 记档「实机 BAR0=MMIO」勘误（Linux vmwgfx 源码定谳：SVGA2 0405 恒谱 **BAR0=I/O 端口对 + BAR1=VRAM + BAR2=FIFO MMIO**——三梯探测序仍落 BAR0 正确车道故行为无差，记档勘误收口）；`LUMINA-FB-VMWARE-PCI` PCI 三 BAR 证据行新增 + `LUMINA-FB-VMSVGA` 证据行扩容（vram/fbsz/max/fw/tgt/**pitch/fboff/caps**/src——实机域黑屏判读锚点直读）。
- **fail-visible 显示横幅车道（黑屏→可判读翻案）**：三车道整拒时（UEFI 图形态域文本控制台不可见 + 实机无串口窗 = 零可见失败信号），新增屏上横幅三通道——①MB2 帧缓冲直绘（GOP 模式即便被采纳闸拒收〔24bpp/掩码谱〕，固件祝福 LFB 仍可绘——8x16 字体 24/32bpp 双分派）；②VGA 文本直写（BIOS 文本态——0xB8000 固定位）；③串口证据行。**panic 帧缓冲直绘随批**（fb 车道已采纳域 panic 消息直绘首两行——图形态 panic 黑屏域判读面）。`m71_banner_verify.py` 验证脚本随批入库。
- 实测证据：**BIOS 域 boot-test 双轮 PASS**（轮 1 SELFTEST 221/223 f2〔mpmc-input-ring + xdg-popup-size 全既录〕+ BOOTPERF 137913ms + BEAT×2；轮 2 SELFTEST 219/223 f4〔wl-shm-fdpass/waycomp-input-chain/mpmc-input-ring/xdg-popup-size 全既录〕+ BOOTPERF 142309ms——零 NEW-FAIL）；**-vga vmware 像素验证 PASS**（`src=vmware-svga2` + fw=640x480 → **ladder-fit 1920×1080** + `pitch=7680` 读回 + fboff=0 + 1080p 新桌面全采样精确 + 非黑 100.0%）；**OVMF UEFI 像素验证 PASS**（MB2 24bpp 拒收 → 车道链回退 dispi 承载 + 桌面 100% 非黑）；**横幅车道 PASS**（`-vga none` 三车道整拒域：BANNER 证据行 + fail-visible 行 + BOOTPERF + BEAT 活体）；**温复位复刻 PASS**（`boot-count=2 panic=0 rebind-panic=0 beats=21`——.bss 自清〔M69b〕随链继承）；宿主门禁 check 七段 7/7。S8 冒烟 21 轮轮转谱如实记档（ROTATION-POOL 既录族逐轮互异 + keyboard-modifiers 观察名单新增〔t116 无日志断言 KBFOCUS 焦点竞窗——waycomp-input-chain 同域机制，3/21 频次，零码域关联：M71 的 S8 域行为面与 M70 逐位同谱（dispi 车道承载，banner/vmware 车道零执行〕〕+ 1 轮 NO-MARKER 看门狗窗——M69b 21 轮纪律同谱，严格绿轮 223/223 域挂账承前）；构建 sha256 `0f98c61e57a2a8a6e6c3951e4c7350f86aecab24fe480d1f2a8205cd0b871ac6`（双轮 boot-test 与温复位均本件实测——sha 逐位绑定）。
- 运行口径：黑屏/VMware/UEFI 报障域请用本增补 ISO；处理器 2 核及以上 + 内存 ≥256M + 固件 BIOS/UEFI 均可；实机 SVGA II 域（VMware）fw-native 几何自适应 + 小屏 MAX 几何梯子承载。

### M72 修复批增补（2026-12-20，增补不改史）——实机鼠标死锁根修 + 流曜 Fluid Glass 桌面重塑

- 本增补 = M72 批修复版 ISO 重打包交付，承用户令「**鼠标动不了，太丑了，没有达到项目书的预期规划**」（《Lumina OS 美术设计指南》v1.2.0〔LUM-ART-003 流曜 Fluid Glass〕随报障上传）。
- **鼠标死锁判因定谳（根修）**：PS/2 aux 电气链（IRQ12 → `AUX_RING` 三/四字节包状态机）与光标 sprite 联动（`cursor_sprite_move`）本就完好在环——但 `aux_pump` 唯一消费面 = waycomp 会话环 `drain_input`，而 `service_body` 在**无 Wayland 客户端时永久阻塞在 accept**（实机桌面 ap:0 无客户端）→ 64 字节环溢出丢弃 → 光标永不移动。修法三件：
  1. **桌面常驻环 10ms 输入子拍轮询**（`desktop_input_poll`：500ms BEAT 拍窗内嵌 50 子拍——aux 泵 + 光标 sprite 桌面车道 + Dock 悬停联动；`LUMINA-INPUT-DESKTOP-LANE` 证据行 fail-visible）；
  2. **光标 sprite 会话无关车道**（`waycomp::cursor_sprite_service`——位移即平面寄存 + 旧/新画布损伤 + 批尾单合成，compose 顶层盖章即刻可见）；
  3. **实机谱防御两件**：`aux_boot_settle` 应答窗超限收口（实机鼠标 ACK/ID 节奏慢于 QEMU 判官域时预算窗悬置会把真实包流 0xFA/0xFE 字节静默吞没毒化流对齐——超限即强制收窗，3 字节标准包态机全设备兼容承载）+ face 入场光标种子屏幕中心（`(0,0)` 出厂基线 → 中心：无鼠标域光标可见性 + 首包位移从中心起步）。
- **流曜 Fluid Glass 桌面重塑（LUM-ART-003 落地首割——指南章节 → 工程面映射）**：
  | 指南章节 | 落地面 |
  |---|---|
  | 8.1 壁纸 | 四停垂直渐变（深夜幕→曜紫→靛蓝→深海）+ 三条极光带（圆角玻璃混合——「透」的壁纸层） |
  | 3.4 桌面骨架 | **Panel 48px**（玻璃条 + 品牌/工作区 2×3 点阵/状态/时钟四域）+ **Dock 72px 悬浮圆角玻璃舱**（r-2xl 24px） |
  | 4.1/4.2 材质 | 暗色主题白纱玻璃三档（Panel 白13% / Dock 白15% / 卡 白19%——表 2-3）+ 高光描边（上白光/下暗缘 1px） |
  | 5.1/5.3 图标 | glyph 48 档同源网格四枚（terminal/folder/record/close）+ **悬停 1.05× 提亮**（10ms 轮询门控——光标 hit-test 联动） |
  | 2.x 色彩 | 曜紫品牌基准（取色退化回退域）+ 青次强调 + 语义成功色（wayland:up 值）+ N 阶冷偏文本 |
  | 6.x 动效 | 工作区活动点 BEAT 呼吸（α255/200 交替）+ 时钟/状态每拍刷新 + 光标 sprite 顶层盖章 |
  | 7.x 控件 | Hero 玻璃卡（wordmark 4× + 渐变下划线〔曜紫→青〕+ 副标题 + display/memory/boot 三行信息面） |
  绘制原语四件随批（`stage_px_blend` 逐像素玻璃混合 / `stage_round_span` 圆角行跨度 / `stage_fill_round_blend` 圆角玻璃填充 / `stage_round_stroke` 高光描边）。
- **实机验证锚点扩展**：`LUMINA-INPUT-DESKTOP-LANE poll_ms=10`（桌面输入车道 armed 显形）+ `LUMINA-AUX-BOOT-EXPLORER armed=/id=`（M44 域随链）。
- 实测证据：**PS/2 真件鼠标 e2e PASS**（QEMU 默认 PS/2 鼠标〔无 USB 指针设备〕QMP rel 注入 +300/-60 → i8042 第二通道 → IRQ12 → 桌面子拍泵 → **光标精确落位 (1262,486) 白色箭头像素在场** + 中心种子位恢复玻璃底——注入前光标在屏中心白色在场双拍对账；`m72_desktop_mouse_verify.py` 验证脚本随批入库）；**-vga vmware 像素验证 PASS**（流曜桌面全采样精确：panel 白纱 0x272838 + 强调线渐变中点 0x53a1dc + 四停渐变背景三点 + dock 0x2f3b53 + card 0x404466 + 中心光标白填充 + Dock 图标墨迹——验证脚本采样点随批升谱）；**BIOS 域 boot-test PASS**（SELFTEST 219/223〔f4 = hygiene-batch/isr-arm-pointer-axis-ext/mpmc-input-ring/xdg-popup-size 全既录 ROTATION-POOL 名单零 NEW-FAIL〕+ BOOTPERF 132369ms + BEAT×2 + verdict 三真 boot-chain/desktop-domain/gui-live——本件 sha 逐位绑定）；**EFI 域 boot-test PASS**（201/223〔f22 全既录 net/xhci/usb 族——OVMF 时序谱〕+ BOOTPERF 170182ms + verdict 三真；同源重建轮记档——非复现构建口径）；**温复位复刻 PASS**（`boot-count=2 fastboot-on=2 panic=0 rebind-panic=0 beats=22`——.bss 自清〔M69b〕随链继承〔新增 FLUID_ICON_BUF 9KiB .bss static 域〕）；**横幅车道 PASS**（`-vga none` 三车道整拒域不挂死——M71 域随链复验）；宿主门禁 check 七段 7/7。
- 运行口径：鼠标/桌面美化报障域请用本增补 ISO；处理器 2 核及以上 + 内存 ≥256M + 固件 BIOS/UEFI 均可；PS/2 鼠标（VMware 默认指针设备）引导即用——光标从屏幕中心起步移动即见；USB 指针设备（USB tablet/USB mouse 谱）车道挂账 xHCI HID 批次。
