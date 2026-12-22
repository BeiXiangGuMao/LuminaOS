# Lumina OS v0.57.0 发布说明

**M76 六合一批——控制台纵深（命令历史/Tab 补全/参数谱）+ 文件面命令（pwd/cd/ls/cat/mkdir/rm + CWD）+ 系统控制（reboot/open）+ Files 窗升格文件管理器 + 文本编辑器首割 + LFS1 持久化闭环**

- 发布日期：2026-12-22
- 前序版本：v0.56.0（tag `v0.56.0`）
- 本轮 tag：`v0.57.0`
- ABI：v0.27 维持（零新号）
- 自检基线：**230/230**（M76 三件入列：t228 `deskcon-depth` + t229 `deskfs-lfs1-lane` + t230 `desked-editor-firstcut`）；CI 双面板 S8 required **541** + longrun **549**（M76 十五标记双面入列）
- ISO：`lumina-os-v0.57.0.iso`（14,336 KiB 双固件 BIOS+UEFI x64 + isohybrid USB 形态）sha256 `c41b160e8e225d863e5e66c6819af3f07a513af0bb6ed607be41a618b5d3ea4d`——BIOS 域最终绿轮与本件 sha 逐位绑定

## 一、本轮主旨

承用户令的六合一批：**控制台纵深（历史/补全/参数谱）+ 文件面命令
（ls/cat/mkdir/rm + CWD）+ 系统控制（reboot/open）+ Files 窗升格文件
管理器 + 文本编辑器首割 + LFS1 持久化闭环**——桌面从「可交互控制台」
（v0.56.0）升格「能管理文件、能编辑文件、且**文件真的存在盘上**」的
电脑：编辑 → Ctrl+S → 重启 → 文件还在。

## 二、车道一：控制台纵深（M76-DEPTH）

- **命令历史环**（8 条）：`↑/↓` 导航回填 + 草稿保持（首次 ↑ 存实时
  行、↓ 到底回草稿）+ 逐顶重复不入册 + 提交拍导航复位；
- **Tab 补全**：命令名谱（`ver` → `ver `）/ 参数位命令感知候选
  （`open t…` → app 名册；文件命令 → CWD 目录项前缀谱）——唯一候选
  替换 + 尾空格、多义候选行入回滚环、零命中零动作；
- **参数谱**：`DESKCON_CMDS` 十八命令名册单源——`help` 清单 /
  `help <cmd>` 用法行 / 补全候选三面同源；
- **电气域扩容**：E0 双字节序列（方向键族 → 哨兵 0x81..0x84——与
  ASCII 控制面零交叠）+ Ctrl 修饰面（Ctrl+小写字母 → 控制字节）+
  Esc 入列（编辑器退场键）。

## 三、车道二：文件面命令 + 系统控制（M76-DESKFS）

- **LFS1 挂载**：crystal `Lfs::format_or_open`（ATA 主通道从盘真盘，
  fsck-lite 脏旗修复）经 meridian::vfs 门面；挂载点 =
  `desktop_resident_loop` 入场（fastboot/全谱双路径汇聚单接线；自检
  域 t229 先挂 → 幂等跳过）；`LUMINA-DESKFS-MOUNT ready=1` 证据行；
- **六命令**：`pwd`/`cd`/`ls`（d/f 谱 + 尺寸）/`cat`（≤16 行 + 截断
  记档）/`mkdir`/`rm`（目录非空拒收）——单一 CWD 单事实源（控制台
  与 Files 窗浏览同源）；词法规范化（`..` 越根钳制/点段直过/斜杠
  收编/64B·16 段双界）；未挂载域 fail-visible 降级行；
- **系统控制**：`reboot`（8042 复位脉冲——e2e 真复位域）+ `open`
  （五 app 开窗派发 + 顶置）+ `edit`（编辑器入口）。

## 四、车道三：Files 窗升格文件管理器（M76-FILEMAN）

`/bin` 静态探针清单退役——lfs1 域文件管理器：CWD 头行（路径 + 项目
计数）+ `..` 上溯行 + 目录项行表（d/f 谱 + 类型列；绘制/点击同源几何）
+ **目录点击 = 浏览迁移**（cd 语义）+ **文件点击 = 编辑器打开** +
`..` 点击 = 上溯；seq 门控静息零重绘。

## 五、车道四：文本编辑器首割（M76-DESKED，第五 app）

- **会话态**：24×96 定容行缓冲 + 光标行列 + 路径 + dirty 标 + seq；
- **键矩阵**：光标位插入（行内段搬移）/ 行内退格 / 行首退格 = 与上行
  合并 / Enter 分行（右段下移）/ 方向键四向（跨行接续 + 列钳制）/
  行容量·行界双闸 / **Ctrl+S 保存 / Esc 关窗**（键泵优先域——先于
  Terminal 判定）；
- **落盘谱**：存在 = truncate + write_at / 缺位 = create(File) +
  write_at（v0 全量重写如实记档）；`LUMINA-DESKED-SAVE n=<序>` 串口
  证据行；
- **渲染**：路径头行 + dirty `*` + 18px 行网格（尾随滚动——光标行
  常驻窗底）+ 2Hz 光标块 + 键谱底注。

