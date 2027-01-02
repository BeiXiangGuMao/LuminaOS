# Lumina OS v0.65.0 发布说明

**M84 排障批④：渲染基元屏域钳制根修 + setres 后 stage 域失同步双病灶根修 + `tasks` 命令实装 + 构造性安全位收口——三族新雷审计器（除零/减法下溢/硬 panic 面）全库扫描归零（92 命中全假阳）**

- 发布日期：2027-01-02
- 前序版本：v0.64.0（tag `v0.64.0`）
- 本轮 tag：`v0.65.0`
- ABI：v0.27 维持（零新号）
- 自检基线：**257/257** 维持（排障批零新自检项——修复面全在既有判据内）；残窗池维持 23 员
- ISO：`lumina-os-v0.65.0.iso`（15,360 KiB 双固件 BIOS+UEFI x64 + isohybrid USB 形态）sha256 `03b4c538bce41a28eb8ce4524b7dbfe09cbdaf05fcb735baa1147f6638869382`（构建行 = 实文件 = .iso.sha256 三方逐位对账；同树双构建逐字节一致 03b4c538×2）

## 一、本轮主旨

承用户令「还是有报错啥的，完全排查一遍渲染部分和所有命令」——批①②③
（字面量长度雷 / 单点累计越界 / 拷贝增量失同步 + 槽位谱域）之后第四
轮：**新雷族三审计器全库扫描 + 渲染基元与分辨率切换链两处结构性根修
+ help 宣传命令缺失实装**。审计器方法论延续前批（命中即人工核毕分
类真/假阳），本轮三族 92 命中全假阳——panic 面经批①②③已清域；真
缺陷在三族之外的结构域显形（见下）。

## 二、审计器三族（scripts/m84_audit_*.py）

- **族 I 除零/模零**（`m84_audit_arith.py`）：动态分母除/模无守卫扫
  描——15 命中全假阳（span 支路常量 / clamp 域 / nrows 白板守卫 /
  upem==0 拒收 / GLYPH_W 常量 / fb::height ≥1080 定谱）；
- **族 II 减法下溢→巨索引**（`m84_audit_sub.py`，渲染域重点）：界域
  命名启发——20 命中全假阳（r ≤ min(w,h)/2 钳制谱 / fb_damage 负坐
  标拒收 / cursor sprite 屏域 clamp / KEYMAP 长度域拒收 / module_span
  end≤start None / glyph 码点域守卫）；
- **族 III 硬 panic 面**（`m84_audit_panic.py`）：unwrap/expect/
  panic!/assert 族——57 命中全假阳（vecfont 全 `#[cfg(test)]` 域 +
  启动期堆 rebind fail-early 设计 + DropOutcome::Ask 先行分流守卫）。

## 三、渲染域根修（实机可感）

### 1. stage 基元屏域钳制（stage_px_write / stage_px_read / 批量双核）

**病灶**：stage 画布容量 = max(LFB_BYTES, stride×h)（8 MiB 定谱），
而 `stage_px_write` 仅按**页缓冲界**裁剪、无**屏宽/屏高**裁剪——任何
越过右屏缘的像素**回绕写入下一行**（页界内偏移恒可写）：涟漪环右缘
（Bresenham 八拓扑点直写 `stage_px_blend`——640 宽域最右槽 cx+r =
674>640 必现）、越缘文本条带同谱。**根修**：四基元（px_write /
px_read / fill_rect_batch / blend_span_batch）统一加屏域上界钳制
（行下缘跳过 + 段宽屏界钳制 + 越界读写静默丢弃/回 0）——基元级单点
收口，全消费面（桌面绘制/窗内容/Dock/涟漪/弹簧/文本三面）免疫。

### 2. setres 后 stage 域失同步双病灶（fb::reconfig）

**病灶**：`reconfig` 只更新 LFB 三原子（FB_W/FB_H/FB_STRIDE）：
① **STAGE_STRIDE 残留旧几何** → stage 画布按旧 stride 排布 = setres
切换后全链重涂**整屏错位**；② SURFACES 表 stage 层 bounds 残留旧
几何 → compose blend 旧界外像素不入样（透明→黑域）= **界外整块黑
屏**。t247 RES 段只断言几何读数、切换间零重涂零合成——双病灶判官
盲区（System 窗实机 panic 同谱），实机 `setres` 显形。**根修**：
reconfig 内 stage 域双同步（STAGE_STRIDE 随更 + `SurfaceTable::
update` stage 层 bounds 随更——几何单一事实源三面一致）。

## 四、命令面根修

- **`tasks` 命令实装**：help 名册第三行宣传已久但派发缺失 → 输入
  `tasks` 落 `_` 域回「unknown:tasks」（用户报「还是有报错啥的」
  直系：宣传的命令却报错）。实装 = 任务管理器窗快捷开窗（`open
  tasks` 同构），DESKCON_CMDS 32→33 用法条目随行（help 清单 / 用法
  行 / Tab 补全三面同源）；
- **`open` 用法行补全**：app 名册七员（terminal/files/system/
  network/editor/**tasks/browser**）——旧用法行缺末二员；
- **构造性安全位**（批③ cp/mv/ev/clock 同族漏网）：`ls` 回显 lb
  56→64（最坏 2+40 名+1+20 位+1 = 64 精确界——大文件/脏元数据尺寸
  域零 panic）；`netstat` 计数行 cb 96→112（四计数全 u64 最坏 102）；
  Tasks 窗进程名容量守卫（fail-cosmetic——动态长名零 panic，批②
  windows 行守卫同构）。

## 五、随行修正

- xtask attr 宿主测试三断言随池 22→23（批③入池漏更 attr 域——
  本批补齐，12/12 复绿）；
- 宿主门禁 651 测试全绿（workspace 全域）。

## 六、测试实录

- clippy 零告警 + cargo test **651 PASS** + xtask 12/12；
- S8 冒烟六轮（本批四 + 干净 v0.64.0 基线二）：败件全既录池内
  （r5 收敛至批③两常占员 xhci-irq/echo-ghost）**零 NEW-FAIL**；
  input-isr-arm/mpmc-input-ring/recon-window-plan 双树互现互异 =
  环境域翻动员谱（机器归因 ROTATION-POOL）；
- T228-COMP/SPEC（命令名册 33 员 + help 三断言）、T243-BATCH（批量
  核逐位恒等——屏域钳制后拍照域 64×14 界内零扰动）、T247-RES
  （dispi 真切换往返）三面引导串口实证恒绿；
- **ISO EFI 全谱域基线对照**：v0.64.0 与本批树同域（OVMF + GRUB
  Full Self-Test 键选）各 232/257——**24 核心败员逐位一致**（+
  1 互异翻动员 mpmc/tlv——时敏域轮转谱）：ISO EFI 全谱域败谱 =
  前版同谱（OVMF/multiboot2 环境域），本批零回归；
- ISO v0.65.0 双域 boot-test：**BIOS PASS（277436 ms）+ EFI PASS
  （216685 ms）**——判据三阶（census / BOOTPERF / DESKTOP-BEAT×2）；
- 可复现性：同树双构建 sha256 逐字节一致（03b4c538 ×2）。

## 七、挂账

- 真机域 setres 实测（切换后桌面全链重涂 + 大模式无黑域——S8 自检
  域不触发重涂链，VMware 窗口复核）；
- m84 三族审计器入库 xtask lint 门禁候选（S5c 扩面——承前批扫描器
  同挂账）；
- 承前挂账不变（真机域七槽 Dock / RTL8152 四面 / RTL_VER / GPU 硬件
  队列 / S8 严格绿轮域）。
