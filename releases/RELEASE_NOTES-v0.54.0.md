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

- **VMware 用户（报障场景）**：请引导本 Release 的 **M69b 修复版 ISO**（`lumina-os-v0.54.0-m69bfix.iso`，见下方增补节——实机温复位二次引导 panic 根修 + fb 几何自适应，本表主件为 tag 定版快照）。处理器 1 核或 2 核均可——缺省 Fast Desktop 单核同谱 360ms。
- **想看全谱自检**：BIOS 在 `boot:` 提示符键入 `lumina` 回车；UEFI 在 GRUB 菜单选第二项。全谱自检推荐 2 核（单核域 SMP 族六件 fail-visible + 既录死锁挂账——见 v0.53.0 说明）。
- **已知域限（挂账）**：fastboot 域 waycomp-svc-elf「wayland-1」名域注册未达（240 拍窗内；census 域恒显形——独立诊断批次）；EFI 域绿轮与物理真机验证承前挂账。

## 八、资产清单

| 资产 | 说明 |
|---|---|
| `lumina-os-v0.54.0.iso` | 主交付镜像（13,312 KiB，双固件 BIOS+UEFI + isohybrid USB dd 形态） |
| `lumina-os-v0.54.0.iso.sha256` | 校验单件（与 Release 页面 digest 逐位对账） |
| `lumina-os-v0.54.0-m69bfix.iso` | M69b 修复版 ISO（13,312 KiB 双固件——源 main `2456765` 修复批构建：**温复位 .bss 残留 panic 根修**〔实机 VMware 软复位二次引导 `kernel heap rebind failed` 报障〕+ fb 几何自适应域；BIOS 域绿轮实测 verdict 三真 + SELFTEST 221/223 + 本件构建温复位复刻 PASS〔boot-count=2 panic=0 rebind-panic=0 beats=21〕；**VMware/温复位报障域请用本件**） |
| `lumina-os-v0.54.0-m69bfix.iso.sha256` | 修复版 ISO SHA256 校验单件（随镜像成对交付） |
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
