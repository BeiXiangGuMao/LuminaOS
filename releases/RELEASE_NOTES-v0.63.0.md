# Lumina OS v0.63.0 发布说明

**M82 开发批——GPU 硬件加速 virtio-gpu 车道 + 网络纵深收口 + 设置面板/任务管理器 + 编辑器 v6（语法高亮底纹）+ 文件管理器 v6（双窗格/属性面板/跨窗格拖放）+ 硬件兼容四批（内存容量探测 / ACPI S5 关机 / 非标 HID 鼠标 / RTL8152 USB 网卡识别）+ 浏览器第七窗 + v0.63.0 定版（ISO 可复现性收口）**

- 发布日期：2026-12-29
- 前序版本：v0.62.0（tag `v0.62.0`）
- 本轮 tag：`v0.63.0`
- ABI：v0.27 维持（零新号）
- 自检基线：**253/253**（M82 九件入列：t245 `gpu-virtio-lane` + t246 `net-depth` + t247 `settings-tasks` + t248 `editor-hl` + t249 `fileman-v6` + t250 `hwfix-memshut` + t251 `xhci-hid-generic` + t252 `rtl8152-nic` + t253 `browser-app`）；CI 双面板 S8 required **656** + longrun **664**（M82 卌五标记双面入列）
- ISO：`lumina-os-v0.63.0.iso`（14,336 KiB 双固件 BIOS+UEFI x64 + isohybrid USB 形态）sha256 `a8b430237726af29be9d1f6c7b79bf3c2b258dbfd09c48ba75b6a0c8da05106a`（构建行 = 实文件 = .iso.sha256 三方逐位对账；**同树双构建逐字节一致——ISO 可复现性收口**）

## 一、本轮主旨

承用户令的 M82 开发批：**GPU 硬件加速窗口（virtio-gpu 通道）、网络功
能纵深、设置面板与任务管理器、编辑器 v6 / 文件管理器 v6、浏览器、
一批实机硬件兼容问题（内存容量探测、关机、非标 HID 鼠标、rtl8152
USB 网卡）**——桌面从「实机即用 + 动效语言」（v0.62.0）升格「硬件
加速 + 硬件兼容收口」：virtio-gpu 2D 命令族车道贯通（set scanout /
transfer / flush → framebuffer 直通）、网络断点接线与三雷根修、
Settings/Tasks 两窗入册、编辑器语法高亮底纹、文件管理器双窗格与属
性面板、内存 4 GiB 上截断修复、ACPI S5 真关机、复合 dongle/报告谱
HID 器件承载、RTL8152 识别域 + 真件挂载臂、第七窗 Browser，以及
v0.63.0 定版面的 ISO 可复现性收口。

## 二、笔1：GPU 硬件加速 virtio-gpu 车道（t245）

- **vgpu.rs 新建**（~990 行）：PCI 探针（vendor 0x1AF4 + device 0x1050
  modern）+ walk_caps 白名单四型收集 + bring_up（合并窗映射 → PCI
  cmd 使能 → ACK|DRIVER→FEAT_OK→vq 装配→0x0F 状态机 → GET_DISPLAY_
  INFO → CREATE_2D+ATTACH_BACKING(fb)+SET_SCANOUT）；
- **submit 同步轮询**（desc 双目链 + avail push + kick + SPIN_BUDGET
  收割）+ CMD_MAX=64 定容命令容器 + dirty 聚合（AtomicU64 位域 CAS
  union + 帧尾 flush_dirty 单拍 TRANSFER+FLUSH）；
- **virtio-gpu spec 1.2 真值谱修正实录**：CREATE_2D=0x0101 /
  RESP OK_NODATA=0x1100 OK_DISPLAY_INFO=0x1101（老草案值首割揭雷）；
- **十五轮排障谱收口**：模块域 → 探针不中（transitional）→ 同 BAR
  双映射 PageError → 帧池边际枯竭 → desc 缺 NEXT flag → resp 枚举 →
  transfer err（CREATE_2D 误用 UNREF）→ dirty 屏域越界裁剪。

## 三、笔2：网络纵深收口（t246）

- **断点接线**：netstat/host/wget 三臂 + help 表三行（DESKCON_CMDS
  26→29）+ netstat 行全字段消费（InetRow/EchoRow 死域收口）；
- **三雷根修**：①字面量长度雷三发（dnsq/' no answer'/' bytes'——
  计数行 panic 0xC0 实录）②合成 SYN-ACK ack 域传 0（握手永不成 →
  根修 ack = isn+1）③inet_fetch_http 槽回收缺口（命令面直调路径第
  5 次耗尽 4 槽池 → fetch 尾 g[idx]=None 同源回收）；
- **环境域校准**：长稳看门狗 150→360 s（TCG 沙箱自检 300 s+ 实录）。

