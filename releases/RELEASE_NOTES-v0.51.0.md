# Lumina OS v0.51.0 发布说明

**M64 续批 + 收尾定版轮——lumina_window 常驻公告面翻账 + 真客户端 bind 车道**

- 发布日期：2026-12-09
- 前序版本：v0.50.0（tag `v0.50.0`，commit `4cb6109`）
- 本轮 tag：`v0.51.0`
- ABI：v0.26 维持（纯协议面/公告面/账面零新号）
- 自检基线：**220/220**（QEMU 退出码 33 自动验收）；CI 双面板 S8 required **490** + longrun **498**

## 一、本轮落账（M64 续批笔147）

### 笔147 M64-ANNOUNCE t220——lumina_window 常驻公告面翻账 + 真客户端 bind 车道

M64 开工批挂账兑现（「常驻公告 156→192 B 六目 + 真客户端 bind 车道续批兑现——翻账预告」摘牌）：

- **kernel `waycomp::GLOBALS` 第 6 槽 lumina_window v1 真化**：name 6 v1 真公告入列，
  与 prism 协议面 `WlIface::LuminaWindow` 全谱同源；name 0 空白槽零公告语义
  保留为容量域通用闸（名单可短于容量）。常驻公告账 **156→192 B 六目翻账落定**。
- **内核侧 40+ 处字节账金值随批翻账**：t104/t110/t113-t120/t123/t124/t128/
  t129/t131/t132/t133/t135/t139/t145/t159/t164/t167 全谱——156/168/324→
  **192/204/396** + gcount 5→6 + t110 walk 全谱 12 公告（6+6）+ ann_expect
  第六目 36 + ann % 5→6 + t119 walk==6 + `announce=192` 取证戳。
- **WC_SVC/INPUT 双 ELF gen 同源随行**（`gen_m42_elf_lane.py`）：globals blob
  五目→六目 192 B（+ lumina_window v1）+ obj 改写环 6 锚 @0..156 + send
  imm32 192 + `WC_EV_TARGET` 168→**204** + `INPUT_TOTAL_TARGET` 304→**340**
  ——`exec_images_gen_m42_elf.rs` 重生成 65 行随行。
- **prism 宿主新件 `lumina_window_announce_bind`**：192 B 六 global 逐条声明序
  对账 + registry bind lumina_window v1 对象装表 + 真绑定对象 raise 环顶重排
  + UnknownGlobal NEG——宿主 75→**76** 例全绿。
- **t220 内核真车道四相位活体**（wire 壳 ⇄ unix socket 回环——t104 车道同谱）：
  - 〔a〕**ANN**：get_registry → 192 B 六 global 声明序逐条解析金值（五既录 +
    lumina_window name=6 v1——翻账面主证）；
  - 〔b〕**BIND**：真客户端单流批 bind compositor/seat/lumina_window v1 +
    create_surface 0x31 + get_keyboard——静默承接域 + caps/keymap/repeat_info
    + kb enter/modifiers **96 B 全账**排干；
  - 〔c〕**STACK**：raise/lower/activate 三请求经真绑定 0x71 对象出域——
    WLCOMP_STACKREQ 增量恰 3 + 环位缺席自登记快径 + activate 焦点跟随 kb 真
    绑定域 + sync done/delete_id 尾对读金值 **tail=(0x61,0xc0000,0x1,0xc0001)**；
  - 〔d〕**NEG**：未知接口名 roster 外拒答 + 版本上界越界 v2>v1 拒答双臂
    fail-visible EOF 显形 + 常驻续接零扰第三会话 192 B 复证。
  - 标记五件 **T220-ANN/BIND/STACK/NEG/OK**。

### 随行揭雷三例（pre-fix 首割实录随批翻账）

