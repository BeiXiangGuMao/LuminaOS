# Lumina OS v0.56.0 发布说明

**M75 三车道批——桌面交互控制台（Terminal 交互化：键盘域/行编辑器/八命令面）+ face 渲染热路径行段化（拖拽/恢复域提速，零视觉变更）+ 焦点铬语/收钮悬停态**

- 发布日期：2026-12-22
- 前序版本：v0.55.0（tag `v0.55.0` + m74fix 增补对件）
- 本轮 tag：`v0.56.0`
- ABI：v0.27 维持（零新号）
- 自检基线：**227/227**（M75 两件入列：t226 `deskcon-console` + t227 `face-restore-segments`）；CI 双面板 S8 required **526** + longrun **534**（M75 九标记双面入列）
- ISO：`lumina-os-v0.56.0.iso`（14,336 KiB 双固件 BIOS+UEFI x64 + isohybrid USB 形态）sha256 `8482b61a019c013c77b7eb7aec63b908253ba6ebec829d85fc45cc41c0f4dd1f`——BIOS 域最终绿轮与本件 sha 逐位绑定

## 一、本轮主旨（承用户令「继续完善系统功能和性能以及美化」）

三车道并进——**功能**（桌面从「只读仪表盘」升格「可交互电脑」：Terminal
交互化控制台）+ **性能**（渲染热路径行段化——拖拽/恢复域零视觉变更提速
+ Terminal 静息门控）+ **美化**（焦点铬语 + 收钮悬停暖红态 + 控制台动态
取色提示符）。

## 二、车道一：桌面交互控制台（M75-DESKCON——Terminal 交互化）

桌面键盘域全链接入 face——**在桌面 Terminal 窗里真的能打字、真的能敲
命令**：

- **会话态**：24 行输出回滚环（FIFO 覆写）+ 72 B 行编辑器（可打印追加 /
  `Backspace` 退格 / `Enter` 提交 / 满行容量闸拒收）+ 2Hz 闪烁光标块 +
  seq 内容序号（重绘门控单事实源）；
- **键泵车道**：PS/2 键环排空（set-1 翻译后 ASCII 控制面；桌面域无
  ring3 shell 消费者——控制台为唯一消费面）；Terminal 开窗 ∧ 顶置 =
  焦点域入编辑器（echo 延迟 ≤10ms 子拍域）；非聚焦域排空丢弃防开窗
  洪灌；
- **八命令面**（内核态真数据源，System/Network 窗同源）：`help`（命令
  清单）/ `ver`（版本）/ `uptime` / `mem` / `boot` / `net`（e1k 链路/tx/rx
  真数据）/ `klog`（尾行入控制台）/ `clear` + `echo`；未知命令 → 用法行
  fail-visible；
- **渲染谱**：提示符 = 动态取色主强调（壁纸派生——流曜表 2-3 谱系）+
  回显行亮谱 / 输出行暗谱双色谱；
- **串口证据行**：`LUMINA-DESKCON-READY` + 逐命令 `LUMINA-DESKCON
  <cmd> n=<序>`（e2e 判读锚）。

**e2e 实测（QEMU send-key 真键盘注入）**：Dock 点击开 Terminal →
欢迎横幅墨迹 428px + 提示符墨迹 269px + 焦点标题亮谱 291px → 注入
`help` → **回显 + 输出双行墨迹 diff 1567px + 串口 `LUMINA-DESKCON help
n=1`** → `ver` 复证 n=2——19 判据全绿。

## 三、车道二：渲染热路径行段化（M75-PERF——零视觉变更提速）

`desktop_bg_restore`（拖拽 25Hz / 关窗 / 恢复热路径）行内绘制从「逐像素
带跨度检查」升格「段级批量」：

- **行段规划纯核** `fluid_row_segments`：带覆盖段表 → 边界点收集/排序/
  去重 → 互异覆盖段表（段数 ≤ 7；每段覆盖位图——重叠带级联承载）；
- **段级批量绘制**：纯壁纸段整段单色写 / 带覆盖段段内混合——拖拽路径
  576×410 恢复域从 **~23.6 万次跨度判定收敛到 ~240 行 × ≤7 段批量写**；
- **Terminal 静息门控**：seq 未变 ∧ 非聚焦 = 零重绘（旧谱每 250ms 无条件
  整面重绘退役）；
- **等价性数学证据**（t227）：段谱与逐像素参考谱全区间逐点对账——
  覆盖/半覆盖/负 bx/全外四谱恒等 + 六段位图金值 + 退化域（单点区间零
  段/空带表单段）——**零视觉变更的证明域**（vmware 全采样像素验证 +
  m73/m74 回归 e2e 全绿随证）。

## 四、车道三：焦点铬语 + 收钮悬停态（M75-STREAM）

- **焦点铬语**：顶置窗标题亮谱 `FLUID_TEXT` / 非顶置暗谱
  `FLUID_TEXT_DIM`——焦点归属可视直读；
- **收钮悬停态**：光标命中 close 钮 → 暖红谱 `FLUID_CLOSE_HOVER` α110
  盖印 + glyph 亮谱升档（破坏性动作可视预警）；进入/离开单次重绘，
  静止域零成本；e2e 实测悬停盖印 577px + 移离恢复 577px + 窗保持开。

## 五、台账与测试

- SELFTEST **225→227**（t226 `deskcon-console` 四段 + t227
  `face-restore-segments` 三段）+ CI 双面板 S8 required **517→526** +
  longrun **525→534**（九标记双面入列）；
- 宿主门禁 check 七段 **7/7 PASS**；S8 冒烟 t226/t227 全绿零 NEW-FAIL
  （轮转谱如实记档）；ISO boot-test **BIOS 域 PASS×3**
  （BOOTPERF 139375/150912/149535ms + BEAT×2）+ **EFI 域 PASS**
  （216728ms）；m73 窗口交互回归（五槽几何升谱）+ m74 USB 指针回归
  （tooltip 113px 精确复现）+ vmware 像素（非黑 100.0%）+ 温复位
  （beats=21）全绿。

## 六、使用指引

- VMware/实机：引导 ISO（缺省 Fast Desktop 入口）→ 鼠标点击 Dock 槽 0
  （`>_` 图标）开 Terminal → **键盘直接敲命令**（`help` 起步）；收钮
  悬停呈暖红 = 破坏性预警；非顶置窗标题暗谱 = 焦点归属直读；
- QEMU 判官域：`scripts/m75_deskcon_verify.py`（send-key 真键盘注入
  e2e）。

## 七、资产清单

| 资产 | 说明 |
|---|---|
| `lumina-os-v0.56.0.iso` | 14,336 KiB 双固件（BIOS+UEFI x64 + isohybrid USB）sha256 `8482b61a…dd1f` |
| `lumina-os-v0.56.0.iso.sha256` | 裸文件名清单 |
| `src.tar.gz` / `artifacts.tar.gz` | tag 干净快照 + 门禁/冒烟日志包 |
| `RELEASE_NOTES-v0.56.0.md` | 本说明 |
| `SHA256SUMS` | 四件口径（NOTES/镜像包/ISO） |

## 八、挂账

实机域复核（键盘敲入/悬停态/焦点谱判读锚点就位）+ S8 严格绿轮 227/227
域（沙盒负载窗轮转谱如实记档）+ EFI 域绿轮 + 控制台纵深（命令历史/
补全/参数谱）+ 承前挂账不变。