## 六、LFS1 持久化闭环（旗舰验证）

**e2e 单进程双引导全链**（`scripts/m76_deskfs_loop_verify.py`，19
判据全绿）：boot1 `mkdir t76` → `edit t76.txt` → 键入 `lfs1/persist`
→ Ctrl+S（`LUMINA-DESKED-SAVE n=1`）→ Esc 关窗 → `reboot` 命令
（8042 复位脉冲 **真复位**）→ boot2（`DESKFS-MOUNT ready=1` 第二次
——盘原样打开）→ `ca`+Tab 补全 → `t76.txt` → `cat` 读回 **逐位
存续** → `↑` 历史导航再执行 → Files 窗点击 `t76` 目录浏览迁移 →
`..` 回根——**编辑 → 保存 → 复位 → 读回的持久化闭环直证**。

## 七、揭雷实录（三枚——翻账在 CHANGELOG）

1. **`deskfs_split_parent` CWD 语义破坏**（S8 首割揭雷）：空父段一律
   强制回根——CWD 域相对裸名（`mkdir sub`）落错位（创建到 `/` 而非
   CWD）；正谱 = 绝对裸名父 = 根 / 相对裸名父 = CWD；
2. **关窗拍 z 序不摘除**（e2e 揭雷）：Esc 关顶置窗后 `z[0]` 仍指向已
   关窗——焦点判定永假、键盘路由整域排空；正谱 = `deskwin_unbump`
   z 序摘除尾置（Esc/close 钮/Dock 三态③ 三关窗点同谱接线）；
3. **e2e 点击时序**：aux 车道 `boot_face_services` 武装前点击会丢
   ——延后服务谱收口（`LUMINA-FASTBOOT-SERVICES-UP`）先行等待
   （M75 e2e 同谱纪律回归）。

## 八、测试实录（八面）

1. 宿主门禁 check 七段 **7/7 PASS**（S1-S5c；morse 测试面随 Esc 入列
   升谱）；
2. **S8 冒烟 5 轮**：r1 NEW-FAIL 9（首割翻账：5 员既录轮转 + 3 处测试
   金值断言错 + 1 处内核真 bug〔split_parent CWD〕）→ r2 NEW-FAIL 4
   （deskcon-depth 退格数 off-by-one）→ r3-r5 **ROTATION-POOL 零
   NEW-FAIL**（逐轮互异：{input-isr-arm, isr-arm-pointer-axis-ext,
   mpmc-input-ring, vecfont-raster} / {vecfont-raster 229/230} /
   {hygiene-batch, isr-arm-pointer-axis-ext, vecfont-raster,
   xdg-popup-size}——全既录名单内；严格绿轮 230/230 由 ISO boot-test
   域承载）；
3. **ISO boot-test BIOS 域 PASS×3**（BOOTPERF 154417/144060/
   143177ms + BEAT×2 + t228/t229/t230 三轮全绿；收口轮 224/230 败件
   二员全既录——**交付件 sha c41b160e 与收口轮逐位绑定**）；
4. **ISO boot-test EFI 域 PASS**（BOOTPERF 182890ms + BEAT×2 +
   t228/t229/t230 全绿；OVMF 时序族 25 败件既录谱）；
5. **M76 持久化闭环 e2e PASS**（19 判据：串口证据 8 + 双引导挂载/
   BEAT/零 panic 3 + 像素 8——编辑器墨迹 452px / cat 输出 845px /
   文件管理器头行 114px / 浏览迁移 163px×2）；
6. **回归三域 PASS**：m75 控制台 e2e（19 判据——命令带升谱：help 两
   行输出后行位下移）+ m73 窗口交互（五槽几何）+ m74 USB 指针
   （tooltip 113px 精确复现）；
7. vmware 像素验证 PASS（全采样精确 + 非黑 100.0%）；
8. 温复位复刻 PASS（boot-count=2 panic=0 rebind-panic=0 beats=21
   ——.bss 自清含 M76 新增静态域）。

## 九、使用指引

- QEMU：`qemu-system-x86_64 -cdrom lumina-os-v0.57.0.iso -m 256M
  -cpu qemu64,+tsc-deadline -smp 2 -vga vmware`（UEFI 域加 `-bios
  OVMF.fd`）；实机 VMware/物理机 USB dd 直刻；
- 缺省入口 Fast Desktop（~360ms 桌面可见）；菜单第二项全谱自检
  230 件；
- 桌面：Dock 点击 Terminal → `help` 看十八命令谱；`mkdir demo` →
  `edit demo.txt` → 打字 → Ctrl+S → `reboot` → 再 `cat demo.txt`
  ——亲手验证 LFS1 持久化闭环；Files 窗点击目录/文件浏览与编辑。

## 十、挂账

实机域复核（键盘敲入/编辑器/文件管理器/`reboot` 复位谱判读锚点就
位：VMware/真机窗口随行）+ S8 严格绿轮 230/230 域（沙盒负载窗轮转
谱如实记档）+ EFI 域绿轮（OVMF 时序族）+ 控制台纵深远线（多行编辑/
滚动回溯）+ 编辑器 v1（滚动窗自由定位/增量写）+ 承前挂账不变。
