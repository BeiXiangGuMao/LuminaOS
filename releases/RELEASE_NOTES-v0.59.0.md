# Lumina OS v0.59.0 发布说明

**M78 双车道批——编辑器 v2（查找/剪贴板）+ 文件管理器 v2（新建/复制/移动）**

- 发布日期：2026-12-23
- 前序版本：v0.58.0（tag `v0.58.0`）
- 本轮 tag：`v0.59.0`
- ABI：v0.27 维持（零新号）
- 自检基线：**234/234**（M78 两件入列：t233 `desked-editor-v2` + t234 `fileman-v2`）；CI 双面板 S8 required **561** + longrun **569**（M78 十标记双面入列）
- ISO：`lumina-os-v0.59.0.iso`（14,336 KiB 双固件 BIOS+UEFI x64 + isohybrid USB 形态）sha256 `fee1fc648c81993f0cd37f419744c7ff78856fa3b9fa12dbfbb7f6e0d78aee4d`——BIOS 域 boot-test PASS 轮与本件 sha 逐位绑定

## 一、本轮主旨

承用户令的双车道批：**编辑器 v2（查找/剪贴板）、文件管理器 v2（新建/
复制/移动）**——桌面工具链从「能编辑、能管理」（v0.58.0）升格「像真
编辑器、像真文件管理器」：Ctrl+F 查找（步进/环绕/高亮）、Ctrl+C/X/V
行级剪贴板（跨会话持久）、touch 新建（命令 + 右键空白行编辑）、cp 分
块复制、mv 移动（同父零复制快径 + 跨父搬移）。

## 二、车道一：编辑器 v2（M78-DESKED）

- **查找域**：Ctrl+F 进入——底注行升格查找行编辑器（"find: " 前缀 +
  模式 + 光标 + 匹配面）；**Enter 步进**（光标后顺向扫描 + **尾回绕**
  + 光标迁移 + 视口跟随 + 匹配登记）；模式编辑即匹配失效；**环绕完
  整性**（起点行尾段 + 回绕全段双扫——r1 揭雷收口）；Esc 退 find
  （非关窗——键域分层）；
- **行级剪贴板**：Ctrl+C 复制当前行 / Ctrl+X 剪切（复制 + 删行——单
  行域清行白板保护）/ Ctrl+V 粘贴新行（光标行下方 + 光标迁移行首）；
  **DESKCLIP 独立静态域——跨会话持久**（关窗/换文件保留）；行界满
  拒收 + 空剪贴板零动作；
- **渲染 v2**：匹配段强调高亮（FLUID_ACCENT）+ "no match"/"[^]" 匹
  配面 + find 光标块；
- **证据行**：`LUMINA-DESKED-FIND` / `LUMINA-DESKED-CLIP op=c|x|v`。

## 三、车道二：文件管理器 v2（M78-FILEMAN）

- **新建**：`touch <file>` 命令 + Files 窗**右键空白区**行编辑
  （`<new> ` 前缀编辑行——Enter 创建 / Esc·左键取消）双入口；
- **复制**：`cp <src> <dst>`——文件性闸 + dst 缺位创建 + **4 KiB 分
  块全量复制**（EOF 收口，大文件承载）；
- **移动**：`mv <src> <dst>`——**同父 = Lfs::rename 快径**（ino 复用
  零复制）/ **跨父 = 分块复制 + 源摘除**（全量搬移）；
- **名册 19→22**（+touch/cp/mv——help/用法/补全三面同源）；
- **证据行**：`LUMINA-DESKFS-TOUCH/CP/MV n=k`（ISO boot-test 直读：
  TOUCH×3 / CP×1 / MV×2）。

## 四、揭雷收口（本批双雷——均自检直击）

1. **new 提交 panic**：`deskfile_ren_commit` 成功回显 copy_from_slice
   长度错（3/2）——t234-GUI 真车道直击内核 panic，随批修复；
2. **find_next 环绕不完整**：旧谱每行单扫——起点行前半段永不可达
   （光标后同行前置匹配找不到）——nrows+1 拍双扫收口（t233-FIND
   narrow 段直击）。

## 五、测试与判据

- check 七段 7/7（crystal 113 例维持——本批 crystal 域零接触）；
- S8 冒烟 5 轮：r1 首割（双内核雷 + 2 测试侧 + 6 轮转）→ 修正 →
  **r5 T233-OK/T234-OK 双绿 + 零 NEW-FAIL**（6 败员全既录轮转池——
  严格绿轮由 ISO 域承载，M77 同谱纪律）；
- ISO boot-test **BIOS PASS×2**（BOOTPERF 258033/211042ms + 228/234
  败件六员全既录 + T233/T234 全绿 + 证据行链直读）+ **EFI PASS**
  （T233/T234 全绿 + OVMF 时序族既录）；
- 沙盒工程域：venv-PATH 触发 rustc 探针 SIGKILL 怪癖——根因定位 +
  净 PATH 绕过记档（M68 谱系续集）。

## 六、挂账

实机域复核（Ctrl+F/剪贴板/touch/cp/mv/右键新建判读锚点就位）+ 编辑
器 v3（查找替换/选区/字符级剪贴板）+ 文件管理器 v3（目录递归复制/
覆盖谱/多选）+ cp/mv 增量搬移 + S8 严格绿轮域 + 承前挂账不变。