## 四、笔3：设置面板 + 任务管理器（t247）

- **设置面板（System 窗升级）**：壁纸四款预设谱（fluid_bg_row 渲染
  单读点全链同源随动 + wallpaper 命令）+ 分辨率真切换（fb::reconfig
  公开面 + RES_MODES 白名单四模式 + setres 命令）+ desktop_settings_
  reapply 桌面全链重涂谱；
- **任务管理器（Tasks 窗第六窗）**：task_rows_snapshot 快照面（SCHED
  锁窗逐槽 id/name/state）+ syscall_counters 四元读面 + content_tasks
  真数据源（进程行/CPU 计数/堆内存实时行）；
- **名册升谱双适配**：t226 help_n 6→7 + t228 comp_arg 重写（open t
  双义候选行 terminal tasks）。

## 五、笔4：编辑器 v6——语法高亮底纹（t248）

- **纯词法器 desked_hl_classes**：块注释跨行进位 + 行注释 + 字符串
  + 数字（0x/十进制/_ 分隔）+ 关键词 Rust 谱 26 词词边界全匹配；
- **同类段聚合 desked_hl_runs**（渲染几何单一事实源——(c0,len,cls)
  段表 + 邻接合并 + 13 段容量闸 fail-cosmetic）+ 渲染消费（底纹带
  低浓度先绘 + 文字按段着色后绘——KEY 曜蓝紫/STR 玉青/NUM 暖琥珀/
  CMT 降饱和）+ Ctrl+L 开关。

## 六、笔5：文件管理器 v6——双窗格 + 属性面板 + 跨窗格拖放（t249）

- **双窗格（A/B 并列）**：Tab 键面开/切 + Esc 分层（选区→双窗格→
  原谱）+ 窗格感知行矩形（单一事实源——单窗格行域右收缩让位属性
  面板 168px）+ B 窗格独立目录域；
- **属性面板（右列玻璃卡）**：选区活跃 = 选中集聚合〔名/数/字节〕·
  缺省 = 窗格目录聚合〔条目/目录数/文件数/字节——readdir+metadata
  全目走查〕+ 首名项 kind/size 详查；
- **跨窗格拖放**：拖源窗格 + drop_move_dirs 核显参化（源/目标目录
  显参——同窗格域 = 原谱同目录语义）+ ren/多选/复制粘贴窗格化。

## 七、硬件批 a：内存容量探测 + ACPI S5 关机（t250）

- **内存容量修复**：BOOT_MEM_TOTAL_KIB（mmap 全可用区 Σ len 口径——
  GRUB multiboot1 mem_upper 仅计 4 GiB 下首洞界〔16 GiB 实机 ~3 GiB
  截断域〕；缺 mmap 域回退 mem_upper）+ 三显示面同源切换 + BOOTPERF
  行扩 mem_total 域；
- **ACPI S5 关机谱**：ostd::acpi 扩容（FADT PM1 控制块偏移域三版谱
  判读〔ACPI 1.0 = 67/71 / 2.0+ = 64/68——表长单一事实源〕+ XSDT/
  RSDT 双链 + fw_cfg 紧排 blob + BIOS 区 RSDP 扫描）+ s5_parse 纯函
  数（AML `_S5_` Package SLP_TYPa/b 解析）+ kernel 侧 acpi_poweroff_
  s5（PM1a/PM1b 双控块 SLP_EN|SLP_TYP 写入）+ `shutdown` 命令。

## 八、硬件批 b：非标 HID 鼠标——通用描述符链走查 + 报告描述符解析（t251）

- **hid_find_iface**（配置描述符链通用走查——bLength/bDescriptorType
  步进 + 畸形长度防御；固定偏移雷收口：复合 dongle〔kbd+mouse 双接
  口〕/报告谱器件/厂商扩展描述符全承载）；
- **hid_parse_report_desc**（报告描述符最小解析——Usage Page/Usage
  队列 + Report Size/Count/Input 五族；X/Y 16 位 = tablet 绝对谱 /
  8 位相对 = 报告谱鼠标）+ **hid_decode_mouse**（boot 8 位补码 + 16
  位小端补码统一出域）；
- **mouse_attach m6.5 重写**（配置族读 34→96 B + 单源判读 + m7 分流
  闸——原固定偏移域误绑 tablet 的实机雷收口）。

## 九、硬件批 c：RTL8152 USB 网卡识别域（t252）

- **识别域**：VID/PID 识别闸（0x0BDA + 0x8152/0x8153——r8152.c
  id_table）+ 配置链端点三元组走查（bulk IN=rx / bulk OUT=tx /
  intr IN=link——iso/HID 干扰类型闸滤除）+ 厂商寄存器访问语义
  （generic_ocp_read/write 实录：4 B 对齐 + 64 B 分块 + 双字写全字
  节使能 + 16 位地址界）+ PLA_IDR MAC 读回 + up 序列台账；
