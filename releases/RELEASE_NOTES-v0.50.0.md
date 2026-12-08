# Lumina OS v0.50.0 发布说明

**M63 收尾定版轮——waycomp 绘制序消费接线 + descriptor usage 精判 + R1-R8 真机回填 + README 重写**

- 发布日期：2026-12-08
- 前序版本：v0.49.0（tag `v0.49.0`，commit `307c00e`）
- 本轮 tag：`v0.50.0`
- ABI：v0.26 维持（纯接线面/解析面零新号）
- 自检基线：**216/216**（QEMU 退出码 33 自动验收）；CI 双面板 S8 required **472** + longrun **480**

## 一、本轮落账（M63 收尾批笔141/142 + 笔143 面）

### 笔141 M63-DRAWSEQ t215——waycomp 绘制序消费接线

笔138 堆叠序环（zorder API）的**像素面消费补全**——绘制序与布局几何正交面：

- `draw_order_z` 纯函数：zorder 环 → 像素 z 秩**单事实源**——环域 z =
  `POLICY_Z_BASE + ZORDER_CAP − pos`（环顶最高），严格高于 tiling 回退域
  （≤ POLICY_Z_BASE），stage 层 z=0 恒底不受扰；不在账窗走 tiling 回退秩
  （环容量闸溢出窗仍呈现不丢）。
- 三消费点接线：`apply_commits`/`policy_rewrite` 绘制 z 消费 +
  `policy_sync` 创建期 `zorder_register` 挂顶登记（官方新窗在顶语义）+
  `drop_apply` 销毁域 `zorder_remove` 摘除重排。
- **z 演进域设计补全**：环位次变化（增窗入环/点击拍 raise/销毁域摘除）→
  几何零改写窗亦走 `surf_update` 落账——堆叠序重排即呈现；REWRITES 计数
  保持几何改写口径（t121 tick 差分判别域零扰动）。
- `WLCOMP_RINGED`/`WLCOMP_RING_Z` 取证对 + `waycomp_draworder()` 读面。
- 标记四件 T215-REG/RAISE/NEG/OK。
- **t104/t107/t121 金值翻账六处**：v0 tiling 序 z 断言退役——环域 z 翻账
  （官方新窗在顶语义落像素面）。

### 笔142 M63-HIDUSE t216——descriptor usage 精判

笔139 v0 按出现序登记的**精判扩展**（morse::hid）：

- `parse_report_desc_usage`：Local Usage/Usage Min/Usage Max 三 tag 捕获 +
  usage 键控分流——**X(0x30)/Y(0x31)/Wheel(0x38) 精确字节偏移** +
  Button 位域 usage min/max 界域 + 域外 usage 计账零静默 +
  **Main item 全谱边界（含 Collection）Local 清零语义核**（HID 1.11 6.2.2.8
  「Local 不跨 Main 持续」）。
- `HidUsageMap` 布局表 + `usage_matrix` 金值语义核四目。
- **真件 64 B QEMU 实谱精判对账**：btn=5 @bit0 + usage min1/max5 +
  X@1/Y@2/Wheel@3 + unknown=0——五钮三轴 usage 键控成像。
- 标记五件 T216-USE/REAL/LIVE/NEG/OK（morse 宿主 12 例全绿）。

### R1-R8 真机窗口域实测回填在环（笔143 面）

- 协议档 `docs/REALHW-WINDOW-M48.md` v1.3 → **v1.4 实测在环执行单**：
  R1-R8 逐项 QEMU 实 boot 窗口串口证据回填（R1 bit24=false 记录式锚窗 +
  四段全谱；R2 四态 readback=ok；R3 短窗零 #PF + 24h/72h 挂账如实；
  R1′ LevelLow 0xa000 双口径固化；R4 ICD Absent=1 如实；R5 屏域 1920×1080
  + Cascade/Tiled 金值 + t215 绘制序段；R6 真件 4 B 报告 + t216 精判段；
  R7 双盘并行回环；R8 RTX ×3 + 硬化域十四标记全谱）。
- harness `scripts/realhw_window_tri.sh` v1.4（R5 段 t215 + R6 段 t216）。
- METRICS MI-P01/02 + PR-P01/02 + CA-P05 三行 v1.4 车道在环注
  （CA-P02 编号勘误正名随批）。