1. **NEG 会话 connect 互等死锁**：常驻 accept→session_loop 逐连接串行域——
   客户端 NEG 新会话 connect 与未关闭的 (a) 会话互等，boot 挂死 watchdog 收场。
   翻账：会话生命周期收场（stack 段尾 `sys_close` EOF 归 accept）——t110
   三轮「每轮 SHUT 后再连」先例同谱收口。
2. **t159 NEG 段合成 fixture 预留槽翻账**：第 6 槽 name 0 预留 → lumina_window
   v1 真化与常驻 roster 同谱（NEG 段公告账 156→192 B，`out_len == 192 + 32`
   对读锚随行）——xdg-shell-loop NEW-FAIL 首割实录随批翻账。
3. **t220 (b) 排干金值 48→96**：batch1 回执全账 caps 12 + keymap 20 +
   repeat_info 16 + kb enter 20 + modifiers 28 = **96 B**——v0 48 B 半账
   时序依赖退役。

### 残窗族 ROTATION-POOL 名单延续（16→18 成员随批）

- **elf-service-migration**（t108 fbdev ELF 服务 boot-paint 窗域——M63 轮转
  实录 serial-arc-run5/6/7 三连在档 + green-run16 PASS 互异证据）。
- **recon-window-plan**（t146 bit24 TCG 缺席 recon 计划窗域——与既录
  tsc-deadline-recon 同 MSR/LVT 电域家族，TCG 时序残窗谱）。
- 零码域关联批次判据不改码纪律既录。

## 二、三面同步

- SELFTEST 219→**220**（t220 census 入列）；双面板 532→**537**（S8 required
  485→**490** + longrun 493→**498**——五标记双面入列）；xtask
  SELFTEST_EXPECTED **220/220**。
- ABI v0.26 维持（纯协议面/公告面/账面零新号）。
- prism 宿主 75→**76** 例全绿。

## 三、冒烟实录口径收口

- **新件恒绿零失败**：T220 五标记全谱每轮显形（T220-ANN ann=true globals=6
  bytes=192 lumina=true + T220-STACK tail 金值逐轮一致）+ T217/T218/T219
  既有新件同谱恒绿。
- **失败件全谱 ROTATION-POOL 既录名单内逐轮互异零 NEW-FAIL 定着**：
  run4〔waycomp-input-chain 单残窗〕→ run5〔waycomp-input-chain +
  hygiene-batch + xdg-popup-size 三残窗〕→ run6〔waycomp-input-chain +
  mpmc-input-ring 双残窗〕——18 成员既录名单内 + 族⑤判据零真缺陷 +
  boot_crash=false 逐轮归档。
- run3 BOOT-CRASH（n19 引导期快败——TCG 竞窗族，归因分级 BOOT-CRASH 如实
  记档零码域关联）+ 撞窗不改码纪律既录。
- 定版复跑（v0.51.0 二进制）：219/220 单残窗（isr-arm-pointer-axis-ext——
  名单内）——升版定版轮零码域改动实录收口。

## 四、资产清单

| 资产 | 说明 |
|---|---|
| `lumina-os-v0.51.0-src.tar.gz` | 定版树源码包（archive 排除 releases/ 历史包） |
| `lumina-os-v0.51.0-artifacts.tar.gz` | 真件介质（musl/fonts/elf 探针） |
| `RELEASE_NOTES-v0.51.0.md` | 本说明 |
| `SHA256SUMS` | 全资产校验和 |
| `lumina-os-image-v0.51.0.tar.gz` | 编译可用镜像（kernel.bin + initrd 四件 + run-qemu.sh + SHA256SUMS） |

## 五、挂账（已知未做）

- 物理机专属窗六项（R1 bit24 物理判读 / R3 24h-72h / R1′ 真机电域 / R4 真
  ICD / R6 人手真件 / R8 真损域）——车道面全部在环，物理值随物理窗口批次清账。
- klog 行格式化出域消费面 + ts_ms 直读面。
- 残窗族 ROTATION-POOL 名单延续（18 成员既录）+ 归因器证据面 DX 欠账延续。
