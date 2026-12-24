# Lumina OS v0.60.0 发布说明

**M79 双车道批——编辑器 v3（查找替换/选区）+ 文件管理器 v3（递归复制/覆盖谱/多选）**

- 发布日期：2026-12-24
- 前序版本：v0.59.0（tag `v0.59.0`）
- 本轮 tag：`v0.60.0`
- ABI：v0.27 维持（零新号）
- 自检基线：**236/236**（M79 两件入列：t235 `desked-editor-v3` + t236 `fileman-v3`）；CI 双面板 S8 required **571** + longrun **579**（M79 十标记双面入列）
- ISO：`lumina-os-v0.60.0.iso`（14,336 KiB 双固件 BIOS+UEFI x64 + isohybrid USB 形态）sha256 `ab24050c792501129d7895bb2d11ad66a9a3e879e74774c8c86611079f20a2d1`——BIOS 域 boot-test PASS 轮与本件 sha 逐位绑定

## 一、本轮主旨

承用户令的双车道批：**编辑器 v3（查找替换/选区）、文件管理器 v3
（递归复制/覆盖谱/多选）**——桌面工具链从「能查找、能复制」（v0.59.0）
升格「能改写、能整树搬运」：Ctrl+R 查找替换（单发/全量/选区作用
域）、Shift 键族选区（高亮 + 替换域联动）、cp 目录树递归复制 + 覆
盖谱三档（force/skip/keep）、Files 窗多选批复制（Ctrl+点击 +
Ctrl+C/V 跨目录漫游粘贴）。

## 二、车道一：编辑器 v3（M79-DESKED）

- **查找替换域**：**Ctrl+R 进入 replace 域**——底注行双字段编辑器
  （"repl: <模式> with: <替换串>" + 字段光标块）；**Tab 切换字段**；
  **Enter = 单发替换**（find_next 环绕定位 + 行重建切插——段外尾
  保留 + 光标迁替换尾）；**Ctrl+A = 全量替换**——无选区 = 全缓冲 /
  **选区活跃 = 仅选区内**（选区与替换的联动锚）；逐行非重叠左到右 +
  **行容量闸整行跳过**（不落半刀）；Ctrl+F 域内 Ctrl+R 幂等升格
  （模式保留）；
- **选区**：kbd **Shift 哨兵族 0x89..0x8E**（Shift+↑↓←→/Home/End
  六族——E0 扩展键族 Shift 判读）；锚定先行 + 基族移动谱复用；
  **无 Shift 移动/编辑动作 → 选区清除**；**Ctrl+A 全选**；**Esc 三
  层分层**（域退出 → 选区清除 → 关窗）；渲染 = 行覆盖段强调带
  （FLUID_ACCENT α70——跨行/行中段列界谱）；
- **证据行**：`LUMINA-DESKED-REPL op=n n=<k>` /
  `LUMINA-DESKED-REPLALL n=<k> skip=<s>`。

## 三、车道二：文件管理器 v3（M79-FILEMAN）

- **递归复制**：`cp <src> <dst>` 目录源升格——DFS 树复制（子目录
  create + 文件 4 KiB 分块谱 + 既存覆写域 resize 尾收；深度闸 16
  段）；回显 "ok <文件数>f/<字节数>b"；
- **覆盖谱**：`cp <src> <dst> [force|skip|keep]`——**force** 无条
  件覆盖（文件覆写 / 目录并入递归 / 异型拒收）；**skip** 保留目标
  跳过来件；**keep** 保留两者（来件自动改名 `<名>~<k>` 首空位）；
  **缺省 = 目标占用拒收**（M78 谱维持）；LFS1 无 mtime 域——仅更
  旧覆盖档远线记档；
- **多选**：Files 窗 **Ctrl+点击 toggle** + **Ctrl+A 全选** +
  Esc/普通点击/目录迁移清选；**DESKFSCLIP 跨会话持久**（名集 +
  源目录绝对化）；**Ctrl+C 装载 / Ctrl+V 粘贴**——逐名拷入当前目
  录（文件 = cp 谱 / 目录 = 递归树；skip 谱缺省——目标已在保留目
  标）；选中行 accent 盖印渲染；
- **证据行**：`LUMINA-DESKFS-SEL/COPY/PASTE n=<k>`。

## 四、揭雷实录（四枚收口）

1. **"  no match" 长度雷**（M78 潜伏雷——find/replace 双站点
   copy_from_slice 11 谱 vs 字面 10 B；replace 域模式首字符键入即
   panic 冻屏——修 = 10/10 + 全树 38 处字面量切片审计清零）；
2. **REPLALL 证据行 " skip=" 长度雷**（6 B 写 7 谱——全量替换成
   功后证据行拍 panic；修 = 6/6）；
3. t235 光标末域谱错（测试侧——Shift+→↓ 缓冲尾零移动正谱被断言
   为扩展；修 = 光标复位后断言）；
4. m79 e2e mkdir 分层谱错（测试侧——无 -p 语义父缺位 → 编辑器装
   载失败键入串位级联；修 = 分层 mkdir）。

随行收口：**SELFTEST_EXPECTED 230/230→236/236**（M77/M78 漏改潜
伏偏差——M61 同谱暗账翻账续集）。

## 五、实测与判据

- 宿主门禁 check 七段 **7/7 PASS**（S1-S5c；crystal 113 例维持）；
- S8 冒烟 7 轮：r1/r2 S6 首割揭雷（编译/clippy 12 处收口）→ r3
  测试侧谱错收口 → **r4-r7 ROTATION-POOL 零 NEW-FAIL**（3/3/4/6
  员逐轮互异全既录；T235-OK/T236-OK 双绿四轮稳定）；
- **ISO boot-test 双域 PASS**：BIOS 148694ms + EFI 183200ms
  （BOOTPERF + BEAT×2 + census 233/236 三员全既录 + T235/T236 全
  绿 + DESKFS-PASTE 证据行——交付件 sha 逐位绑定）；
- **m79 双车道 e2e PASS（12 判据）**：QEMU 键鼠交互全链——替换
  链（REPLALL + SAVE w=8 + cat 读回 xx/bx/cx 墨迹）+ 树复制三档
  （CP×3）+ Files 窗多选（SEL×2 + 选中带墨迹 + COPY/PASTE 跨目录
  漫游 + 递归树 y-data 逐位读回）。

## 六、判读锚点（实机域）

- 编辑器：Ctrl+R 双字段行 + Tab 切换 + Enter 单发 + Ctrl+A 全量
  （选区高亮联动）；Shift+方向键选区带；
- 控制台：`cp <目录> <目标>`（树回显 "ok Nf/Nb"）+ force/skip/
  keep 三档；
- Files 窗：Ctrl+点击多选中行 accent 带 + Ctrl+C/V 粘贴回显
  "paste ok Nf/Nb"。

## 七、挂账（下一批候选）

编辑器 v4（字符级剪贴板/行号栏/撤销栈）+ 文件管理器 v4（Shift+
点击范围选/mv 覆盖谱/拖放）+ cp/mv 增量搬移 + 承前挂账不变。