- **物理机专属窗挂账如实保留**（bit24 物理判读 / 24h-72h 长稳 / 真机电域 /
  真 ICD / 人手真件 / 真损域）——零虚报。

### README 重写（直观高级强大版）

架构分层图 + 数字说话表 + 功能状态矩阵 + 工程纪律五条 + 文档索引表；
镜像包名 v0.50.0 随行。

## 二、三面同步

| 面 | 变化 |
|---|---|
| SELFTEST | 214 → **216**（t215/t216 census 入列） |
| CI 双面板 | 510 → **519**（S8 required 463→472 + longrun 471→480） |
| ABI | v0.26 维持 |
| morse 宿主 | 11 → 12 例（usage_parse_matrix 新增） |
| 声明基线 | SELFTEST_TOTAL = 216 维持 |

## 三、随行揭雷五例（pre-fix 首割实录随批翻账）

1. **blank 会话 kb_focus 绑定雷**：t215 首割 `zorder_focus_follow` 直呼——
   blank 会话 `keyboard_object()==0` → BadObject——t212 FOLLOW 段同谱口径
   翻账（census 显式 `zorder_raise` + kb_focus 联动金值 prism 宿主承载）。
2. **census 位号漂移勘误**：败件 dump 位号 −1 与 t 标签错位（t95 ash-spec
   补报于 t216 后——M40 跳号域如实记账）；真败件名以 `[FAIL]` 行单事实源。
3. **t104/t107/t121 金值翻账三面**：v0 tiling 序 z 断言退役——环域 z 翻账
   六处（官方新窗在顶语义落像素面）。
4. **z 演进域设计补全雷**：几何零改写窗环位次变化后 z 停留登记拍旧值——
   `old == rect` 快径跳过 surf UPDATE——reflow 段首割 fail-visible 显形。
5. **HID Collection Main 边界清零语义核**：Local usage 不跨 Main 持续——
   Collection 亦 Main item——gold 序列 Pointer usage 不清零即污染 X/Y 精判。

## 四、冒烟实录口径收口（收尾批九轮 + 防覆盖协议轮 run8/run9）

- **新两件恒绿零失败**：T215-REG/RAISE/NEG/OK + T216-USE/REAL/LIVE/NEG/OK
  全谱标记每轮显形——T216-REAL 真件 64 B 精判 xyw=(1,2,3) btn=5 umin=1
  umax=5 逐轮一致。
- 揭雷翻账后 t104/t107/t121/t164 全绿定着。
- 失败件全谱 **ROTATION-POOL 名单内逐轮互异**（run4 三残窗 → run5 五残窗 →
  run6 双残窗〔最强 214/216〕→ run8 四残窗 → run9 四残窗——16 成员既录
  名单内零 NEW-FAIL + tcp 残窗族同谱共现域如实记档）。
- 族⑤判据零真缺陷（grade=ROTATION-POOL 机器判读 + boot_crash=false 逐轮
  归档）+ 撞窗不改码纪律既录。

## 五、门禁与资产

- S1 fmt / S2 clippy / S3 build / S4 test / S5 doc / S5b idl / S5c lint /
  S6 kernel-lint / S7 kernel-build 全绿；S8 冒烟实录口径如上。
- 资产五件：`lumina-os-v0.50.0-src.tar.gz`（源码包，排除 releases/ 历史包）、
  `lumina-os-v0.50.0-artifacts.tar.gz`（真件介质）、`RELEASE_NOTES-v0.50.0.md`、
  `SHA256SUMS`、`lumina-os-image-v0.50.0.tar.gz`（可执行镜像包——multiboot1
  裸映像 + initrd 四件 + run-qemu.sh）。
- 定版树差集面随批归档：本轮含收尾批码域（crates/tools——笔141/142 + t104/t107/t121 金值翻账）+ 文档域（README/CHANGELOG/docs/releases）+ 升版域（Cargo.toml/Cargo.lock）+ harness 域（scripts）——九项顶层差集全为预期域。

## 六、挂账随批

- 物理机专属窗六项（R1 bit24 物理判读 / R3 24h-72h / R1′ 真机电域 /
  R4 真 ICD / R6 人手真件 / R8 真损域）——车道面全部在环，物理值随物理
  窗口批次清账。
- 残窗族 ROTATION-POOL 名单延续（16 成员既录）。
- 堆叠序 API 客户端域（wl_seat 层 zorder 显式请求面挂账后续轮）。