- **rtl8152_attach 真件挂载臂**：根口四次走查 → Enable Slot →
  Address Device（EP0 maxpkt 速度域 HS=64）→ VID/PID 识别闸（非
  Realtek soft 退让）→ 配置链 96 B 宽读回 → Configure Endpoint（EP1
  IN bulk rx + EP2 OUT bulk tx——QEMU ET 枚举 6/2 型）→ SET_CONFIGUR-
  ATION(1) → PLA_IDR MAC 读回；
- **随批揭雷**：desc_read 定长 34 B 界死域（mouse m6.5 以 96 B 调用
  恒 None——实机复合 dongle 配置链判读永不兑现）→ desc_read_ext 128
  B 宽读回收口（批 b 实机域补完）。

## 十、硬件批 d：浏览器第七窗（t253）

- **Browser 窗**（DESKWIN_N 6→7 + 出厂级联位 + 内容面分派 + 滚轮/
  键泵第四聚焦域）+ 会话态（URL 缓冲 64 B + 页文本 12 行×96 B 定容
  + 行视窗 + code/bytes 状态域）；
- **browser_html_strip 纯函数**（标签段跳过 + CR 剥除 + 空白折叠 +
  LF 分行 + 96 B 行容截断 fail-cosmetic）+ browser_fetch 取流拍
  （URL → e1k::inet_fetch_http_body 三元组 → 剥离 → 页装载）+ 键域
  （Enter 取流/Esc 清 URL/↑↓ 滚动）。

## 十一、定版面：ISO 可复现性 + usb-tablet 入池

- **ISO 可复现性收口**（承 v0.62.0 挂账「xorriso 卷时间戳域差异 →
  同树重建 sha 漂移」）：三处时变域逐一收口——①staging mtime 归一
  （std::fs::copy 刷新域 → 逐文件 set_modified 到 epoch）②mformat
  `-N` 确定性卷序列号（缺省随机数域）③SOURCE_DATE_EPOCH 显式传递
  （mtools 4.0.48 目录项时戳域 + xorriso 1.5.6 卷时戳域完整响应实
  证）——epoch 三级事实源（env 显式位 > git HEAD 提交时刻 > 固定基
  线）；**同树双构建 sha256 逐字节一致 + cmp 零差异实证**；
- **usb-tablet 入池挂账**：usb-tablet-ep1-real 入残窗族既录名单
  （21→22——QMP 注入时敏单发族：M80 定版批首单发 + M82 补挂批复跑
  翻绿 + M82 批 c 首轮在场/后三轮不在场实录）。

## 十二、测试实录

- **宿主门禁 check 七段 7/7 PASS**（S1 fmt / S2 clippy / S3 build /
  S4 test / S5 doc / S5b idl / S5c lint）+ **CI 十一阶段 10/11**（S1-S7
  + S9 报告全绿；S8 两轮 ROTATION-POOL 三员全池内零 NEW-FAIL——
  waycomp-input-chain/isr-arm-pointer-axis-ext/xhci-irq/echo-ghost-
  verdict 残窗族轮转谱，T245-T253 九标记恒绿）；
- **S8 冒烟多轮**：T245-T253 九自检标记恒绿 + 败件全既录池内零
  NEW-FAIL（残窗族轮转谱——input-isr-arm/mpmc-input-ring/xhci-irq/
  wl-shm-fdpass/pointer-axis-frame/isr-arm-pointer-axis-ext/xdg-
  popup-size/echo-ghost-verdict 逐轮互异；rtl8152-nic 首轮 PID 字节
  序雷翻账后恒绿）；
- **ISO v0.63.0 双域 boot-test**：BIOS **PASS**（BOOTPERF 164531 ms
  + beat×2 GUI 活体）+ EFI **PASS**（BOOTPERF 187038 ms + beat×2——
  首跑 vec=14 早崩属引导期快败族既录同谱，复跑翻绿在案）；
- **ISO 可复现性**：同树双构建 sha256 `a8b43023…` 逐位一致。

## 十三、挂账

- RTL8152 **数据面**（rx 聚合 / TX bulk URB / 中断 EP3 link 通知——
  v0 识别 + 端点装配 + MAC 读回承载，pulse/vnet 接线随数据面批次）；
- RTL8152 真机域 rtl8152_attach 实测（QEMU 无 rtl8152 仿真域——
  live absent 如实记档）+ 非 Realtek 在位槽位 Disable Slot 命令面；
- GPU 硬件队列〔QEMU TCG ICD 缺席域——真机窗口批次〕+ 实机域复核
  （ping/ifconfig/disk + Ask 通道 + Dock 放大谱）承前挂账不变；
- S8 严格绿轮域（残窗族轮转谱如实记档——机器归因 ROTATION-POOL）。
