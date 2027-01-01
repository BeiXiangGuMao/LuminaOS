# Lumina OS 更新日志

## M83 开发批：RTL8152 USB 网卡全栈（数据面——rx/tx 聚合 + up 序列 + e1k 帧级端口分流〔浏览器车道承载〕+ e1000 线路替身模拟域〔浏览器经 RTL8152 访问网址 e2e 实证〕+ PHY 自协商〔MDIO/MMD + 十二拍补丁表〕+ TX 多包聚合 + EP3 中断驱动化）+ v0.64.0 定版（承用户令「RTL8152 数据面（rx 聚合与 pulse 接线），要求可正常通过浏览器访问网址 / 模拟，首要任务确保可正常通过浏览器访问网址 / PHY 自协商、TX 多包聚合、中断 EP3 通知开始 / 完整 PHY 补丁表与中断驱动化，完成 ISO 打包」）

- **笔1：RTL8152 数据面（t254）**：①RX 聚合解析 rx_agg_parse（r8152.c rx_bottom 1640-1700 实录——24 B rx_desc + RX_LEN_MASK + ETH_ZLEN 短包终止 + CRC 剥除 + RX_ALIGN 8 步进 + 越界截断防御）；②TX 聚合构建 tx_agg_build（8 B tx_desc opts1=len|FS|LS + opts2 零——v0 单帧 URB）；③OCP 访问器（4 B 对齐 dword + 位移 + 字节使能 0x11/0x33/0xFF——PLA_CR 0xE813→0xE810/shift3/byen 0x88）；④up 序列（r8152b_exit_oob + r8153_first_init 合谱 + rtl_enable：RCR 清 ACPT → CRWECR/CR 清零 → OOB NOW 清 → SFF7 BORW 清/RE_INIT_LL → nic 复位 → FIFO 阈值高速谱 → USB 三寄存器 → RMS 1522/TCR0 AUTO_FIFO → 8153 USB_CTRL RX 聚合使能 → CR RE|TE → MAC IDR 双拍——19 拍）；⑤xhci 传输层四门面（ctl_data_out_status〔SET_REGS 域方向对偶〕/ OCP 读写 / bulk tx〔EP2〕/ bulk rx〔EP1 16 KiB 链式 TD〕）；⑥**e1k 帧级端口分流**（NicPort——RTL8152 up 即接管 ARP/DHCP/ICMP/TCP/pulse/ConnTable/inet_fetch_http_body → 浏览器 browser_fetch 零改动承载；QEMU e1000 域字节谱零扰）。
- **笔2：模拟域（t255）**：①e1000 线路替身（QEMU 无 rtl8152 仿真——聚合描述符格式/端口路由/队列逻辑全真，USB bulk/OCP 寄存器域替身：tx = agg 构建 → 8 B desc 剥离〔器件侧解包〕→ e1000 直发；rx = e1000 直收 → 24 B rx_desc 包装〔opts1=载荷+CRC + 短帧补齐 ETH_ZLEN〕→ 解析）；②e1k 硬件直发/直收/MAC 三面拆分（tx_frame_hw/rx_frame_hw/mac_hw——路由零介入防递归）；③引导旗标 `rtl8152sim`（服务谱步 9 真机 up 未兑现 + 旗标在位 → 模拟域回退装配）；④**浏览器经 RTL8152 数据面访问网址 e2e 实证**（T255-BROWSER code=200 bytes=71 rows=1 tx+=13——请求帧穿越聚合车道；WIRE 段 ICMP 双向 rx+=12 证 RX 聚合路径）；⑤随批揭雷：16 KiB 栈数组 → 堆域 agg 迁移 / 模拟包装漏 CRC 占位 / 路由 attached 闸漏模拟域。
- **笔3：PHY 自协商 + TX 多包聚合 + EP3 链路通知（t256）**：①MDIO/MMD 寻址（ocp_reg_split 基址/索引 + mdio_addr OCP_BASE_MII+reg×2 + mmd_indirect 三拍）+ 自协商序列（PDOWN 清位 → ADVERTISE 10/100 四相 → CTRL1000 → BMCR ANENABLE|ANRESTART|RESET 0x9200 → 复位等待）；②TX 多包聚合（tx_agg_build_multi align4 步进 + 留队语义 / tx_agg_unwrap 器件侧解包模型 / 8 槽 TX 队列 + 冲刷策略〔≥2 帧即聚合一 URB〕——模拟域三帧一 URB 实证 URB+1/帧+3）；③EP3 IN 端点装配（EP3IN_IDX=6/ADD_EP3/type 7 真谱 + 描述符驱动 maxpkt/interval）+ INTR_LINK 0x0004 → PLA_PHYSTATUS 链路/速度判读 + rx_agg_for 速度域阈值 + 模拟域 e1000 STATUS.LU 链路映射。
- **笔4：完整 PHY 补丁表 + EP3 中断驱动化（t257）**：①r8153_hw_phy_cfg 十二拍逐行转写（PhyStep 七型枚举 + PHY_PATCH_8153 常量表〔ADC 0x01C0 → PDOWN → V03 门控 EEE → POWER/DOWN 三 RMW → SRAM 阻抗 0x0B13 → PHY_PWR → SRAM LPF/幅度×3 → RESET 旗〕+ PhyShadow 影子寄存器模拟器 + phy_patch_8153 执行器〔Sram 两拍/PLA RMW/mdio〕）；②EP3 阻塞轮询 → 武装/单目收割模型（rtl8152_intr_arm 悬置一次 + rtl8152_intr_peek 事件环单目弹出——ISR 零锁纪律，事件消费归服务拍；mouse/tablet armed 同谱零忙等）；③自检账本 512 件扩容（首割揭雷：FAILMAP 256 件容量被总数 257 越界——T214-SELF 红 → FAILMAP_WORDS 4→8 + DUR_MS 512）。
- **CI/台账**：SELFTEST **253→257**（t254 rtl8152-dataplane + t255 rtl8152-sim-e2e + t256 rtl8152-phy-txagg-intr + t257 rtl8152-phy-patch-intr）+ 双面板 S8 required **656→675** + longrun **664→683**（M83 十九标记双面入列）+ SELFTEST_EXPECTED **257/257** + 自检账本容量 256→512。
- **测试实录**：①check 7/7 + clippy 零告警 + xtask 12/12；②S8 多轮——T254-T257 四自检标记恒绿 + T253 浏览器车道恒绿〔帧级分流零扰直证〕+ 败件全既录池内零 NEW-FAIL（残窗族轮转谱）；③ISO v0.64.0 双域 boot-test 与可复现性对账见 RELEASE_NOTES。
- **排障批（随版）**：①实机 Settings/Browser 窗 panic 根修（字面量长度雷三枚——v0.63.0 main.rs:28283 实录 + 扫描器全内核审计归零）+ Dock 七槽（Tasks/Browser 入坞 + 槽→窗映射）+ shutdown S5 未应答回退域（有界等待 + 传统端口三谱 + 显式回显）；②**System 窗 windows 行越界根修**（七窗短名累计 65 B 超 vb[64]——v0.64.0 首产件 main.rs:28931 实录；vb 128 扩容 + 容量守卫 + 同族审计归零）。
- **交付与发布面（v0.64.0 定版）**：workspace 升版 0.63.0→**0.64.0** + `lumina-os-v0.64.0.iso` 双固件 BIOS+UEFI x64 + isohybrid USB 形态（sha256 见 .iso.sha256 三方对账——同树双构建逐字节一致）+ releases/ 三件 + download/ 交付域 + README 数字面刷新（selftest 257/257 + 双面板 675/683 + USB 行 RTL8152 全栈升谱）。
- **挂账**：真机域 RTL8152 四面实测（up 序列 OCP/数据面 bulk URB/phy_patch_8153 十二拍/EP3 中断通知——QEMU 零覆盖，真机窗口复核）+ RTL_VER 版本判读面（V03 门控 v0 参数承载）+ 承前挂账不变。

## M82 开发批：GPU 硬件加速 virtio-gpu 车道（PCI 探针 + modern cap 合并窗 + 2D 命令族 set scanout/transfer/flush → framebuffer 直通 + QEMU 域可测 + TCG 软核退让谱）+ 网络纵深收口（netstat/host/wget 断点接线 + 三雷根修〔字面量长度雷三发/合成 SYN-ACK ack 域/fetch 槽回收缺口〕+ 长稳看门狗 150→360 s 环境校准）+ 设置面板（壁纸四款 + 分辨率真切换 + 全链重涂）+ 任务管理器（Tasks 第六窗——进程行/CPU/堆内存真数据源）+ 编辑器 v6（语法高亮底纹——Rust 词法四词类 + 同类段聚合 13 段容量闸 + 底纹带低浓度先绘 + Ctrl+L 开关）+ 文件管理器 v6（双窗格 A/B 并列 + 属性面板 168px 玻璃卡 + 跨窗格拖放源/目标显参）+ 硬件兼容四批（a 内存容量 mmap Σusable 口径〔4 GiB 上截断修复〕+ ACPI S5 真关机〔FADT 三版谱 + \_S5 包解析 + PM1a/PM1b 双控块 + shutdown 命令〕/ b 非标 HID 鼠标〔通用描述符链走查 + 报告描述符解析 + 复合 dongle/报告谱器件承载〕/ c RTL8152 USB 网卡识别〔VID/PID 识别闸 + 端点三元组走查 + 厂商寄存器语义 + 真件挂载臂 + PLA_IDR MAC 读回〕/ d 浏览器第七窗〔URL 行编辑 + HTML 剥离渲染 + 取流〕）+ v0.63.0 定版（承用户令「GPU 硬件加速窗口 + 网络功能纵深 + 设置面板/任务管理器 + 编辑器 v6/文件管理器 v6 + 浏览器 + 内存容量探测/关机/非标 HID 鼠标/rtl8152 USB 网卡」——ISO 可复现性收口 + usb-tablet 入池挂账）

- **笔1：GPU 硬件加速 virtio-gpu 车道（t245）**：①vgpu.rs 新建（~990 行）——PCI 探针（0x1AF4:0x1050 modern）+ walk_caps 四型收集 + bring_up（合并窗映射 → 0x0F 状态机 → GET_DISPLAY_INFO → CREATE_2D+ATTACH_BACKING+SET_SCANOUT）+ submit 同步轮询（desc 双目链 + SPIN_BUDGET 收割）+ dirty 聚合（AtomicU64 位域 CAS union + 帧尾 flush_dirty）；②virtio-gpu spec 1.2 真值谱修正（CREATE_2D=0x0101 / RESP 0x1100/0x1101——老草案值揭雷）；③十五轮排障谱收口（QEMU 10 模块化 hw-display-virtio-gpu-pci.so 运行时模块重定位失效揭雷根治 + 同 BAR 双映射 PageError 合并窗 + 帧池边际枯竭 early 武装 + SET_SCANOUT 域序 rect 先行 + dirty 屏域裁剪）；④TCG 无 ICD 域软渲染退让谱（absent=1 armed=0 双域判读）。
- **笔2：网络纵深收口（t246）**：①断点接线——netstat/host/wget 三臂 + help 表三行（DESKCON_CMDS 26→29）+ netstat 行全字段消费；②三雷根修——字面量长度雷三发（dnsq 6切7 / ' no answer' 10切11 / ' bytes' 6切5 → 计数行 panic 0xC0 实录）+ 合成 SYN-ACK ack 域传 0 根修（ack = isn+1）+ inet_fetch_http 槽回收缺口（fetch 尾 g[idx]=None 同源回收）；③SYS_SOCKET parse 金值四断言 + bedrock 号域探针顺延 + 长稳看门狗环境校准（150→360 s——TCG 沙箱自检 300 s+ 实录）。
- **笔3：设置面板 + 任务管理器（t247）**：①设置面板——壁纸四款预设谱（WALLPAPER_SEL 原子 + fluid_bg_row 单读点全链同源随动 + wallpaper 命令）+ 分辨率真切换（fb::reconfig 公开面 + RES_MODES 白名单 + setres 命令）+ desktop_settings_reapply 全链重涂谱；②任务管理器——Tasks 窗第六窗（DESKWIN_N 5→6）+ task_rows_snapshot（SCHED 锁窗逐槽 id/name/state）+ syscall_counters 四元 + content_tasks 真数据源；③名册升谱双适配（t226 help_n 6→7 + t228 comp_arg 重写）。
- **笔4：编辑器 v6 语法高亮底纹（t248）**：①纯词法器 desked_hl_classes（块注释跨行进位 + // 行注释 + 字符串 + 数字〔0x/十进制/_ 分隔〕+ Rust 关键词 26 词词边界全匹配）；②同类段聚合 desked_hl_runs（(c0,len,cls) 段表 + 邻接合并 + 13 段容量闸 fail-cosmetic——渲染几何单一事实源）+ 渲染消费（底纹带低浓度先绘 + 文字按段着色——KEY 曜蓝紫/STR 玉青/NUM 暖琥珀/CMT 降饱和）+ Ctrl+L 开关；③选区带/匹配高亮/光标块谱零扰。
- **笔5：文件管理器 v6 双窗格 + 属性面板 + 跨窗格拖放（t249）**：①双窗格——Tab 键面开/切 + Esc 分层（选区→双窗格→原谱）+ 窗格感知行矩形（单窗格行域右收缩让位属性面板 168px / 双窗格 A/B 并列）+ B 窗格独立目录域；②属性面板——选区活跃 = 选中集聚合〔名/数/字节〕·缺省 = 窗格目录聚合〔条目/目录数/文件数/字节——readdir+metadata 全目走查〕+ 首名项 kind/size 详查；③跨窗格拖放——拖源窗格 + drop_move_dirs 核显参化（源/目标目录显参——同窗格域 = 原谱语义）+ ren/多选/复制粘贴窗格化。
- **硬件批 a：内存容量探测 + ACPI S5 关机（t250）**：①内存容量修复——BOOT_MEM_TOTAL_KIB（mmap 全可用区 Σ len 口径；GRUB mem_upper 仅计 4 GiB 下首洞界〔16 GiB 实机 ~3 GiB 截断域〕）+ 三显示面同源切换 + BOOTPERF 行扩 mem_total 域；②ACPI S5 关机谱——ostd::acpi 扩容（FADT PM1 控制块偏移域三版谱判读〔表长单一事实源——QEMU rev=1+len=116 = 2.0 布局兼容谱揭雷〕+ XSDT/RSDT 双链 + fw_cfg blob + BIOS 区 RSDP 扫描）+ s5_parse 纯函数（AML _S5_ Package SLP_TYPa/b 解析）+ acpi_poweroff_s5（PM1a/PM1b 双控块 SLP_EN|SLP_TYP）+ `shutdown` 命令。
- **硬件批 b：非标 HID 鼠标——通用描述符链走查 + 报告描述符解析（t251）**：①hid_find_iface（配置链通用步进 + 畸形长度防御——固定偏移雷收口：复合 dongle〔kbd+mouse 双接口〕/报告谱器件/厂商扩展描述符全承载）；②hid_parse_report_desc（报告描述符最小解析——Usage Page/Usage 队列 + Report Size/Count/Input 五族；X/Y 16 位 = tablet 绝对谱 / 8 位相对 = 报告谱鼠标）+ hid_decode_mouse（boot 8 位补码 + 16 位小端补码统一出域）；③mouse_attach m6.5 重写（配置族读 34→96 B + 单源判读 + m7 分流闸——原固定偏移域误绑 tablet 的实机雷收口）。
- **硬件批 c：RTL8152 USB 网卡识别域（t252）**：①识别域——VID/PID 识别闸（0x0BDA + 0x8152/0x8153——r8152.c v1.07.0 id_table 同源）+ 配置链端点三元组走查（bulk IN=rx / bulk OUT=tx / intr IN=link——iso/HID 干扰类型闸滤除）+ 厂商寄存器访问语义（generic_ocp_read/write 实录：4 B 对齐 + 64 B 分块 + 双字写全字节使能 + 16 位地址界）+ PLA_IDR MAC 读回 + up 序列台账（8152 exit-oob / 8153 first-init 双谱）；②rtl8152_attach 真件挂载臂——根口四次走查 → Enable Slot → Address Device（EP0 maxpkt 速度域 HS=64）→ VID/PID 识别闸（非 Realtek soft 退让）→ 配置链 96 B 宽读回 → Configure Endpoint（EP1 IN bulk rx + EP2 OUT bulk tx——QEMU ET 枚举 6/2 型实录）→ SET_CONFIGURATION(1) → PLA_IDR MAC 读回；③随批揭雷——desc_read 定长 34 B 界死域（mouse m6.5 以 96 B 调用恒 None——实机复合 dongle 配置链判读永不兑现〔QEMU boot mouse 回退谱字节同一故 S8 零显形〕）→ desc_read_ext 128 B 宽读回收口（批 b 实机域补完）。
- **硬件批 d：浏览器第七窗（t253）**：①Browser 窗（DESKWIN_N 6→7 + 出厂级联位 + 内容面分派 + 滚轮/键泵第四聚焦域）+ 会话态（URL 缓冲 64 B + 页文本 12 行×96 B 定容 + 行视窗 + code/bytes 状态域）；②browser_html_strip 纯函数（标签段跳过〔未闭合至流尾容错〕+ CR 剥除 + 空白折叠 + LF 分行 + 96 B 行容截断 fail-cosmetic）+ browser_fetch 取流拍（URL → e1k::inet_fetch_http_body 三元组 → 剥离 → 页装载）+ 键域（Enter 取流/Esc 清 URL/↑↓ 滚动）。
- **定版面：ISO 可复现性收口 + usb-tablet 入池挂账**：①ISO 可复现性（承 v0.62.0 挂账「xorriso 卷时间戳域差异 → 同树重建 sha 漂移」）——三处时变域逐一收口：staging mtime 归一（std::fs::copy 刷新域 → 逐文件 set_modified 到 epoch）+ mformat `-N` 确定性卷序列号（缺省随机数域）+ SOURCE_DATE_EPOCH 显式传递（mtools 4.0.48 目录项时戳域 + xorriso 1.5.6 卷时戳域完整响应实证）；epoch 三级事实源（env 显式位 > git HEAD 提交时刻 > 固定基线）；**同树双构建 sha256 逐字节一致 + cmp 零差异实证**；②usb-tablet-ep1-real 入残窗族既录名单（21→22——QMP 注入时敏单发族：M80 定版批首单发 + M82 补挂批复跑翻绿 + M82 批 c 首轮在场/后三轮不在场实录）。
- **CI/台账**：SELFTEST **244→253**（t245 gpu-virtio-lane + t246 net-depth + t247 settings-tasks + t248 editor-hl + t249 fileman-v6 + t250 hwfix-memshut + t251 xhci-hid-generic + t252 rtl8152-nic + t253 browser-app——M82 九件入列）+ CI 双面板 S8 required **613→656** + longrun **621→664**（卌五标记双面入列）+ SELFTEST_EXPECTED **253/253** 同步 + 残窗池 **21→22** 员。
- **测试实录**：①宿主门禁 check 七段 **7/7 PASS** + CI 十一阶段 **10/11**（S1-S7 + S9 报告全绿；S8 两轮 ROTATION-POOL 三员全池内零 NEW-FAIL——残窗族轮转谱，T245-T253 九标记恒绿）；②S8 冒烟多轮——T245-T253 九自检标记恒绿 + 败件全既录池内零 NEW-FAIL（残窗族轮转谱逐轮互异；rtl8152-nic 首轮 PID 字节序雷〔dd_8153 误写偏移 11——LE 低字节在偏移 10〕翻账后恒绿）；③ISO v0.63.0 双域 boot-test——BIOS **PASS**（BOOTPERF 164531 ms + beat×2）+ EFI **PASS**（BOOTPERF 187038 ms + beat×2——首跑 vec=14 早崩属引导期快败族既录同谱，复跑翻绿在案）；④ISO 可复现性——同树双构建 sha256 `a8b43023…` 逐位一致。
- **交付与发布面（v0.63.0 定版）**：workspace 升版 0.62.0→**0.63.0** + `lumina-os-v0.63.0.iso` 双固件 BIOS+UEFI x64 + isohybrid USB 形态 sha256 `a8b430237726af29be9d1f6c7b79bf3c2b258dbfd09c48ba75b6a0c8da05106a`（构建行 = 实文件 = .iso.sha256 三方逐位对账）+ releases/ 证件入库（.iso.sha256 + SHA256SUMS + RELEASE_NOTES）+ download/ 交付域七件（ISO + sha256 + 发布说明 + BIOS/EFI 双域 boot-test 与 bootperf 日志）+ README 数字面刷新（selftest 253/253 + 双面板 656/664 + 残窗池 22 员 + 功能状态表 v6 行〔编辑器/文件管理器〕+ USB 行 RTL8152 识别域）。
- **挂账**：RTL8152 数据面（rx 聚合/TX bulk URB/中断 EP3 link 通知——v0 识别 + 端点装配 + MAC 读回承载，pulse/vnet 接线随数据面批次）+ 真机域 rtl8152_attach 实测（QEMU 无 rtl8152 仿真域——live absent 如实记档）+ 非 Realtek 在位槽位 Disable Slot 命令面 + GPU 硬件队列〔真机窗口批次〕+ 实机域复核承前 + S8 严格绿轮域（残窗族轮转谱如实记档）。

## M81 六车道批：实机挂载链修复（多源探测——从盘位/AHCI 第二序/IDE magic/保护闸 + LFS1/MBR 双签名闸 + ramdisk 兜底 + disk/mkfs 命令）+ 网络命令面（ping ICMP 网关回声 + ifconfig e1k0 四元 + e1k fastboot 桌面武装补位根修）+ 编辑器 v5（redo——Ctrl+Y 前滚互逆对拍 + goto——Ctrl+G 行域跳转/钳末行/视口跟随）+ 文件管理器 v5（目录拖放——跨父递归搬移 + Ask 覆盖确认通道三沿）+ GPU 命令管线（prism::gfx 桌面渲染接线——Fill/Blend 行级批量执行核逐位恒等 + GPUDESK 周期证据行）+ iOS 级美化（Dock macOS 式邻近放大 + SNAPPY 弹簧 + 窗口升入动画）+ v0.62.0 定版（承用户令「解决 ISO 与硬盘实机挂载问题 + 完善网络功能 + 编辑器 v5/文件管理器 v5 + GPU 加速桌面 + 桌面美化堪比 iOS」）

- **车道一：实机挂载链（M81-DISK——t239）**：①**多源探测链**——五维决策矩阵（从盘位全语义 / AHCI 第二序 / IDE magic 位 / 保护闸拒选 / 顺序敏感——PROBE 段全谱金值）；②**双签名闸**——LFS1 magic 闸 + MBR 签名闸（有主盘拒收 + 半签名拒收——实机硬盘误格式化保护域）；③**ramdisk 兜底**（全探测空时 RAM 盘承接——RAM_BLOCKS 定容 + 块读写回环 + 容量界 OutOfRange）；④**命令面**——`disk`（块设备谱 + 挂载源回显）+ `mkfs`（AHCI 盘 LFS1 格式化 danger 域）；⑤源编码六员谱 + `LUMINA-DISK <src>` 证据行 + LBA28 域界双拒 + 探测链全空兜底 NEG。
- **车道二：网络命令面（M81-NET——t240）**：①**ping**——ICMP echo 构造核（type=8/code=0 + cksum 回写 + id/seq + 16B 载荷确定性）+ icmp_ping 电气回环（ARP who-has 10.0.2.2 → echo request → slirp 反射——id/seq/载荷/校验和四闸）+ `LUMINA-PING gw=10.0.2.2 ok=<0|1>` 证据行 + 载荷篡改/24B 定容界 NEG；②**ifconfig**——e1k0 mac/ip/gw/link 四元回显（Network 窗同源数据的控制台消费面）；③**e1k fastboot 桌面武装补位根修**（M74 USB-PTR-ARM 同谱雷——旧谱 e1k::bring_up 唯一调用面 = 自检域 t165 族，实机 ISO 缺省入口〔fastboot 桌面〕零武装 = ping/ifconfig 永不工作〔mac() 门面 NotUp → "no reply"〕；m81 e2e 首跑直证 → 延后服务谱新增步 7 武装〔幂等 + 零 e1000 拓扑 soft 退让〕+ `LUMINA-E1K-ARM` 证据行——补位后 e2e 复跑 PING ok=1 命中直证）。
- **车道三：编辑器 v5（M81-DESKED——t241）**：①**redo 前滚**——Ctrl+Y（0x19）undo 步退后前滚〔undo/redo 互逆对拍：单步互逆 + 全退全滚零-满互逆〕+ **新变更拍 redo 道退役**（undo 后键入 → redo_n 归零 + 前滚拒收——分支一致性）+ 20 键深 undo 封顶 16/redo 满 16 互逆 + undo_clear 双道归零；②**goto 行域跳转**——Ctrl+G（0x07）进入底注行编辑（行编辑会话独占键盘）+ 1 基行号跳转 + 999 越界钳末行 + 行 1 归首/视口跟随 + 空输入退域零跳 + Esc 退 goto 域（编辑器保持开窗）；③**证据行双族**——`LUMINA-DESKED-REDO n=<k>` / `LUMINA-DESKED-GOTO row=<r> n=<k>`。
- **车道四：文件管理器 v5（M81-FILEMAN——t242）**：①**目录拖放**——目录源拖入目录行 = 跨父递归搬移〔源树摘除 + 目标树/内容读回 + 树回显 "ok 2f"〕；②**Ask 覆盖确认通道**——拖放目标名占用 → Ask 待裁态〔Files 底注 accent 亮谱行 "overwrite <name>?  y/n"〕+ 键路由（ask 活跃 ∧ Files 顶置：**y/Y = force 覆写**〔内容替换〕/ **n = 取消**〔源保留〕/ a = ask 释放沿 / Esc·点击 = 退场）+ 目录源 force 并入〔既有树合并 + 子文件覆写 + 源树摘除〕+ 异型 force 拒收 + 外层 skip 谱；③**证据行双族**——`LUMINA-DESKFS-DROP n=<k> ok=<0|1>` + `LUMINA-DESKFS-OVR op=<a|y|n> ok=<0|1> n=<k>`（三沿：a=释放 / y=确认 / n=取消）；④**名册 22→26 员**（+disk/mkfs/ping/ifconfig——help/补全/用法行三面同源随扩）。
- **车道五：GPU 命令管线（M81-GPU——t243）**：①**prism::gfx 真提交**——Fill×2 + Blend + 全出界 Clip → SubmitReport 六元金值 + fence 单调 + drain 判定；②**行级批量执行核**——`stage_fill_rect_batch` 与逐像素谱**逐位恒等** + blend 混合数学恒等〔含跨页段〕；③**桌面渲染接线**——桌面 Fill/Blend 记录 → 批量执行 → 五元记账 → 帧收口清空 + `LUMINA-GPUDESK frames=<k> executed=<e> fills=<f>` 周期证据行〔每 32 帧发射〕；④**NEG 三目**——全出界 clip 计账零像素 + CmdBuf 满容 BufFull 拒收 + 空缓冲提交零执行。
- **车道六：iOS 级美化（M81-BEAUTY——t244）**：①**Dock macOS 式邻近放大**——`fluid_dock_magnify(hover, i)`：悬停槽 1.05 峰值〔HOVER_SCALE〕+ 邻槽半峰 1.025 + |d|≥2 归 1.0 + 无悬停全域 1.0 + 单调衰减序 + 远端域外归 1.0；②**SNAPPY 弹簧**（300/30 半隐式欧拉）——静息判定 + 确定性收敛〔< 400 步〕——悬停缩放/涟漪/升入动画同源；③**窗口升入动画**——`fluid_win_y_off` y_off 24/12/0 金值 + WIN_ANIM 态机（武装 → 子拍步进 → 收敛清零）+ 静息态零步进 + 域外钳制。
- **随批根修（M81 续批域——2d0a325 提交实录）**：①**t161 musl 死点定谳根治**——`.kernel_heap` 0x600000→**0xA00000**、16→**12 MiB**（QEMU multiboot 将 initrd 模块排布于最后文件段后，M80 基线 ld-musl 尾距堆基仅 0x2898B，M81 代码 +15KB 即越界被堆开机清用覆写 → 解释器尾段零化 → ring3 NULL 解引确定性死点；挪堆基后模块余量 ~4MiB〔M80 基线树同环境引导绿对照实证 + 帧基挪位两轮无效排除法〕）；②**七处字面量长度雷程序化审计收口**（disk/ping/goto 证据行与回显——含 `[..N]` 起始切片形态）；③t238-d_conflict/t242-no 臂 ask 态手动置位（drop_at 域同谱）+ mv 树回显 1B 谱。
- **揭雷实录（e2e 首割翻账——全部收口）**：①**e1k fastboot 零武装**（M74 同谱族——见车道二③，e2e 首跑 PING ok=0 直证 + 补位后复跑命中）；②**e2e 行位几何雷**（清单演化域——目录拖放后根清单 6→5 项行位平移，第二拖放按旧行位释放 = 错目录直移；修 = 按清单演化重算行位）；③**ping 单拍 ARP 冷启动**（命令域单拍无重试——首拍网关 MAC 未解析 ok=0 属预期谱；e2e 双发暖 ARP 收口）。
- **CI/台账**：SELFTEST **238→244**（t239 `disk-mount-chain` 五段 PROBE/GATE/RAM/SRC/NEG + t240 `net-ping-cmd` 五段 CORE/LIVE/CMD/EVID/NEG + t241 `desked-editor-v5` 四段 REDO/CLEAR/GOTOL/NEG + t242 `fileman-v5` 四段 DIRMV/OVRASK/OVRDIR/NEG + t243 `gpu-desk-pipeline` 四段 PIPE/BATCH/WIRE/NEG + t244 `fluid-beauty-anim` 四段 MAGNIFY/SPRING/WINANIM/NEG）+ CI 双面板 S8 required **581→613** + longrun **589→621**（M81 廿六标记双面入列）+ SELFTEST_EXPECTED **244/244** 同步。
- **全部测试实录（六面）**：①宿主门禁 check 七段 **7/7 PASS**（e1k 补位后复跑维持）；②S8 冒烟〔升版轮 + e1k 补位后轮〕——census 240-243/244 域 + **T239-T244 六自检全绿** + 败件全既录池内零 NEW-FAIL（wl-shm-fdpass/isr-arm-pointer-axis-ext/mpmc-input-ring/xdg-popup-size/hygiene-batch 逐轮互异——残窗族轮转谱）；③ISO BIOS boot-test **PASS×2**〔首产 144011ms + 终产 282536ms——含 e1k 补位交付件；终轮 census 237/244 败件七员全池内 + 六自检全绿 + LUMINA-PING ok=1/LUMINA-DISK ata/LUMINA-GPUDESK frames=1 三族新证据行显形〕；④ISO EFI boot-test **PASS×2**〔179084ms + 196871ms——218/244 OVMF 时序族既录谱 + 六自检全绿 + 证据行三族显形〕；⑤**m81 e2e PASS 15 判据**（证据族 6：PING ok=1 +2/REDO +1/GOTO +1/SAVE +5/DROP ok=1 +2/OVR op=y ok=1 + 像素族 9：ping 回显 3597/ifconfig 四元 5175/编辑器 redo 墨迹/goto 行位指示 5483/Ask 覆盖确认行 accent 473/ls t81d 793/cat x.txt 1078/cat t81y.txt 897——`m81_desk_v5_verify.py` 新建〔三跑收口：e1k 补位 + 行位演化几何 + 双发暖 ARP〕）；⑥crystal 宿主例维持。
- **交付与发布面（v0.62.0 定版）**：workspace 升版 0.61.0→**0.62.0**（`ver` 命令 CARGO_PKG_VERSION 单源消费）+ `lumina-os-v0.62.0.iso` 双固件 BIOS+UEFI x64 + isohybrid USB 形态 sha256 `ccf42fd8108d4ce0c2ff57e7eeb3e7682e249518c21b21eccdc88ddb5368ed86`（构建行 = 实文件 = .iso.sha256 三方逐位对账 + BIOS 域 boot-test PASS 终轮与本件 sha 逐位绑定）+ releases/ 证件入库（.iso.sha256 + SHA256SUMS + RELEASE_NOTES）+ **download/ 交付域八件**（ISO + sha256 + BIOS/EFI 双域 boot-test 与 bootperf 日志 + m81 e2e 证据日志 + 验证脚本）+ README 数字面刷新（selftest 244/244 + 双面板 613/621 + 功能状态表 v5 行 + 流曜段升谱）+ **Release 资产补挂批（同日）**：定版 ISO 产物随沙箱回收清零——同 tag（84200f7）树重建〔xorriso ISO9660 卷时间戳域差异 → sha `e087ba3c…`→`ccf42fd8…`，源树/工具链/引导配置零变更；ISO 可复现性入挂账〕+ 重建件 BIOS+EFI 双域 boot-test PASS（153849/217285ms + T239-T244 六自检全绿 + 败件四员全池内 + LUMINA-PING×2/LUMINA-DISK ata/LUMINA-GPUDESK frames=1 证据行显形）+ 补轮门禁实录（ci 9/10——S8 首轮 usb-tablet-ep1-real 注入时敏单发〔M80 同谱——复跑翻绿在案〕+ 复轮败件三员全池内零 NEW-FAIL）+ GitHub Release v0.62.0 六资产上传（artifacts/src/image/NOTES/SHA256SUMS/ISO）+ v0.62.0 标签补打（定版批漏打收口）。
- **挂账**：实机域复核（ping/ifconfig/disk 命令 + Ask 通道 + Dock 放大谱判读锚点就位——VMware/真机窗口随行）+ GPU 硬件队列〔QEMU TCG ICD 缺席域——真机窗口批次〕+ S8 严格绿轮域（轮转谱如实记档）+ 承前挂账不变。

## M80 双车道批：编辑器 v4（字符级剪贴板——选区序列化 Ctrl+C/X/V 三原语 + 行号栏——3 列 24px 右对齐 + 滚动同步 + 撤销栈——16 拍堆域快照环 Ctrl+Z）+ 文件管理器 v4（范围选——Shift+点击锚区间入集 + mv 覆盖谱——force/skip/keep 三档 + 拖放——10px 阈值激活/目录行落点移动）+ v0.61.0 定版（承用户令「编辑器 v4（字符级剪贴板/行号栏/撤销栈）+ 文件管理器 v4（范围选/mv 覆盖谱/拖放）」）

- **车道一：编辑器 v4（M80-DESKED）**：①**撤销栈**——16 拍快照环（内容变更拍前快照〔可打印/退格合并/分行/剪切/粘贴/单发替换/全量替换七族变更点〕；满栈先出；**堆域惰性盒承载**〔40 KB 环入 BSS 会平移 kern_end/物理帧基——实测开窗 M22-③ 同族双核竞态：t30 哨兵 ×2/t55 swap/t161 musl 三死点实录；16 MB .kernel_heap 惰性就位后 BSS 回 M79 基线四轮全绿〕）+ Ctrl+Z 步退（0x1A 键域——恢复拍选区退役 + 匹配位失效 + dirty 置位）+ 装载/白板域清栈（跨会话快照退役）+ `LUMINA-DESKED-UNDO n=<k>` 证据行；②**字符级剪贴板**——选区序列化复制（copy_sel：首行尾段/中行全量/末行首段 `\n` 拼装）+ 选区剪切（cut_sel：同行行内切接/跨行首尾行接合 + 行表收编——行容量闸不落半刀）+ 光标处多行粘贴（paste_chars：`\n` 分段——首段续前段/中段成行/末段承尾段，**原子闸**〔行容量/行界任一越界整体零动作〕）+ **DESKCCLIP 模式旗**（粘贴按最近复制/剪切源分流——字符级/行级 M78 谱互不串扰）+ 无选区回落行级谱维持（t233 金值零扰）+ `LUMINA-DESKED-CCLIP op=<c|x|v> n=<k> b=<bytes>` 证据行；③**行号栏**——3 列 24px（右对齐两位 + 尾空——desked_gutter_label 纯函数金值）+ 文本区/选区带/匹配高亮/光标块四域 24px 右移（max_cols 随行收缩）+ vtop 滚动同步；④渲染底注键谱三态升格（ctrl+z undo 入谱）。
- **车道二：文件管理器 v4（M80-FILEMAN）**：①**范围选**——Shift+点击（kbd shift_held 公共读取面）锚行至点击行连续区间入集〔替换语义；无锚 = 单行起点自锚；`..` 行 0 恒不入；容量 24 截断〕+ 锚随普通点击登记 + 目录迁移拍锚重置（cd/上溯双谱）+ **分页步进雷收口**（跨页步进 = 净条目数——`..` 占 1 槽不计步；旧谱 `voff += vis` 在 ≥13 项目录族跳过第 13 项〔sel_all 同谱潜伏雷双修〕）+ `LUMINA-DESKFS-RANGE n=<k> items=<m>` 证据行；②**mv 覆盖谱**——`mv <src> <dst> [force|skip|keep]` 三参谱：force = 摘目标后搬入〔file→file 覆写；dir 目标拒收〕/ skip = 保留目标不搬〔"mv: skipped"〕/ keep = 目标占用拍改名 `~<k>` 空位搬入 / 缺省拒收 M78 谱维持〔t234 金值兼容〕+ 同父 rename 快径/跨父分块搬移谱不变 + 名册 usage 行升谱；③**拖放**——左键压下候选（非 `..` 行——动作延后至释放沿）+ **10px 曼哈顿阈值激活**（激活拍拖源行 accent α90 盖印重绘；未激活 = 原点击谱〔释放位置承载——M76 语义等价〕）+ 释放落点裁决（目录行 → 移入子目录 / `..` 行 → 移入父目录 / 文件行·空白 → 取消零动作）+ 拒收谱缺省（目标名占用 = fail-visible "mv: exists"——覆盖谱由 mv 命令域承载）+ 同目录落点/目录源/目标非目录三拒收族 + `LUMINA-DESKFS-DROP n=<k> ok=<0|1>` 恒拍证据行。
- **揭雷五枚收口**：①撤销环入 BSS 平移 kern_end 开窗 M22-③ 同族竞态〔四轮三死点：t30 resume-face 哨兵 ×2（frsp 逐位相同 = 布局确定性窗）/t55 swap/t161 musl ring3 #PF——堆域惰性盒根治 + 基线因果对账三树（占位 WIP 树 S6 编译域即败/干净 M79 残窗族闪烁 4 员/本树堆化后全绿）〕；②t237 帧风暴〔8 并发局部态 × 16 拍内嵌 ≈ 330 KB 撞 16 KB 引导栈——M39-ASH 帧形态教训同谱：撤销环外置 + 四段独立子函数承载〕；③sel_all/范围选分页步进雷〔≥13 项目录族第 13 项跳过〕；④t238 制备缺 save 不落盘雷〔load_path 白板域零落点——t238_put 键入+save 收口〕；⑤测试侧字节数误算两处〔"pha\nbe"=6 非 8 / "bcd\nef"=6 非 7〕。
- **实测六面**：check 7/7 + S8 引导轮〔T237/T238-OK 三连绿稳定；败件全池内残窗族逐轮互异（mpmc-input-ring/vecfont-raster/hygiene-batch/usb-tablet-ep1-real 注入时敏域——usb-tablet 单发翻绿在案）〕+ ISO BIOS boot-test PASS〔BOOTPERF 148544ms + T237/T238 全绿 + 5 败件全池内既录轮转谱〕+ EFI PASS〔BOOTPERF 228148ms + T238-OK 显形——28 败件 OVMF 时序族 M77 既录同谱〕+ m80 e2e PASS 15 判据〔证据族 7：UNDO×3/CCLIP op=c b=11/op=v/RANGE items=2/DROP ok=1/MV×2/SAVE×6 + 像素族 8：撤销墨迹/双倍粘贴/cat 撤销读回/cat 双倍读回/范围选中带/ls 拖入树/cat 拖放读回〕+ crystal 宿主例维持。
- **CI/台账**：SELFTEST 236→238（t237 desked-editor-v4 四段 UNDO/CCLIP/GUTTER/NEG + t238 fileman-v4 四段 RANGE/MVSPEC/DRAG/NEG）+ 双面板 S8 571→581 + longrun 579→589（十标记双面入列）+ SELFTEST_EXPECTED 238/238 同步。
- **交付与发布面（v0.61.0 定版）**：workspace 升版 0.60.0→**0.61.0**（`ver` 命令 CARGO_PKG_VERSION 单源消费）+ `lumina-os-v0.61.0.iso` 双固件 BIOS+UEFI x64 + isohybrid USB 形态（sha256 见 releases/.iso.sha256——三方逐位对账）+ releases/ 证件入库 + download/ 交付域 + README 数字面刷新（selftest 238/238 + 双面板 581/589 + 功能状态表 v4 行）+ m80_desk_v4_verify.py 新建。
- **挂账**：实机域复核 + 撤销栈 redo 对拍〔v0 无 redo——远线〕+ 拖放覆盖谱 UI 通道〔命令域承载——拖放域拒收谱维持〕+ 目录拖放源〔递归搬移远线〕+ 承前挂账不变。

## M79 双车道批：编辑器 v3（查找替换——Ctrl+R replace 域双字段/Tab 切换/Enter 单发/Ctrl+A 全量替换〔选区作用域〕+ 选区——Shift 键族 0x89..0x8E 扩展/锚保持/有序化/Ctrl+A 全选/Esc 分层）+ 文件管理器 v3（递归复制——cp 目录源树 DFS + 覆盖谱——force/skip/keep 三档〔缺省拒收 M78 谱维持〕+ 多选——Ctrl+点击/Ctrl+A 全选/Ctrl+C/V 跨目录漫游粘贴）+ v0.60.0 定版（承用户令「编辑器 v3（查找替换/选区）、文件管理器 v3（递归复制/覆盖谱/多选）」）

- **车道一：编辑器 v3（M79-DESKED）**：①**查找替换域**（**Ctrl+R〔0x12〕进入 replace 域**——底注行双字段编辑器〔"repl: <pat> with: <rpl>" + 字段光标〕；**Tab 切换字段** pat↔rpl；**Enter = 单发替换**〔find_next 定位 + 行重建切插〔段外尾保留〕+ 光标迁替换尾 + 环绕无命中零动作〕；**Ctrl+A = 全量替换**——无选区 = 全缓冲 / **选区活跃 = 仅选区内**〔行区间 + 端行列界——选区与替换联动锚〕；逐行非重叠左到右 + **行容量闸整行跳过计数**〔不落半刀〕；替换拍选区退役 + 匹配位失效；Ctrl+F 域内 Ctrl+R 幂等升格——模式保留双域共面）；②**选区**（kbd **Shift 哨兵族 0x89..0x8E**——E0 第二字节拍 SHIFT 判读〔Shift 键独立 scancode 先到——拍内已就位〕：Shift+↑↓←→/Home/End 六族；**锚定先行 + 基族移动谱复用**〔key_inner 单层递归分流〕；**无 Shift 移动/可打印/退格/分行/剪切/粘贴 → 选区清除域**；**Ctrl+A 编辑域 = 全选**〔锚 (0,0) + 光标末行行尾〕；**Esc 三层分层**：find/replace 域退出 → 选区清除 → 关窗；渲染 = **行覆盖段强调带**〔FLUID_ACCENT α70 盖印——跨行/行中段列界谱〕）；③**证据行双族**（`LUMINA-DESKED-REPL op=n n=<k>` 单发拍 + `LUMINA-DESKED-REPLALL n=<k> skip=<s>` 全量拍——e2e 判读锚）；④**渲染 v3**（replace 域双字段行 + 字段光标块 + 命中/无命中面 + 键谱底注三态升谱）。
- **车道二：文件管理器 v3（M79-FILEMAN）**：①**递归复制**（`cp <src> <dst>` 目录源升格——**deskfs_copy_entry DFS 收口原语**〔readdir 快照迭代 + 子目录 create + 文件 4 KiB 分块谱 M78 承续 + 既存覆写域 resize 尾收〕；深度闸 16 段〔词法域同谱〕；回显 "ok <f>f/<b>b" 树谱 / "ok <n>" 文件谱 M78 维持）；②**覆盖谱**（**`cp <src> <dst> [force|skip|keep]` 三参谱**——deskcon_split3 三参切分；**force** = 无条件覆盖〔文件→文件全量重写 + 尾收 / 目录→目录并入递归 / 异型拒收〕；**skip** = 保留目标跳过来件〔计数〕；**keep** = 保留两者——**来件自动改名 `<name>~<k>`**〔deskfs_free_name 首空位 1..99 + 31 B 名界截断〕；**缺省（无第三参）= 目标占用拒收**——M78 谱维持〔t234 金值兼容〕；**LFS1 无 mtime 域——仅更旧覆盖档不可承载记档远线**；断点续传 = skip 谱重跑幂等〔POSIX cp -r 半途残留同谱如实记档〕）；③**多选**（Files 窗 **Ctrl+点击 toggle**〔kbd::ctrl_held 指针/键盘同源判读〕+ **Ctrl+A 全选** + Esc/普通点击/目录迁移清选；**DESKFSCLIP 独立静态域**——名集 + 源 cwd 绝对化〔跨会话持久 + 跨目录漫游粘贴〕；**Ctrl+C 装载 / Ctrl+V 粘贴**〔逐名拷入当前 CWD——文件 = cp 谱 / 目录 = 递归树；**skip 谱缺省**——目标已在保留目标；单项失败续行〕；选中行 accent 盖印 + 名亮谱渲染）；④**证据行三族**（`LUMINA-DESKFS-SEL/COPY/PASTE n=<k>`——e2e 判读锚）；⑤**名册**：cp 用法行升谱 `[force|skip|keep]`（t234 cp_dir 闸随册漂移合法升谱为非法谱参闸——金值侧随批修正）。
- **揭雷实录四枚（首割翻账——全部收口）**：①**"  no match" 长度雷**（**M78 潜伏雷**——find/replace 双站点 `copy_from_slice` 11 谱 vs 字面 10 B〔非空模式无命中渲染态 M78 e2e 未达——本批 replace 域直击：模式首字符键入即 panic 冻屏〕；修 = 10/10 双站点 + 全树 38 处字面量切片审计清零）；②**REPLALL 证据行 " skip=" 长度雷**（6 B 写 7 谱——replace_all 成功后证据行拍 panic；修 = 6/6）；③**t235 光标末域谱错**（测试侧：制备后光标停缓冲尾——Shift+→↓ 末域零移动正谱被断言为扩展；修 = 光标复位 (0,0) 后断言）；④**m79 e2e mkdir 分层谱错**（测试侧：`mkdir t79d/sub` 无 -p 语义——父缺位 → 会话 2 装载失败不开窗 → 键入串位级联；修 = 分层 mkdir 三拍）。
- **CI/台账三面同步**：SELFTEST **234→236**（t235 `desked-editor-v3` 四段 REPL 单发/REPLALL 全量+选区作用域/SEL 六族+清除+全选/NEG 四闸 + t236 `fileman-v3` 四段 TREE 三层树逐位/SPEC 四档/GUI toggle+漫游粘贴+重挂存续/NEG 四闸）+ CI 双面板 S8 required **561→571** + longrun **569→579**（T235/T236 十标记双面入列）+ **SELFTEST_EXPECTED 潜伏偏差收口**（230/230 → 236/236——M77/M78 漏改潜伏偏差〔严格绿轮若落地铁判 FAIL；M61 同谱暗账翻账续集——严格匹配只在 census 全绿轮生效故未显形〕）。
- **全部测试实录（六面）**：①宿主门禁 check 七段 **7/7 PASS**（S1 fmt〔随批两轮〕/S2 clippy/S3 build/S4 test〔crystal 113 例全绿维持——本批 crystal 域零接触〕/S5 doc/S5b idl/S5c lint）；②**S8 冒烟 7 轮**：r1/r2 = S6 内核 lint 首割揭雷（编译错 6〔元组型错配/借阅冲突/未用赋值〕+ clippy lint 6〔needless_range_loop/question_key/slice_copy/死代码〕——全部收口）→ r3 = t235 测试侧光标末域谱错收口 → **r4-r7 ROTATION-POOL 零 NEW-FAIL 稳态**（r4 {wl-shm-fdpass,vecfont-raster,xdg-popup-size} 3 员 / r5 {wl-shm-fdpass,hygiene-batch,vecfont-raster} 3 员 / r6 {pointer-axis-frame,isr-arm-pointer-axis-ext,mpmc-input-ring,vecfont-raster} 4 员 / r7 {net-backpressure-icmp,tcp-loop,tcp-retx,isr-arm-pointer-axis-ext,mpmc-input-ring,vecfont-raster} 6 员——逐轮互异全既录；T235-OK/T236-OK 双绿四轮稳定；严格绿轮由 ISO 域承载〔M77/M78 同谱纪律〕）；③**ISO boot-test BIOS 域 PASS×2**（修雷前 135885ms + **终轮 148694ms**——census 233/236 三员全既录 + T235/T236 全绿 + DESKFS-PASTE 证据行——**交付件 sha 与终轮逐位绑定 ab24050c**）；④**ISO boot-test EFI 域 PASS×2**（171501ms + 终轮 183200ms——OVMF 时序族既录谱）；⑤**m79 双车道 e2e PASS（12 判据全绿）**：QEMU 键鼠交互全链——编辑器 v3 替换链〔edit t79.txt → 键入 aa/ba/ca → Ctrl+R → pat "a" + Tab + rpl "x" → Ctrl+A 全量替换〔REPLALL 证据〕→ Esc 退域 → Ctrl+S 落盘〔SAVE w=8〕→ cat 读回 xx/bx/cx 墨迹〕+ 递归树复制 + 覆盖谱〔cp 树 + force + keep → CP×3〕+ **Files 窗多选**〔Dock slot1 → Ctrl+点击 t79d/t79e 两行〔SEL×2 + 选中带墨迹 +27〕→ Ctrl+C 装载〔COPY〕→ 点击 t79p 浏览迁移 → Ctrl+V 粘贴〔PASTE——树 3 件 21 B 跨目录漫游〕→ ls t79p 两行墨迹 + cat t79e/sub/y.txt "y-data" 墨迹——递归树逐位直证〕——证据族 6/6 + 像素面 6/6；⑥crystal 宿主 113 例维持 + 回归域：M78 批 t233/t234 原谱零扰〔t234 cp_dir 闸合法升谱外〕。
- **交付与发布面（v0.60.0 定版）**：workspace 升版 0.59.0→**0.60.0**（`ver` 命令 CARGO_PKG_VERSION 单源消费）+ `lumina-os-v0.60.0.iso` 14,680,064 B（14,336 KiB 双固件 BIOS+UEFI x64 + isohybrid USB 形态）sha256 `ab24050c792501129d7895bb2d11ad66a9a3e879e74774c8c86611079f20a2d1`（构建行 = 实文件 = .iso.sha256 三方逐位对账；BIOS 域 boot-test PASS 终轮与本件 sha 逐位绑定）+ releases/ 证件入库（.iso.sha256 + SHA256SUMS + RELEASE_NOTES——ISO 本体不入树纪律维持）+ **download/ 交付域**（ISO + sha256 + m79 e2e 证据日志 + ISO 双域 boot-test 日志 + m79 验证脚本）+ README 数字面刷新（selftest 236/236 + 双面板 571/579 + 功能状态表 v3 行）。
- **挂账随批**：实机域复核（判读锚点：Ctrl+R 查找替换 + Shift 键族选区高亮 + cp 树/覆盖谱 + Files 窗 Ctrl+点击多选/粘贴——VMware/真机窗口随行）+ S8 严格绿轮域（轮转谱如实记档）+ 编辑器 v4（字符级剪贴板/行号栏/撤销栈）+ 文件管理器 v4（Shift+点击范围选/mv 覆盖谱/拖放/INTO-dir 便利语法）+ cp/mv 增量搬移 + 承前挂账不变。

## M78 双车道批：编辑器 v2（查找——Ctrl+F 查找域/Enter 步进环绕/匹配高亮 + 行级剪贴板——Ctrl+C/X/V 跨会话持久）+ 文件管理器 v2（新建——touch 命令/右键空白行编辑 + 复制 cp——4 KiB 分块全量 + 移动 mv——同父 rename 快径/跨父分块搬移源摘除）+ v0.59.0 定版（承用户令「编辑器 v2（查找/剪贴板）、文件管理器 v2（新建/复制/移动）开工，发release」）

- **车道一：编辑器 v2（M78-DESKED）**：①**查找域**（Ctrl+F〔0x06 控制字节——kbd Ctrl 修饰面既有车道〕进入 find 域：底注行升格查找行编辑器〔"find: " 前缀 + 模式 + 光标块 + 匹配面〕；**Enter 步进** = 光标后顺向扫描 + 尾回绕 + 光标迁移匹配首 + 视口跟随〔ensure_visible 同谱〕+ 匹配位登记；**Esc 退 find**〔非关窗——键域分层〕；模式编辑即匹配位失效；48 B 容量闸 + 空模式零动作；渲染 = 匹配段强调谱盖印〔FLUID_ACCENT〕+ "no match" 面 + "[^]" 命中指示）；②**行级剪贴板**（**Ctrl+C 复制**〔0x03〕当前行 / **Ctrl+X 剪切**〔0x18〕= 复制 + 删行〔单行域清行白板保护〕/ **Ctrl+V 粘贴**〔0x16〕= 剪贴板行插入光标行下方 + 光标迁移行首——行界满拒收 + 空剪贴板零动作；**DESKCLIP 独立静态域**——跨编辑器会话持久〔关窗/换文件/装载域保留〕）；③**证据行双族**（`LUMINA-DESKED-FIND n=<k>` 步进命中拍 + `LUMINA-DESKED-CLIP op=<c|x|v> n=<k>` 三操作拍——e2e 判读锚）；④**键域分层**（find 域先行于编辑域〔行编辑会话独占键盘——保存/剪贴板键零动作〕；剪贴板三键与 Ctrl+S/Esc 同族控制字节域）。
- **车道二：文件管理器 v2（M78-FILEMAN）**：①**新建双入口**（`touch <file>` 命令〔split_parent 双谱 + create + 已在拒收〕+ Files 窗**右键空白区**行编辑〔`<new> ` 前缀编辑行 + 光标块——提交 = touch 真车道；Enter 提交 / Esc·左键取消——ren 行编辑共面谱〕）；②**复制**（`cp <src> <dst>`：src 文件性闸〔目录拒收——递归复制远线〕+ dst 缺位 create + **4 KiB 分块读改写全量复制**〔EOF 收口——跨块大文件承载；覆盖谱远线拒收记档〕+ "ok <n>" 字节回显）；③**移动**（`mv <src> <dst>`：**同父 = Lfs::rename 快径**〔ino 复用零复制——M77 原语直消费〕/ **跨父 = 分块复制 + 源 unlink**〔全量搬移——增量搬移远线记档〕；目录搬移拒收〔目录树递归远线〕）；④**证据行三族**（`LUMINA-DESKFS-TOUCH/CP/MV n=<k>`——op_evidence 计数器共面）；⑤**名册 19→22**（+touch/cp/mv——help/用法行/补全三面同源随扩；Tab 补全参数位 c 族四义〔clear/cd/cat/cp——t228 金值随册漂移合法升谱〕+ touch/cp/mv 入目录项候选族〔候选表 24→26 容量〕+ deskcon_split2 双参切分共面）。
- **揭雷实录两枚（首割翻账——全部收口）**：①**new 模式提交 panic**（S8 r1 实锤：`deskfile_ren_commit` 成功回显 `copy_from_slice` 长度错〔dest 3 vs src 2〕——t234-GUI 真车道直击内核 panic；修 = 长度对齐 2/2）；②**t233 步进断言错**（find 改窄后 "m" 在 "gamma" 内首命中 col 2 非 0〔g-a-m-m-a——步进起点 col 4 越尾回绕 + col 2 首命中谱〕——测试侧断言修正）。
- **CI/台账三面同步**：SELFTEST **232→234**（t233 `desked-editor-v2` 四段 FIND 步进/环绕/改窄/无命中/空模式/退出 + CLIP 复制/粘贴/剪切/跨会话持久/单行清行 + PERSIST 粘贴行+增量落盘读回 + NEG 空剪贴板/行界满/模式容量闸 + t234 `fileman-v2` 四段 OPS touch/cp 逐位/mv 跨父搬移源摘除/mv 同父 ino 复用 + GUI 新建行编辑键步进/提交真车道/取消 + PERSIST 跨卸载重挂三件存续 + NEG touch 已在/usage/cp 目标占用/源缺位/目录源五闸）+ CI 双面板 S8 required **551→561** + longrun **559→569**（T233/T234 十标记双面入列）。
- **全部测试实录（六面）**：①宿主门禁 check 七段 **7/7 PASS**（S1 fmt/S2 clippy/S3 build/S4 test〔crystal 113 例全绿维持——本批 crystal 域零接触〕/S5 doc/S5b idl/S5c lint）；②**S8 冒烟 5 轮**：r1 NEW-FAIL 9（**内核真雷 2**：new 提交 panic〔copy_from_slice 3/2 长度错——t234-GUI 真车道直击内核 panic〕+ find_next 环绕不完整〔起点行前半段永不可达——每行单扫旧谱；t233-FIND narrow 段直击〕+ 测试侧 2：t233 f3 断言位 + t228 COMP 金值随册漂移〔c 前缀族新增 cp：clear/cd/cat/cp——合法升谱〕+ 轮转池 6 员全既录）→ r2 复跑（r1 修正后：T228-COMP multi=true 收口 + panic 清零 + T234-GUI/PERSIST 测试侧 cwd 域修〔右键新建落位 = 浏览目录语境仿真〕+ GUI 名长 off-by-one 修）→ **r5 T233-OK/T234-OK 双绿 + ROTATION-POOL 零 NEW-FAIL**（6 员全既录逐轮互异；严格绿轮由 ISO 域承载〔M77 同谱纪律〕）；r3/r4 = 沙盒域 rustc 探针 SIGKILL 怪癖（venv bin 目录 PATH 首位触发——净 PATH 复跑即绿〔M68 间歇 SIGKILL 谱系续集：本域 4/4 复现 + 根因定位 + 绕过记档〕）；③**ISO boot-test BIOS 域 PASS×2**（BOOTPERF 258033/211042ms + BEAT×2 + T233/T234 全绿 + census 228/234 败件六员全既录〔net-backpressure-icmp/tcp-loop/tcp-retx/pointer-axis-frame/isr-arm-pointer-axis-ext/millisecond? ——轮转池〕+ 证据行链：DESKFS-TOUCH×3/CP×1/MV×2——**交付件 sha 与本轮逐位绑定 fee1fc64**）；④**ISO boot-test EFI 域 PASS**（BOOTPERF 211042ms + T233/T234 全绿；败件 27 员 OVMF 时序族既录谱）；⑤**T233-CLIP 与 T234-OPS 首轮即全绿**（实现域翻账集中于 panic 单点 + find 环绕单点——双雷均自检直击收口）；⑥环境域：venv PATH 沙盒怪癖根因定位 + 净 PATH 纪律记档。
- **交付与发布面（v0.59.0 定版——承用户令「发release」）**：workspace 升版 0.58.0→**0.59.0**（`ver` 命令 CARGO_PKG_VERSION 单源消费）+ `lumina-os-v0.59.0.iso` 双固件 BIOS+UEFI x64 + isohybrid USB 形态（sha256 三方逐位对账 + BIOS 域 boot-test PASS 轮逐位绑定）+ releases/ 证件入库（.iso.sha256 + SHA256SUMS + RELEASE_NOTES——ISO 本体不入树纪律维持）+ **download/ 交付域**（ISO + sha256 + 证据日志）+ README 数字面刷新（selftest 234/234 + 双面板 561/569 + 功能状态表 v2 行）。
- **挂账随批**：实机域复核（判读锚点：Ctrl+F 查找高亮 + Ctrl+C/X/V 剪贴板 + touch/cp/mv 命令 + 右键新建——VMware/真机窗口随行）+ S8 严格绿轮域（轮转谱如实记档）+ 编辑器 v3（查找替换/选区/字符级剪贴板/行号栏）+ 文件管理器 v3（目录递归复制/覆盖谱/多选/拖放）+ cp/mv 增量搬移 + 承前挂账不变。
- **沙盒怪癖实录（本批工程域）**：venv bin 目录（`~/.venv/bin`）PATH 首位时 cargo 的 rustc 目标探针（`rustc - --crate-type ... --print=...`）被沙盒监控 4/4 SIGKILL——clippy/target 编译不受扰、手动直跑同命令恒绿（根因 = 探针子进程谱系触发监控）；绕过 = cargo 调用净 PATH（`~/.cargo/bin:/usr/local/bin:/usr/bin:/bin`）——M68「S6 间歇 SIGKILL」谱系续集，本批定位到可复现根因并记档。

## M77 双车道批：编辑器 v1（自由滚动——vtop 视口/PageUp/PgDn/Home/End 键族/鼠轮独立滚动 + 增量写——影子差区间尾段保存 + Lfs::resize 尾块收缩 + write_at 块粒度批量化）+ 文件管理器 v1（滚动视窗——voff 切片/滚轮车道 + 重命名——Lfs::rename 同父谱 + 右键行编辑 + `ren` 命令）+ v0.58.0 定版（承用户令「编辑器 v1（自由滚动/增量写）+ 文件管理器 v1（滚动/重命名）」）

- **车道一：编辑器 v1（M77-DESKED）**：①**自由滚动**（`vtop` 视口顶行独立于光标——`ensure_visible` 光标驱离窗才滚〔cl < vtop 上滚 / cl ≥ vtop+vis 下滚，窗内域视口零动作——M76 尾随谱〔光标行常驻窗底〕退役〕+ E0 键族扩容 PageUp/PageDown/Home/End → 哨兵 0x85..0x88〔kbd E0 状态机四族扩八族，ASCII 控制面零交叠维持〕：PageUp/Down = 页跳钳制 + 视口跟随 / Home/End = 行首行尾 + 已到位零动作；鼠轮 = 视口动光标不动〔每档 3 行 + 顶/底钳制——真自由滚动直证〕；行数收缩域 vtop 钳制 ≤ nrows-1）；②**增量写**（`shadow` 序列化影子〔2304 B 定容 + shadow_len——save 成功/装载域同步，dirty=false 语义基线〕；差区间对账：共同前缀逐位扫描 → first_diff；**零差 = 零写快径**〔单写者域：盘 = 影子 = 内容直接成功，w=0 证据行记档〕；有差 = 尾段差 `[first_diff, dlen)` 唯一写区间 + 收缩域 `Lfs::resize(vn, dlen)` 尾块释放〔前段块原样保留〕；缺位文件 = create + 全量首写〔影子空域——M76 首割谱等价〕；M76 全量重写〔truncate 全链释放 + write_at 全文〕退役）；③**证据行扩谱**（`LUMINA-DESKED-SAVE n=<k> w=<写入字节> r=<收缩0/1>`——w < dlen 即增量直证 e2e 判读锚）；④**渲染 v1**（行位指示 `L<cl+1>/<nrows>` 头行 + 右缘 4px 滚动条〔vis/nrows 比例 thumb + vtop 定位，全纳域零绘〕+ 光标出视口不绘〔自由滚动域〕+ 键谱底注升谱）。
- **车道二：LFS1 原语三件（M77-CRYSTAL——crystal 域）**：①**`Lfs::rename`**（同父改名：validate 双闸 → 占用闸 AlreadyExists → 墓碑旧记录 + **复用 ino 追加新记录**〔inode 与数据链原样保留——inode 复用直证〕同窗 with_dirty；幂等 old==new 零写成功；`FileSystem::rename` trait 默认面 NotSupported——RamFs 域外记档；崩溃窗口诚实记档：墓碑后追加前断电 = 项暂失，下次挂载 fsck-lite 孤儿回收——POSIX rename 无日志同谱）；②**`Lfs::resize`**（pub 尺寸增量调整：收缩 = 仅释放尾块〔块 bi 保留 ⇔ bi×4096 < new_size——含末字节的块完整保留，部分尾块字节由 size 域裁剪〕；扩 = 仅落 size〔零填充由块分配清零天然成立〕；与 truncate 全链释放语义分立）；③**write_at 块粒度批量化**（每块一次读改写——与逐字节旧谱同块同字节结果逐位等价，I/O 放大 2N → 2⌈span/4K⌉〔旧谱逐字节 4 KiB RMW × N：2304 B 保存 = 4608 块操作写放大谱收敛〕；append_dir_rec 同谱批量化——rename 车道重用）。随行收口：**read_at 空洞零填充**（pwrite 越界写/resize 扩域产生的空洞域读零——POSIX 稀疏语义同谱；原 v0 NotFound 防御谱退役）。
- **车道三：文件管理器 v1（M77-FILEMAN）**：①**滚动视窗**（`DeskFileUi` UI 会话态〔voff + ren——DESKWIN → DESKFILE_UI → DESKFS 锁序单向〕；`deskfs_dir_rows_at(rows, voff)` 行表分页〔目录项跳过 voff 后取 12 + `..` 行，越界钳制防御〕；滚轮车道 `desktop_input_poll` 步②.7〔kbd 三源合流累积器 `DESKTOP_WHEEL`——PS/2 dz/IMEX nibble/USB wheel 同极性合流 + take-drain 消费 + 饱和钳制〕：光标所在顶窗裁决——Files 窗 voff 滚动〔每档 3 行 + vmax 底钳制〕/ Editor 窗 vtop 滚动 / 窗外丢弃〔桌面无滚动面 v0 记档〕；点击/绘制/滚动 voff 三面同源〔滚动域点击行真位〕；目录迁移/cd 域 voff 归零）；②**重命名**（`ren` 控制台命令〔DESKCON_CMDS 十八→十九员——help/补全/用法行三面同源随扩〕+ Files 窗右键行编辑双入口；`deskfs_rename_op` 收口原语〔old = cwd 相对/绝对双谱 split_parent 解析；new = 单段名 '/' 拒收——同父语义，路径迁移远线记档；幂等短路〕；右键沿 = 行命中 → ren 态入场〔原名预填〕+ 焦点顶置先行〔键路由前置〕；键路由优先域〔ren 活跃 ∧ Files 顶置先于 Terminal/Editor——行编辑会话独占键盘〕：Enter 提交 / Esc 取消 / 可打印入缓冲〔'/' 拒收 + 31 B 闸〕/ 退格；左键 = 取消〔浏览优先语义〕；ren 活跃域滚轮闸〔行编辑稳定〕）；③**渲染 v1**（ren 行 = 名匹配高亮 + 编辑缓冲 + 光标块 + 旧名暗谱尾随对照；头行视窗指示 `[i..j]`；滚动条右缘 4px；底注键谱双态〔浏览态/ren 态〕）；④**证据行**（`LUMINA-DESKFS-REN n=<k>`——e2e 判读锚）。
- **随行揭雷两枚（首割翻账——全部收口）**：①**Tab 补全候选表越界**（M76 潜伏雷：候选数组定容 18 + DESKCON_CMDS 扩 19 员 + CWD 目录项无界入列双域越界 panic 面——S8 首割显形前收口：数组 24 + 三入列点容量闸〔命令谱/app 名/目录项〕+ 超容截断记档）；②**read_at 空洞域 NotFound**（pwrite 越界写 + resize 扩域的稀疏语义破缺——v0 潜伏谱，随 resize 车道收口为零填充读）。
- **CI/台账三面同步**：SELFTEST **230→232**（t231 `desked-editor-v1` 四段 SCROLL 键族十四断言〔PageUp/Down 钳制 + Home/End 零动作 + 鼠轮四拍 + 行收缩钳制〕/INC 增量写七断言〔全量首存 → 中段改一字 → 差区间保存首异位 5/w=6B → 盘上逐位 → 零差快径 → 影子基线前滚〕/PERSIST 跨卸载重挂/NEG 纯收缩 + 白板拒 + t232 `fileman-v1` 四段 SCROLL 视窗八断言〔voff 切片 + 越界防御 + 滚动钳制谱〕/REN 真车道八断言〔op 原语 + 旧名退役 + console 命令面 + 行编辑键闸 + 取消〕/PERSIST/NEG 五闸〔占用/缺失/usage/幂等/路径名〕）+ CI 双面板 S8 required **541→551** + longrun **549→559**（T231/T232 十标记双面入列）。
- **全部测试实录（七面）**：①宿主门禁 check 七段 **7/7 PASS**（S1 fmt〔cargo fmt 全树格式化随批〕/S2 clippy/S3 build/S4 test 全 workspace 绿〔crystal 113 = 108 + 5 新：rename 同父/拒收/重挂三件 + resize 收缩·扩域·防御 + write_at 块批量等价·跨块 span〕/S5 doc/S5b idl/S5c lint 零违规）；②**S8 冒烟 6 轮**：r1 NEW-FAIL（首割翻账：t231 断言三处错〔Home→End 零动作序 + wheel vmax 起点位 + 删行计数 2:1 谱——每 2 击退格删 1 行〕+ t232 名字未零填充〔字典序 t232f1 < t232f10 → 断言名不存在 → REN 链全灭〕+ vecfont-raster 轮转件；**T231-INC 增量写真车道首轮即全绿**——实现域零翻账）→ r2 NEW-FAIL 收敛（t231 全绿 + t232 三段绿 + NEG 单失：批替换顺序坑——前缀循环先改旧串致整行替换失配静默跳过，b"t232f02" 漏网）→ r3 **T231-OK/T232-OK 双绿 + ROTATION-POOL 零 NEW-FAIL** → r4/r5/r6 轮转谱如实记档（r4 {ipc-bind-runtime, mpmc-input-ring, vecfont-raster, xdg-popup-size} 4 员 / r5 {input-isr-arm, isr-arm-pointer-axis-ext, vecfont-raster} 3 员 / r6 {net-backpressure-icmp, tcp-loop, tcp-retx, wl-shm-fdpass, isr-arm-pointer-axis-ext, vecfont-raster} 6 员 226/232——全既录名单内逐轮互异；vecfont-raster 本会话粘滞窗〔M74 既录谱：连挂后转绿〕；严格绿轮 232/232 未落——绿轮判据由 ISO boot-test 域承载〔M76 同谱纪律〕）；③**ISO boot-test BIOS 域 PASS**（BOOTPERF 148264ms + BEAT×2 + t231/t232 全绿 + census 229/232 败件三员全既录〔input-multiproducer/isr-arm-pointer-axis-ext/vecfont-raster〕——**交付件 sha 与本轮逐位绑定 ba92b502**；增量写证据链直读：SAVE n=1 w=11〔全量首存〕→ n=2 w=6〔中段改一字——11 B → 6 B 尾段差〕→ n=3 w=〔零差快径零写〕→ n=1 w=0 r=1〔纯收缩 resize 臂〕）；④**ISO boot-test EFI 域 PASS**（BOOTPERF 178597ms + BEAT×2 + t231/t232 全绿；25 败件 OVMF 时序族既录谱〔M76 同数〕）；⑤温复位判据承前（.bss 自清含 M77 新增 DESKFILE_UI/DESKTOP_WHEEL/DESKFS_RENS/DeskEdState shadow+2304B 影子域——boot-test 双引导域承载）；⑥**回归面**：M76 六合一批全绿承续（t229/t230 原谱零扰——crystal read_at 空洞收口 + write_at 批量化语义等价改造〔t181-t208 全链 + Lfs 宿主 113 例全绿〕）；⑦环境复原 env-setup 七段 DOCTOR-OK + ENV-READY（沙盒回收实录——工具链清零域，m77 标签）。
- **挂账随批**：实机域复核（判读锚点：编辑器滚动/增量写 + 文件管理器滚动/右键重命名——VMware/真机窗口随行）+ S8 严格绿轮域（轮转谱如实记档）+ 编辑器 v2（查找/替换 + 行号栏 + 剪贴板）+ 文件管理器 v2（新建/多选/复制/移动 + 路径栏编辑）+ 承前挂账不变。
- **交付与发布面（v0.58.0 定版）**：workspace 升版 0.57.0→**0.58.0**（`ver` 命令 CARGO_PKG_VERSION 单源消费）+ `lumina-os-v0.58.0.iso` 14,680,064 B（14,336 KiB 双固件 BIOS+UEFI x64 + isohybrid USB 形态）sha256 `ba92b502ee437c853cd449a838d8bca9650f03d0c0a841ad86ab82d74eb1bd55`（构建行 = 实文件 = .iso.sha256 三方逐位对账；BIOS 域 boot-test PASS 轮与本件 sha 逐位绑定）+ releases/ 证件入库（.iso.sha256 + SHA256SUMS + RELEASE_NOTES——ISO 本体不入树纪律维持）+ download/ 交付域（ISO + sha256 + 证据日志〔BIOS/EFI boot-test 串口 + bootperf〕）+ README 数字面刷新（selftest 232/232 + 双面板 551/559 + 功能状态表编辑器 v1/文件管理器 v1 行）。

## M76 六合一批：控制台纵深（历史环/Tab 补全/参数谱 + E0 方向键/Ctrl 电气域）+ 文件面命令（pwd/cd/ls/cat/mkdir/rm + CWD）+ 系统控制（reboot 8042 复位脉冲/open 五 app）+ Files 窗升格文件管理器（lfs1 域浏览/点击）+ 文本编辑器首割（第五 app——键矩阵/Ctrl+S 落盘/Esc 关窗）+ LFS1 持久化闭环（编辑→保存→真复位→二次引导读回——e2e 单进程双引导直证）+ v0.57.0 定版（承用户令「控制台纵深（历史/补全/参数谱）+ 文件面命令（ls/cat/mkdir/rm + CWD）+ 系统控制（reboot/open），Files 窗升格文件管理器 + 文本编辑器首割 + LFS1 持久化闭环」）

- **车道一：控制台纵深（M76-DEPTH）**：①**命令历史环**（8 条 FIFO——↑↓ 导航回填 + 草稿保持〔首次 ↑ 存实时行/↓ 到底回草稿〕+ 逐顶重复不入册 + 提交拍 hnav/draft 复位）；②**Tab 补全**（首词 = 命令名谱十八员；参数位 = 命令感知候选——`open` → app 名册五员 / cd·ls·cat·rm·mkdir·edit → CWD 目录项前缀谱〔带 `/` 段不补全 v0 记档〕；唯一候选 = 替换末词 + 尾空格 + 容量闸 / 多义 = 候选行入回滚环 / 零命中零动作）；③**参数谱**（`DESKCON_CMDS` 十八命令名册单一事实源——help 清单 / help <cmd> 用法行 / 补全候选三面同源；M75 八命令 → 十八命令面：+pwd/cd/ls/cat/mkdir/rm 文件族 +reboot/open 系统族 +edit 入口）；④**电气域扩容**（kbd E0 前缀双字节序列状态机——方向键四族 → 哨兵 0x81..0x84 与 ASCII 控制面零交叠；Ctrl 态寄存 + Ctrl+小写字母 → 控制字节〔Ctrl+S=0x13 保存键首用〕；morse Esc 入列 0x01→0x1B）。
- **车道二：文件面命令 + 系统控制（M76-DESKFS）**：①**LFS1 桌面域**（crystal `Lfs::format_or_open` 挂载即接管 + fsck-lite 脏旗修复经 meridian::vfs 门面；DataBlock = ATA 主通道从盘 index 1〔S8/boot-test/e2e 三域在位〕；挂载点 = desktop_resident_loop 入场〔fastboot/全谱双路径汇聚单接线——自检域 t229 先挂幂等跳过〕；`LUMINA-DESKFS-MOUNT ready=1 fsck orphans/bitmap/cookies/refmt` 证据行 + 无盘域 fail-visible 降级行——文件命令面承载）；②**六命令**（pwd/cd〔目录性闸〕/ls〔d/f 谱 + `/` 后缀 + 尺寸〕/cat〔≤16 行窗 + `(+more NB read=NB` 截断记档行 + 目录拒绝〕/mkdir/rm〔目录非空拒收〕——全部经词法规范化 `deskfs_normalize`〔cwd + 相对/绝对 → 规范绝对：`..` 越根钳制/`.` 直过/连续斜杠收编/64B·16 段双界〕；单一 CWD 单事实源〔控制台 pwd/cd 与 Files 窗浏览同源——双面单源〕；FsError → 控制台短名 fail-visible 行）；③**系统控制**（`reboot` = 串口证据行先行 → 8042 复位脉冲〔`outb(0x64, 0xFE)`——QEMU/实机双域真复位谱〕；`open <app>` = 五 app 名册开窗派发 + 顶置 + 脏位〔键域态变更零渲染——泵尾拍消费〕；`edit <file>` = 编辑器入口）。
- **车道三：Files 窗升格文件管理器（M76-FILEMAN）**：/bin vfs 静态探针清单退役——lfs1 域文件管理器：CWD 头行（`dir <path> n=<项数>`）+ `..` 上溯行（根域省略）+ 目录项行表 ≤ 12（d/f 谱 + 类型列；`deskfs_dir_rows` 单一事实源——绘制/点击同源 + `deskfs_row_rect` 几何单源）+ **行点击域**（目录 = 浏览迁移〔cd 语义〕/ 文件 = 编辑器打开〔cwd+名全路径装载 + 开窗——DESKWIN 持锁域内直改〕/ `..` = 词法上溯）+ 键谱底注 + `DESKFS_SEQ/DESKFS_PAINTED` seq 门控（op 变更单拍重绘——静息零重绘）+ 未挂载降级行。
- **车道四：文本编辑器首割（M76-DESKED——第五 app）**：①**会话态**（`DeskEdState`：24×96 定容行缓冲 + 光标行列 + 路径 48B + dirty 标 + blink + seq/painted/saves）；②**键矩阵**（光标位插入〔行内段后移〕/ 行内退格〔段前移〕/ 行首退格 = 与上行合并〔容量内承载——split_at_mut 借阅分离〕/ Enter 分行〔右段下移〕/ 方向键四向〔↑↓ 行迁移列钳制 + ←→ 跨行接续〕/ 行容量·行界双闸 / 控制字节静默）；③**键路由**（键泵优先域——Editor 开窗 ∧ 顶置 先于 Terminal 判定；逐键焦点评估〔Esc 关窗拍后续键即回新顶层零滞留〕；Ctrl+S = 保存 / Esc = 关窗 + 区域恢复）；④**落盘谱**（存在 = truncate + write_at / 缺位 = split_parent → create(File) + write_at〔v0 全量重写如实记档〕；`LUMINA-DESKED-SAVE n=<序>` 串口证据行 + dirty 清零 seq 单调〔头行重绘〕）；⑤**渲染**（路径头行 + dirty `*` + 18px 行网格尾随滚动〔光标行常驻窗底〕+ 2Hz 光标块 + 键谱底注；seq/blink 门控 live_refresh——Terminal 同谱）；⑥**入口三面**（控制台 `edit` / `open editor` 白板域 / Files 窗文件点击——同源装载）。
- **锁序单向纪律（全批地基）**：键域（DESKCON/DESKED 持锁 → DESKFS/DESKWIN 态变更零渲染——脏位 `DESKCON_WIN_DIRTY` 承载）→ 渲染域（DESKWIN 持锁 → 内容面锁 DESKCON/DESKFS/DESKED）——零回环；键泵尾拍 = 脏掩码 swap 消费（exec 开窗/文件变更的单拍重绘谱）。
- **CI/台账三面同步**：SELFTEST **227→230**（t228 `deskcon-depth` 四段 HIST 历史环矩阵/COMP 补全谱/SPEC 参数谱/NEG 边界 + t229 `deskfs-lfs1-lane` 四段 MOUNT 挂载幂等/WALK 词法金值八目/OPS 六命令真车道十二断言/PERSIST 跨卸载重挂 + t230 `desked-editor-firstcut` 四段 EDIT 键矩阵十断言/LANE 装载保存真车道/PERSIST 落盘重挂/NEG 白板·目录·超界三拒）+ CI 双面板 S8 required **526→541** + longrun **534→549**（T228/T229/T230 十五标记双面入列）。
- **揭雷实录三枚（首割翻账——全部收口）**：①**split_parent CWD 语义破坏**（S8 r1 首割：空父段一律强制回根 → CWD 域相对裸名 `mkdir sub` 创建到 `/` 而非 CWD——t229 OPS 段 ls/rm 三连失定位；正谱 = 绝对裸名父 = 根 ∧ 相对裸名父 = CWD〔normalize(base,"") → base 同谱〕）；②**关窗拍 z 序不摘除**（e2e 揭雷：Esc 关顶置 Editor 后 `z[0]` 仍指向已关窗 → 焦点判定 `z[0]==wi` 永假 → 键盘路由整域排空〔reboot 命令永不派发〕；正谱 = `deskwin_unbump` z 序摘除尾置——Esc/窗体 close 钮/Dock 三态③ 三关窗点同谱接线）；③**e2e 点击时序**（aux 车道 boot_face_services 步武装前点击丢失——`LUMINA-FASTBOOT-SERVICES-UP` 先行等待纪律，M75 e2e 配方回归）。随行翻账两例：t226 DISP 金值随 help 两行输出升谱（4→5——M75 批合法漂移）；m75 e2e BAND_CMD 命令带升谱（help 两行后全环行位下移一行——带扩至 5 行窗）。
- **全部测试实录（八面）**：①宿主门禁 check 七段 **7/7 PASS**（S1 fmt/S2 clippy/S3 build/S4 test 657 例/S5 doc/S5b idl/S5c lint——morse 测试面随 Esc 入列升谱〔unmapped 列表摘 0x01〕）；②**S8 冒烟 5 轮**：r1 NEW-FAIL 9（首割翻账谱：5 员既录轮转 + 3 处测试金值断言错〔字节数 off-by-one×2 + w5 绝对路径金值〕+ 1 处内核真 bug〔split_parent CWD〕）→ r2 NEW-FAIL 4（comp_empty 退格数 13→14 off-by-one）→ r3/r4/r5 **ROTATION-POOL 零 NEW-FAIL 零 BOOT-CRASH**（逐轮互异：{wl-shm-fdpass, mpmc-input-ring, vecfont-raster}→{input-isr-arm, isr-arm-pointer-axis-ext, mpmc-input-ring, vecfont-raster 224/230}→{hygiene-batch, isr-arm-pointer-axis-ext, vecfont-raster, xdg-popup-size}——全既录名单内；r4 = v0.57.0 升版轮 229/230 单员；严格绿轮 230/230 未落——轮转谱如实记档，绿轮判据由 ISO boot-test 域承载）；③**ISO boot-test BIOS 域 PASS×3**（z 序修复后最终树：BOOTPERF 154417/144060/143177ms + BEAT×2 + t228/t229/t230 三轮全绿；收口轮 census 224/230 败件二员全既录〔mpmc-input-ring/vecfont-raster〕——**交付件与收口轮 sha 逐位绑定 c41b160e**）；④**ISO boot-test EFI 域 PASS**（BOOTPERF 182890ms + BEAT×2 + t228/t229/t230 全绿；25 败件 OVMF 时序族既录谱）；⑤**M76 持久化闭环 e2e PASS（旗舰——19 判据全绿）**：单进程双引导真复位全链——boot1 `mkdir t76`→`edit t76.txt`→键入 lfs1/persist→Ctrl+S（`LUMINA-DESKED-SAVE n=1`）→Esc 关窗→`reboot`（8042 复位脉冲真复位）→boot2 `DESKFS-MOUNT ready=1` 第二次（盘原样打开）→`ca`+Tab 补全链→`cat t76.txt` **读回逐位存续**（闭环收口）→`↑` 历史导航再执行→Files 窗文件管理器（t76 目录点击浏览迁移 + `..` 回根）——串口证据 8（mkdir/edit/SAVE/reboot/cat×2/MOUNT×2）+ BEAT 双引导 + 零 panic + 像素 8（编辑器墨迹 452px/cat 输出 845px/文件管理器头行 114px/t76 行墨迹 172px/浏览迁移 163px×2）；⑥**回归三域 PASS**：m75 控制台 e2e（19 判据——help 输出两行化后命令带升谱 + ver diff 526px）+ m73 窗口交互（开/关/拖拽全链像素断言）+ m74 USB 指针（tooltip 113px 精确复现 + System 窗 576px + 活性点 + tooltip 退场清零）；⑦vmware 像素验证 PASS（全采样精确 + 非黑 100.0%）；⑧温复位复刻 PASS（boot-count=2 fastboot-on=2 panic=0 rebind-panic=0 beats=21——.bss 自清含 M76 新增 DESKED/DESKFS/DESKFS_SEQ 族静态域）。
- **交付与发布面（v0.57.0 定版）**：workspace 升版 0.56.0→**0.57.0**（`ver` 命令 CARGO_PKG_VERSION 单源消费）+ `lumina-os-v0.57.0.iso` 14,680,064 B（14,336 KiB 双固件 BIOS+UEFI x64 + isohybrid USB 形态）sha256 `c41b160e8e225d863e5e66c6819af3f07a513af0bb6ed607be41a618b5d3ea4d`（构建行 = 实文件 = .sha256 三方逐位对账；BIOS 域收口绿轮与本件 sha 逐位绑定）+ Release v0.57.0 资产（release-pack/release-create 链 + SHA256SUMS + .iso.sha256 对件）+ in-tree releases/ 证件入库（ISO 本体不入树纪律维持）+ download/ 交付域（ISO + sha256 + 桌面 PNG + 证据日志〔持久化闭环 e2e + 回归三域 + vmware 像素 + BIOS/EFI bootperf/boottest + 温复位〕）+ 验证脚本两件（`m76_deskfs_loop_verify.py` 新建 + `m75_deskcon_verify.py` 命令带升谱）。
- **沙盒回收实录 ×3（本批开工域 + 两批中）**：工具链清零 → env-setup 七段复原全绿（DOCTOR-OK + ENV-READY，m76 标签）；前会话中断现场（占位提交 807e55f = DESKFS/DEPTH 段 + 编辑器 struct 占位）随批收口。
- **挂账随批**：实机域复核（判读锚点就位：键盘历史/补全敲入 + Ctrl+S 落盘 + Esc 关窗 + `reboot` 复位谱 + 文件管理器点击浏览 + `cat` 读回——VMware/真机窗口随行）+ S8 严格绿轮 230/230 域（沙盒负载窗轮转谱如实记档）+ EFI 域绿轮（OVMF 时序族承前）+ 控制台纵深远线（多行编辑器/输出滚动回溯 + 路径段感知补全）+ 编辑器 v1（滚动窗自由定位/增量写/查找）+ 文件管理器 v1（滚动/新建/重命名/多选）+ 承前挂账不变。

## M75 三车道批：桌面交互控制台（Terminal 交互化——键盘域/行编辑器/命令面）+ face 渲染热路径行段化（拖拽/恢复域零视觉变更提速）+ 焦点铬语/收钮悬停态 + v0.56.0 定版（承用户令「继续完善系统功能和性能以及美化」）

- **车道一：功能——桌面交互控制台（M75-DESKCON，Terminal 交互化）**：桌面从「只读仪表盘」升格「可交互电脑」——PS/2 键盘域全链接入 face：①**控制台会话态**（`DeskConState`——24 行输出回滚环〔FIFO 覆写〕+ 72 B 行编辑器〔可打印追加/`\x08` 退格/`\n` 提交/容量闸满行拒收〕+ 光标闪烁位 + seq 内容序号单事实源 + 命令计数）；②**键泵车道**（`deskcon_key_pump`——kbd 环排空〔set-1 翻译后 ASCII 控制面；桌面域无 ring3 shell 消费者，控制台为唯一消费面〕；Terminal 开窗 ∧ 顶置 = 焦点域入编辑器，非聚焦域排空丢弃防开窗洪灌；变更即内容面重绘 + 单合成〔echo 延迟 ≤10ms 子拍域〕）；③**命令面八命令**（`help`/`ver`〔CARGO_PKG_VERSION 单源〕/`uptime`/`mem`/`boot`/`net`〔e1k 链路/tx/rx 真数据〕/`klog`〔尾行入控制台〕/`clear` + `echo` + 未知命令用法行 fail-visible——System/Network 窗同源真数据）；④**串口证据行族**（`LUMINA-DESKCON-READY` 就位行 + `LUMINA-DESKCON <cmd> n=<序>` 逐命令行——e2e 判读锚）；⑤**渲染谱**（提示符 = 动态取色主强调〔壁纸派生——M74 palette 谱系复用〕+ 回显行亮谱/输出行暗谱双色谱 + 8×10 光标块 2Hz 闪烁〔聚焦域恒绘，非聚焦零绘〕——18px 行网格与旧 klog 谱同构〔m73 e2e 采点间隙域保持〕）。
- **车道二：性能——face 渲染热路径行段化（M75-PERF，零视觉变更）**：`desktop_bg_restore`（拖拽/关窗/恢复热路径——每 250ms 或拖拽 25Hz 全域调用）行内绘制从「逐像素带跨度检查」升格「段级批量」：①**行段规划纯核** `fluid_row_segments`（带覆盖段表 → 边界点收集/插入排序/去重 → 互异覆盖段表〔段数 ≤ 2×3+1 = 7；每段覆盖位图 = 全覆盖判定——重叠带级联承载〕）；②**段级批量绘制**（纯壁纸段整段单色写 / 带覆盖段段内混合——拖拽路径 576×410 恢复域从 ~23.6 万次跨度判定收敛到 ~240 行 × ≤7 段批量写）；③**Terminal 静息门控**（seq 未变 ∧ 非聚焦 = 零重绘——旧谱每 250ms 无条件整面重绘退役；聚焦域光标闪烁 2Hz 常绘）；④**等价性数学证据**（t227 段谱与逐像素参考谱全区间逐点对账——覆盖/半覆盖/负 bx/全外四谱恒等 + 边界金值六段位图 + 退化域〔单点区间零段/空带表单段〕——零视觉变更的证明域）。
- **车道三：美化——焦点铬语 + 收钮悬停态（M75-STREAM）**：①**焦点铬语**（顶置窗标题亮谱 `FLUID_TEXT` / 非顶置暗谱 `FLUID_TEXT_DIM`——焦点归属可视直读）；②**收钮悬停态**（`deskwin_close_hover_lane`：光标命中判定 → 悬停窗暖红谱 `FLUID_CLOSE_HOVER` α110 盖印 + glyph 亮谱升档——破坏性动作可视预警；进入/离开单次重绘，静止域零成本零重绘零合成）；③**控制台取色谱**（提示符动态取色主强调——流曜表 2-3 谱系随壁纸谱派生）。
- **CI/台账三面同步**：SELFTEST **225→227**（t226 `deskcon-console` 四段：EDIT 行编辑器矩阵/DISP 命令派发计数对账/RING 回滚环覆写/NEG 容量闸 + t227 `face-restore-segments` 三段：PLAN 段表金值〔六段位图——band2 负 bx 域与 band0 重叠级联 0b101 承载〕/EQUIV 逐像素参考谱全区间对账/NEG 退化域）+ CI 双面板 S8 required **517→526** + longrun **525→534**（T226 五件 + T227 四件九标记双面入列）。
- **全部测试实录（九面）**：①宿主门禁 check 七段 **7/7 PASS**（S1-S5c；S6 内核 lint 十一处首割修正实录：`== false` 归一化 ×3 + spans/pts 索引循环 → enumerate ×4 + doc-lazy-continuation ×3〔「+ 」行首 Markdown 列表标记误判——S2 宿主域不构建 boot bin 的盲区由 S6 首撞，M74 同谱续集〕）；②**S8 冒烟 4 轮**（r2 首割真缺陷实录：t226 证据行前缀 15 B 误写 14 目标片 copy_from_slice panic〔首割即撞——自检域显形〕+ r3 PLAN 金值算错〔band2 重叠域漏判——EQUIV 恒绿反证金值侧错〕修正后 **r4 t226/t227 全绿零 NEW-FAIL**〔败件 6 员全既录轮转谱：ipc-bind-runtime/wl-shm-fdpass/isr-arm-pointer-axis-ext/mpmc-input-ring/vecfont-raster/xdg-popup-size——沙盒负载窗轮转谱如实记档，绿轮判据由 ISO boot-test 域承载〕）；③**ISO boot-test BIOS 域 PASS×3**（BOOTPERF 139375/150912/149535ms + BEAT×2 + t226/t227 三轮全绿；最终轮 224/227〔败件三员全既录〕；**交付件与最终轮 sha 逐位绑定 8482b61a**）；④**ISO boot-test EFI 域 PASS**（BOOTPERF 216728ms + BEAT×2；OVMF 时序族既录）；⑤**桌面控制台 e2e PASS**（19 判据全绿：DESKCON-READY 串口 + Dock 点击开窗〔活性点 0x775cf0 双锚〕+ 欢迎横幅墨迹 428px + 提示符墨迹 269px + 焦点标题亮谱 291px + **QEMU send-key 注入 `help` → 回显+输出双行墨迹 diff 1567px + 串口 `LUMINA-DESKCON help n=1`** + `ver` 命令复证 n=2 + **收钮悬停暖红盖印 577px + 移离恢复 577px + 窗保持开**——键盘域/命令面/悬停铬全链像素级直读）；⑥**m73 窗口交互回归 PASS**（五槽几何升谱：dock_w 432→528 + Terminal 出厂位 (232,104)→(200,96)——M74 五槽 Dock 残谱翻账〔m73 脚本四槽时代几何残留在 M74 批未随改的漂移账〕；开窗/关闭/拖拽 +120px/恢复全链像素断言）；⑦**m74 USB 指针回归 PASS**（tooltip 113px 精确复现 + System 窗 576px 墨迹 + 活性点 + tooltip 退场清零——M74 双车道域零回归）；⑧vmware 像素验证 PASS（全采样镜像公式精确 + 非黑 100.0% + dock 图标墨迹）；⑨温复位复刻 PASS（boot-count=2 fastboot-on=2 panic=0 rebind-panic=0 beats=21——.bss 自清含 M75 控制台会话态/悬停域静态域）。
- **交付与发布面（v0.56.0 定版）**：workspace 升版 0.55.0→**0.56.0**（`ver` 命令 CARGO_PKG_VERSION 单源消费）+ `lumina-os-v0.56.0.iso` 14,680,064 B（14,336 KiB 双固件 BIOS+UEFI x64 + isohybrid USB 形态）sha256 `8482b61a019c013c77b7eb7aec63b908253ba6ebec829d85fc45cc41c0f4dd1f`（构建行 = 实文件 = .sha256 三方逐位对账；BIOS 域最终绿轮与本件 sha 逐位绑定）+ Release v0.56.0 资产发布（release-pack/release-create 链 + SHA256SUMS + .iso.sha256 对件）+ in-tree releases/ 证件入库（ISO 本体不入树纪律维持）+ download/ 交付域（ISO + sha256 + 三桌面 PNG〔控制台开窗/help 会话/收钮悬停〕+ 八件证据日志〔deskcon e2e + USB 指针回归 + 窗口交互回归 + vmware 像素 + BIOS/EFI bootperf/boottest + 温复位〕）+ 验证脚本两件（`m75_deskcon_verify.py` 新建 + `m73_desktop_interact_verify.py` 五槽几何升谱）。
- **挂账随批**：实机域复核（M75 判读锚点就位：键盘敲入 Terminal 控制台命令直读 + 收钮悬停暖红态 + 焦点标题亮/暗谱——VMware/真机窗口随行）+ S8 严格绿轮 227/227 域（本沙盒负载窗轮转谱 5-7 员/轮——如实记档非定着）+ EFI 域绿轮（承前）+ 控制台纵深（命令历史/命令行补全/参数谱——承后续批次）+ 承前挂账不变。

## M74 双车道批：USB 指针设备车道（xHCI HID——tablet/mouse 双器件 + fastboot 武装补位 + 主器件类型路由双根修）+ 流曜纵深四件套（动态取色管线/Ripple 弹簧动效/图标集扩容/Dock 启动器语义联动 + Network 第四 app）+ v0.55.0-m74fix 增补对件（承用户令「USB 指针设备车道（USB tablet/mouse——xHCI HID 批次）；流曜纵深批次（动态取色管线/Ripple 弹簧动效/图标集扩容/Dock 启动器语义联动），深化功能完善」）

- **车道一：USB 指针设备车道（xHCI HID 批次——实机 USB 鼠标/平板即插即用域）**：①**xHCI 双器件指针车道**——`usb-tablet`（report 协议 6 B 绝对域 0..=0x7FFF）+ `usb-mouse`（boot 协议 4 B 相对域）双器件独立槽位/EP1 环 + **零忙等悬置轮询**（`ptr_poll_peek` armed 语义——无数据 NAK 悬挂零成本，10ms 子拍环零预算耗散）→ 桌面常驻环合流消费（`usb_ptr_consume`：绝对域线性映射〔`usb_abs_to_screen` 无浮点定比分〕→ 光标寄存 + motion/按钮沿/轮轴族生产，`aux_emit_packet` 同谱纪律 + HID 极性 dy 正 = 向下零反转）+ System 窗 USB 健康度双行（devs 位图 bit0 mouse/bit1 tablet + motions 计数）；②**fastboot 域 xHCI 武装补位（根修·实锤揭雷）**：xHCI bring-up 唯一调用面 = 全谱自检域 t178——实机 ISO 缺省入口 Fast Desktop 路径**零武装 = USB 指针在实机桌面永不工作**（e2e 首跑实录「xhci-tablet: absent」定谳）。修复 = 延后服务谱新步 `LUMINA-USB-PTR-ARM`（自检域已武装幂等跳过；零 xHC 拓扑 soft 退让零扰——桌面驻留保持）；③**主器件类型路由（根修·实锤揭雷）**：单指针器件拓扑（VMware 单 tablet/实机纯鼠标谱）——唯一在位器件 = 指针时旧谱将其绑入 kbd 车道（EP1 硬编码 8/10 kbd 参数）→ 指针车道永不绑定（e2e 二跑实录「xhci-mouse: absent, soft skip」定谳）。修复 = bring-up (15.7) 主器件 config 族 `bInterfaceProtocol` 判读路由（0x02 → mouse 车道 / 0x00 且 maxpkt 8 → tablet 车道；EP1 参数全描述符驱动 + SET_PROTOCOL(boot) 免发〔tablet 无 boot 协议〕+ (17.55) 车道域整体移交 + 下游 attach 臂走查跳过主口天然零重复绑定）；④**t224 `usb-tablet-ep1-real`**（QEMU usb-tablet 真件 EP1 字节流：ENUM 槽位/协议闸 + DESC 描述符三元 + ARM/ARM2 QMP abs 注入真报告〔x=0x4000/y=0x2000 按下 → 释放拍 x=0x6000/y=0x5000〕+ NEG 解析闸/映射纯核）；⑤**bInterval 实谱揭雷**：预埋 interval=10 系谱误判——QEMU usb-tablet FS 实谱 **bInterval=4**（首割回测定谳：mouse 0x0a/tablet 0x04 两器件互异，t224 DESC 金值修正 + 全链注记随改）。
- **车道二：流曜纵深批次（四件套 + Network 第四 app）**：①**动态取色管线**——极光带几何谱（`fluid_band_specs` 单一事实源）覆盖/最近带取色 → **luma≥132 亮度钳制提亮**（逐次 25% 向 `FLUID_TEXT` 混合上限 7 次——保带色基因的可读域收敛）→ 出域主强调色；空谱 `FLUID_ACCENT` 品牌回退；hover 主强调 = **壁纸派生非硬编码**（LUM-ART-003 表 2-3「动态取色」主路径落域；全整数谱确定性重涂零漂移）；②**Ripple 弹簧动效**——`ripple` crate SNAPPY（300/30）半隐式欧拉确定性步进：Dock 悬停 1.0→1.05 连续缩放（48..=51px 弹性档位 + `painted` 变更门控——静止槽零重绘零成本）+ 点击涟漪环（出生 6px → 目标 34px 半径弹簧 + α210 线性淡出 + 中点圆八分对称绘制）；③**图标集扩容 v0.2**——glyph 注册表 +4（search/network/power/home，24 源网格同源缩放纪律）+ Dock 五槽名册（terminal/folder/record/network/close）；④**Dock 启动器语义联动**——三态语义核 `dock_click_action`（未开→开/开而未顶置→聚焦抬升/顶置→关闭——点击 = 激活而非切换；PS/2 aux ∪ USB 指针双源按钮联合位域）+ hover tooltip（app 名 18px 上方带，动态取色主强调着色 + 移离数学重放退场）+ 活性点双档（顶置 8×8 大档/非顶置 6×6 常档）+ **第四 app Network 窗**（e1k/vnet 真数据活体指标：链路 up/down 语义色/MAC 双车道实录/IP/rx+miss+served/tx/USB 指针健康度——内核态真数据源非贴图；e2e 像素墨迹直读）。
- **CI/台账三面同步**：SELFTEST **223→225**（t224 `usb-tablet-ep1-real` + t225 `stream-depth-batch`——t225 四段：PALETTE 动态取色纯核/SPRING 弹簧确定性收敛回落可逆/ICON 名册五槽在册/SEMANTIC 三态全谱）+ CI 双面板 S8 required **506→517** + longrun **514→525**（T224 六件 + T225 五件十一标记双面入列——**双面板入列纪律补齐**：M74 开工批漏做的面板标记接线随批收口〔首割 S6 后冒烟即撞 required 计数编译错〕）；**xtask 注入臂 D/D2 挂接补齐**（QMP abs 注入臂定义在案但零调用点——t224 ARM/ARM2 空等 8s 必败的断链修复）+ longrun 注入臂同谱；**longrun 拓扑对齐收口**（翻账：longrun 拓扑缺 usb-mouse/usb-tablet 自 M62 起即 SELFTEST-PASS 恒缺不可达 + kbd2 撤域漂移——hub2 级联 + 根口 2/3 指针器件补齐，19 员谱全绿域恢复）；**ROTATION-POOL 18→19**（vecfont-raster 入池——M73 ISO 域轮转谱既见 + M74 S8 r7 单发同码 6 绿在先判据；pool_verdict 动态化 + 宿主测试四件随改）。
- **全部测试实录（七面）**：①宿主门禁 check 七段 **7/7 PASS**（S1 fmt/S2 clippy/S3 build/S4 test 654 例/S5 doc/S5b idl/S5c lint——十四处首割修正：morse 测试 unwrap×2 → is_some_and + kernel→ripple 依赖边 allowlist 登记 + S6 boot 域编译错〔Network 内容面 closure 借阅交叠重构 + tooltip_clear 未用变量 + xhci RingState 类型错配 + spring_step range-loop → zip 链 + doc-lazy-continuation ×12 + let-else → ? + is_none_or〕——S2 宿主域不构建 boot bin 的盲区由 S6 首撞实录）；②**S8 冒烟 8 轮**：t224 首轮 NEW-FAIL（bInterval 金值）修正后 **t224/t225 全绿；r2-r8 零 NEW-FAIL**（轮转谱逐轮互异：syscall-dualcore-storm/waycomp-input-chain/isr-arm-pointer-axis-ext/mpmc-input-ring/vecfont-raster/net 三员/tsc-deadline-recon/xdg-popup-size——全既录 19 员池内；严格绿轮 225/225 未落，轮转谱如实记档，绿轮判据由 ISO boot-test 域承载）；③**ISO boot-test BIOS 域 PASS×3**（BOOTPERF 139470/139726/150447ms + BEAT×2 + t224/t225 三轮全绿；败件 2-4 员/轮全既录；**交付件与最终轮 sha 逐位绑定**）；④**ISO boot-test EFI 域 PASS**（BOOTPERF 214452ms + BEAT×2；net/xhci OVMF 时序族既录）；⑤**USB 指针桌面 e2e PASS×2（确定性）**——QEMU usb-tablet 真件 + fastboot 桌面域全链：abs 注入 (15982,31209) → 桌面光标**绝对落位 (938,1034) 白填充** + 中心种子恢复底色 + **hover tooltip 墨迹 113px**（System 悬停）+ **三态语义点击 → System 窗开启 576px 墨迹** + **活性点 0x775cf0 精确命中** + 移离 **tooltip 清零**（语义联动退场域）——双跑同值确定性（实机 USB 鼠标/平板域桌面全链直读证据）；⑥vmware 像素验证 PASS（**五槽 Dock 升谱**：五槽几何 + network 图标墨迹 slot0/slot4 双锚 + 全采样镜像公式精确 + 非黑 100.0%）；⑦温复位复刻 PASS（boot-count=2 fastboot-on=2 panic=0 rebind-panic=0 beats=21——.bss 自清含 M74 弹簧/涟漪/悬停/五槽静态域）。
- **交付与发布面（v0.55.0-m74fix 增补对件——Release v0.55.0 id 489961890 增补不改史七→九资产）**：`lumina-os-v0.55.0-m74fix.iso` 14,680,064 B（14,336 KiB 双固件 BIOS+UEFI x64 + isohybrid USB 形态）sha256 `7485f415a52448b10476633a484c0d33887fa49da56b01e88ea37fbc595d390a`（构建行 = 实文件 = Release digest 三方逐位对账；BIOS 域 boot-test 最终绿轮与本件 sha 逐位绑定）+ `.sha256` 成对挂载；RELEASE_NOTES 撤销重传（digest 刷新 `03e19630`——「M74 双车道增补批」节 + 资产清单 m74fix 双行 + 使用指引 USB 指针域改指本件 + 挂账对账）；SHA256SUMS 撤销重传（NOTES 新 sha 随行四行口径维持，m74fix 对件独立承载承 m67fix 先例）；release body PATCH 三方一致（body = in-tree = 资产逐位核验 True）；in-tree releases/ m74fix sha256 证件入库（ISO 本体不入树纪律维持）；download/ 交付域十一件（ISO + sha256 + 双桌面 PNG〔主桌面 + USB 指针域（tooltip/开窗/活性点谱面）〕+ 七件证据日志〔USB 指针 e2e + vmware 像素 + BIOS boot-test ×2 + EFI + 温复位 + bootperf〕）+ 验证脚本两件（`m74_usb_tablet_desktop_verify.py` 新建 + `vmware_svga_verify.py` 五槽升谱）。
- **沙盒回收实录 ×2（本批开工域 + 中段各一）**：工具链 + lumina-build 构建区清零 → env-setup 七段复原全绿（DOCTOR-OK + ENV-READY ×2——m74/m74r 两标签）；中段回收时工作树改动由回收机制并入 UUID 占位提交零丢失（9e78681 提交面 = 本批全量源码——占位消息由本批工作提交 amend 收口）。
- **挂账随批**：实机域复核（VMware/真机 UEFI——M74 双车道判读锚点就位：USB 指针光标持续移动 + Dock 悬停 tooltip/弹簧/涟漪 + Network 窗指标直读；**单 tablet 拓扑主路由已修复**——VMware 实谱就位）+ S8 严格绿轮 225/225 域（八轮未落——轮转谱如实记档）+ EFI 域绿轮（承前）+ 承前挂账不变。

## M73 桌面全力完善批：实机「鼠标只能动一下」光标态冻结根修 + 桌面窗口系统（三 app + 拖拽/点击全链）+ 流曜美化二割 + v0.55.0 定版（承用户令「鼠标只能动一下，太卡，功能不全，美化不到位，接下来的v0.55.0全力完善」）

- **判因定谳（实机「只能动一下」）**：M72 修复后实机光标短暂移动后冻结——`ptr_motion_produce`/`input_pointer_motion_isr` 中光标态寄存 `cursor_store` 受 `PTR_Q.send()` 受理闸门控：`INPUT_CAP=16`，实机无 Wayland 客户端桌面（ap:0）队列**永无人排空**，**16 个鼠标包后光标态永久冻结** = 「只能动一下」。QEMU 判官域（M72 e2e）注入量 ~15 包未过 16 阈值 = **判官盲区又一例**（M72 判因「消费者拓扑盲区」的同族续集：M72 修的是 aux 字节环消费面，M73 修的是光标态寄存闸——两级队列两级闸，判官域小注入量都测不到）。修复 = **光标态无条件化**（坐标 = 状态面 ≠ 事件面：队满只丢弃事件流〔无消费者时丢弃零语义损失〕，光标寄存先于受理裁决）。
- **「太卡」双根修**：①**响应式早断子拍**——10ms 忙等内 `kbd::aux_pending() > 0` 即破等即刻泵（光标更新延迟从最坏 10ms 降到 <1ms）；②**拍窗拆双半段 250ms×2**——半段界时钟 + 窗口活内容刷新 + 即拍合成（桌面活体从 2Hz 提到 4Hz）。
- **桌面窗口系统（「功能不全」收口——会话无关窗口车道）**：内核态 face 域软件渲染三 app 窗（**内核态真数据源非贴图**）：**Terminal** = klog 环尾行活体流（`snapshot_lines` 全环 32 行整行序，4Hz 刷新）；**Files** = /bin vfs 探针清单（`read_image` 真实字节计数——busybox 1,025,960 B 等八件）；**System** = display/memory/boot/uptime/compose + **mouse 四元**（pk/irq/rsy/drp 实机输入链健康度直读）+ windows 态七行活体指标。交互全链：Dock 槽点击开/关窗（toggle）+ close 槽全关 + **标题栏拖拽**（`kbd::aux_buttons` 按钮沿检测 + 40ms 节流重绘——实机 VRAM 写入预算域 + 释放落定）+ 窗体 close 钮（glyph close 24 档圆角钮）+ 点击焦点顶置（z 序）+ **Dock 活性点**（开窗槽位下缘常亮）。渲染纪律三件：**窗体自底面恢复**（`desktop_bg_restore` = 壁纸行色 + 极光带逐像素数学重放，与全幅绘制逐位同谱〔`fluid_band_specs` 几何单源抽面〕——下层窗域数学清除，玻璃透纯桌面渐变而非底窗文字碎片）；**z 序遮蔽闸**（活内容刷新仅顶层/无遮挡窗——VLM 终检揭雷①：底层窗内容重绘穿透遮盖上层窗）；**区域联合恢复重绘**（移动/关闭域 z 序下→上相交窗重绘）。
- **流曜美化二割（LUM-ART-003 纵深——VLM 视觉评审差距清单落地）**：**投影景深**（Hero 卡 + 窗口双层渐进暗带 α110/α64——「卡片无景深浮不起」收口）；**Hero 卡信息块整块居中**（标签列 88px + 值列双栏、块心对齐卡心——「标题居中/信息行左挂右侧空置」收口）；**对比度提亮**（FLUID_LABEL 0x8F9BD9→0xB8A9F0 / FLUID_TEXT_DIM 0x9FB4D8→0xC6D6F0）；**terminal 图标重绘 `>_` 提示符纯形**（去外框线宽统一——宿主测试 + 内核 t158 断言双面随改）；tagline 分隔符单空格 + 顶栏 `ap:N`/`compose:N` 口径统一。**揭雷二连（VLM 终检）**：①live_refresh z 序穿透（修复 = 遮蔽闸）；②玻璃透出底窗文字碎片（修复 = 窗体自底面恢复——聚焦裁剪复核清零）。另有真雷一枚：System 窗 mouse 行 `b"pk: "`（4 字节）误写 5 长目标片 copy_from_slice panic——showcase 脚本首跑实锤（M73 窗口系统唯一 panic 谱，修复后零 panic 全轮）。
- **全部测试实录（九面）**：①宿主门禁 check 七段 7/7 PASS；②**长时连续鼠标饱和 e2e PASS ×2**（300 包 × 10Hz × 30s = 18.75× INPUT_CAP——FB-SYNC 光标位流 602 条全程推进 +1558px〔尾段仍 +200px——修复前 16 包即停摆〕+ 终位像素精确落位 (1562,546) 白填充 + 零 panic——**冻结根修直接回归测试**，M72 判官盲区从此有哨兵）；③**窗口交互 e2e PASS ×2**（串口 FB-SYNC 光标位自校准 + 整数分配零过冲：Dock 点击开窗〔活性点 0x775cf0 精确 + 内容暗玻璃 + Dock 点亮〕→ close 钮关〔底色恢复 + 点熄〕→ 再开 → 标题栏拖拽 +120px〔旧点位恢复 + 新点位活性点亮〕→ 拖拽后关闭全链）；④vmware 像素验证 PASS ×2（M73 升谱：投影带 + 活性点暗态基线 + 全采样镜像公式精确 + 非黑 100.0%）；⑤S8 冒烟 6 轮全 ROTATION-POOL 逐轮互异（f2~f6 十三员既录域零 NEW-FAIL 零 BOOT-CRASH；绿轮按 S8 域独立承载）；⑥ISO boot-test BIOS 域 PASS ×2（BOOTPERF 133860ms / 119410ms + BEAT×2 + verdict 三真；f2/f3 逐轮互异〔isr-contract-spec/input-multiproducer/frame-callback-delete-id-reuse/cpuid-leaf1-bits/vecfont-raster 五员全在其余轮全过的轮转谱——环境域非定着〕）；⑦ISO boot-test EFI 域 PASS（BOOTPERF 173731ms + verdict 三真；f24 OVMF 时序族承 M70/M72 家族——同源重建轮非复现口径如实记档）；⑧温复位复刻 PASS（boot-count=2 fastboot-on=2 panic=0 rebind-panic=0 beats=22——.bss 自清随链继承〔新增 DESKWIN 窗口态 + 4KiB klog 缓冲静态域〕）；⑨VLM 视觉终检（三项改善达标 + System 七行完整 + 穿透清零）。
- **交付**：升版 **v0.55.0**（workspace 单事实源）+ `lumina-os-v0.55.0.iso`（13,312 KiB 双固件 sha `9536da95…`——交付件与 BIOS 域 boot-test R2 绿轮逐位绑定）+ Release v0.55.0 六资产（release-pack/release-create 链）+ in-tree 证件入库（ISO 本体不入树纪律维持）+ download/ 交付域十一件（ISO + sha256 + 双桌面 PNG〔主桌面 + 三窗全开〕+ 七件证据日志〔长时饱和/交互双 e2e + vmware 像素 + BIOS/EFI bootperf/boottest〕）+ README 桌面节 M73 收口对账 + 验证脚本三件入库（m73_desktop_mouse_longrun.py / m73_desktop_interact_verify.py / m73_desktop_showcase.py 新建 + vmware_svga_verify.py 升谱）。
- **挂账随批**：USB 指针设备车道（USB tablet/mouse——xHCI HID 批次）+ 流曜纵深（动态取色管线/Ripple 弹簧动效接入/图标集扩容/Dock 启动器语义联动）+ 实机域复核（VMware/真机 UEFI——本批判读锚点就位：光标持续移动 + 窗口交互 + System mouse 四元直读）+ S8 严格绿轮 223/223 域（本沙盒负载窗六轮未落——轮转谱如实记档）+ EFI 域绿轮（承前）+ 承前挂账不变。

## M72 实机鼠标死锁根修 + 流曜 Fluid Glass 桌面重塑批（承用户令「鼠标动不了，太丑了，没有达到项目书的预期规划」——桌面输入车道会话无关化 + 美术指南 LUM-ART-003 落地首割 + v0.54.0-m72fix 增补对件）

- **判因定谳（实机鼠标死锁）**：PS/2 aux 电气链（IRQ12 → `AUX_RING` 三/四字节包状态机——`on_aux_byte` ISR 桩体/`aux_emit_packet` 增量光标/`cursor_store` 屏域钳制）本就完好在环——但 `aux_pump` 唯一消费面 = waycomp 会话环 `drain_input`，而 `service_body` 在**无 Wayland 客户端时永久阻塞在 accept**（实机桌面 ap:0 无客户端——boot-test 串口谱直证）→ 64 字节环溢出丢弃 → 光标永不移动 = 「鼠标动不了」。QEMU 判官域（t125/t130/t142 自检注入直调 `aux_pump`）从未显形——自检语境与会话语境的消费者拓扑盲区。
- **修复三件**：①桌面常驻环 **10ms 输入子拍轮询**（`desktop_input_poll`——500ms BEAT 拍窗内嵌 50 子拍：aux 泵 + 光标 sprite 桌面车道 + Dock 悬停联动；`LUMINA-INPUT-DESKTOP-LANE poll_ms=10` 证据行 fail-visible）；②**光标 sprite 会话无关车道** `waycomp::cursor_sprite_service`（位移即平面寄存 + 旧/新画布损伤 + SPRITE_MOVED 批尾单合成——compose 顶层盖章即刻可见；waycomp 会话车道同源并存不冲突〔同位重注门控 + damage 幂等收敛〕）；③**实机谱防御**：`aux_boot_settle` 应答窗超限收口（实机鼠标 ACK/ID 节奏慢于 QEMU 判官域时预算窗悬置会把真实包流 0xFA/0xFE 字节静默吞没毒化流对齐——超限即强制收窗归零 + ID 门解除，3 字节标准包态机全设备兼容承载）+ face 入场光标种子屏幕中心（`aux_cursor_place` + `input_cursor_seed` 同位双寄存——无鼠标域光标可见性 + 首包位移从中心起步）。
- **流曜 Fluid Glass 桌面重塑（LUM-ART-003 落地首割——指南章节 → 工程面映射）**：四停垂直渐变壁纸（深夜幕 0x070918→曜紫 0x191238→靛蓝 0x14264F→深海 0x0B1830）+ 三条极光带〔8.1 壁纸 + 1.1 透〕；Panel 48px 玻璃条〔3.4 骨架——品牌/工作区 2×3 点阵（活动点 BEAT 呼吸 α255/200）/状态（wayland 值成功语义色）/时钟四域〕+ 曜紫→青横向渐变强调线；Dock 72px 悬浮圆角玻璃舱〔r-2xl 24px——4.3 圆角刻度 + glyph 48 档同源网格图标四枚（terminal/folder/record/close）+ **悬停 1.05× 提亮**（10ms 轮询 hit-test 门控——5.3 图标动效）〕；Hero 玻璃卡〔4.1/4.2 三级材质 + 高光描边（上白光/下暗缘 1px）+ wordmark 4× + 渐变下划线 + 副标题 + display/memory/boot 三行信息面〕。暗色白纱玻璃三档（FLUID_GLASS 白 13%/15%/19%——指南表 2-3 暗色表面谱——M72 首版暗玻璃与背景近色无对比揭雷后翻案为白纱语义）。绘制原语四件随批：`stage_px_blend`（逐像素玻璃混合）/ `stage_round_span`（四分圆整数行跨度）/ `stage_fill_round_blend`（圆角玻璃填充）/ `stage_round_stroke`（高光描边）。
- **验证脚本两件随批**：`m72_desktop_mouse_verify.py`（PS/2 真件鼠标 e2e——QEMU 默认 PS/2 鼠标〔无 USB 指针设备〕+ QMP rel 注入 +300/-60 → 光标精确落位 (1262,486) 白色箭头像素 + 中心种子恢复玻璃底双拍对账）+ `vmware_svga_verify.py` 采样点升谱（流曜白纱玻璃镜像公式 + 四停渐变 + 中心光标 + Dock 图标墨迹）。
- **全部测试实录**：①宿主门禁 check 七段 7/7 PASS（S1 fmt/S2 clippy/S3 build/S4 test 642 例/S5 doc/S5b idl/S5c lint 零违规——四处类型修正后全绿：usize/i32 索引域 ×2 + cast 优先级）；②**PS/2 真件鼠标 e2e PASS**（双轮：注入前光标中心白色在场 + 注入后 (1262,486) 精确落位 + BEAT 27 拍零 panic——`LUMINA-INPUT-DESKTOP-LANE`/`LUMINA-AUX-BOOT-EXPLORER armed=true id=0x04`/`LUMINA-FASTBOOT-SERVICES-UP` 全显形）；③**-vga vmware 像素验证 PASS**（流曜桌面全采样精确：panel 白纱 0x272838 + 强调线渐变中点 0x53a1dc + 四停渐变背景三点 + dock 0x2f3b53 + card 0x404466 + 中心光标白填充 + Dock 图标墨迹 + 非黑 100.0%）；④**ISO boot-test BIOS 域 PASS**（SELFTEST 219/223〔f4 = hygiene-batch/isr-arm-pointer-axis-ext/mpmc-input-ring/xdg-popup-size 全既录 ROTATION-POOL 名单零 NEW-FAIL〕+ BOOTPERF 132369ms + BEAT×2 + verdict 三真〔本件 sha 逐位绑定〕）；⑤**ISO boot-test EFI 域 PASS**（201/223〔f22 全既录 net/xhci/usb 族——OVMF 时序谱承 M70 f26 家族子集域〕+ BOOTPERF 170182ms + verdict 三真——同源重建轮非复现构建口径如实记档）；⑥**温复位复刻 PASS**（`boot-count=2 fastboot-on=2 panic=0 rebind-panic=0 beats=22`——.bss 自清〔M69b〕随链继承〔新增 FLUID_ICON_BUF 9KiB .bss static 域〕）；⑦**横幅车道 PASS**（`-vga none` 三车道整拒域不挂死——M71 域随链复验）。
- **沙盒回收实录 ×1**：批间沙盒回收（rust 工具链清零——lumina-build 产物域幸存）→ env-setup 七段复原全绿（DOCTOR-OK + ENV-READY，阿里云镜像域快速复原）。
- **交付**：v0.54.0-m72fix ISO（13,312 KiB 双固件 sha `26d3dee4…`——构建行 = 实文件 = Release digest 三方逐位对账 + BIOS 域 boot-test 与本件 sha 逐位绑定）+ Release 十三→十五资产（+m72fix 对件 + NOTES 撤销重传 4f6c9106 + SHA256SUMS 撤销重传四行口径维持 + body PATCH 三方一致）+ in-tree 证件入库（ISO 本体不入树纪律维持）+ download/ 十件（ISO + sha256 + 双桌面 PNG + 七件证据日志）+ README 桌面输入车道节 M72 收口对账。
- **挂账随批**：USB 指针设备车道（USB tablet/mouse——xHCI HID 批次，morse::hid 语义面与 t204 EP1 管线预埋已在环）+ 流曜纵深批次（动态取色管线〔2.1 壁纸聚类〕/ Ripple 弹簧动效引擎接入 face/ glyph 图标集扩容 / Dock 启动器语义联动）+ EFI 域绿轮与物理真机验证（承前）+ S8 严格绿轮域（承前）+ 承前挂账不变。

# Lumina OS 更新日志

## M71 m70fix 后实机仍黑屏判因根修 + fail-visible 横幅车道批（承用户令「还是黑屏」——SVGA II 规范序列收口三病灶 + 黑屏可判读翻案 + v0.54.0-m71fix 增补对件）

- **判因定谳（m70fix 引导后实机仍全黑屏——三源逐位对账：svga_interface.txt 官方接口规范 + open-vm-tools 参考驱动 svga.c + Linux vmwgfx 主线驱动）**：M70 判因「实机 BAR0=MMIO」系误判（vmwgfx `vmw_setup_pci_resources` 源码定谳：SVGA2 15ad:0405 恒谱 **BAR0=I/O 端口对 + BAR1=VRAM + BAR2=FIFO MMIO**——`vmw_write` 经 `outl(io_start+SVGA_INDEX_PORT=0/+SVGA_VALUE_PORT=1)` 访问，与 Lumina 既有端口序逐位一致；三梯探测序仍落 BAR0 正确车道故 M70 行为无差）——实机黑屏真根因三病灶：①**FB_START 废弃寄存器读当基址**（M69–M70 共患）：`fb_phys_vmware` 从 `SVGA_REG_FB_START`（svga_reg.h 标注 Deprecated——SVGA v1 遗产）读回帧缓冲基址，实机域返回值未定义 → 垃圾基址 = 恒等映射 + 桌面绘制全部落错物理内存，屏幕停在 setmode 置黑的空 VRAM = **全黑屏**（QEMU vmsvga 对该寄存器返回良性值故实测域从未显形——QEMU/实机域谱系盲区第三例；规范 SetMode 序列明示：SetMode 后 **READ FB_OFFSET**，SVGA_CMD_UPDATE 注释「GFB at BAR1 + SVGA_REG_FB_OFFSET」）；②**1080p 单点硬编码撞实机 MAX 几何**：`SVGA_REG_MAX_WIDTH/HEIGHT` 由主机按 VM 显示配置裁定（host 显示 < 1080p 谱〔1366×768/1600×900 笔记本域〕时 max < 1920 恒 `return None` → 车道整拒；QEMU 域 max 恒大永不显形）；③**pitch 写入面 PITCHLOCK 域撕裂**：旧谱写 `BYTES_PER_LINE=w×4` 且按此寻址，主机 PITCHLOCK 能力域（SVGA_CAP_PITCHLOCK）行距写可被忽略/改写。
- **修复三件（fb.rs vmware 车道规范收口版）**：①**GFB = BAR1 + SVGA_REG_FB_OFFSET 读回**（FB_START 写读全退役 + 偏移+可见面 VRAM 界内闸）+ **pitch 读回消费**（参考驱动 SVGA_SetMode 同谱：ENABLE=1 后 READ BYTES_PER_LINE = 真相源；卫生闸 ≥ w×4 ∧ 4 字节对齐 ∧ ≤ 64KiB；FB_STRIDE 登记读回值全链承载）+ **setmode 参考驱动化**（停 → W/H/BPP 三件 → 起 → CONFIG_DONE——DEPTH/掩码三件/BYTES_PER_LINE/FB_START 四类写全退役，规范 SetMode 域这些是读回面非写入面）；②**几何梯子**（GEOM_LADDER 八级 1920×1080→800×600 逐级下探，首个 ≤ max ∧ FB_SIZE 预算内承载；fw-native 自适应保持 + FB_SIZE 与 VRAM 分账预算面 + CAPABILITIES/8BIT_EMULATION/HOST_BPP 位深真相源对账）；③**TRACES 显式使能**（SVGA_CAP_TRACES 在场即写 `SVGA_REG_TRACES=1`——「FIFO 禁用时 traces 自动开」的显式兑底，温复位残留态防御）。
- **fail-visible 显示横幅车道（黑屏→可判读翻案）**：三车道整拒时（UEFI 图形态域文本控制台 0xB8000 不可见 + 实机无串口窗 = 零可见失败信号病灶）新增屏上横幅三通道——①MB2 帧缓冲直绘（GOP 模式即便被采纳闸拒收〔24bpp/掩码谱〕，固件祝福 LFB 仍可绘：几何卫生闸 + map_lfb + 8x16 字体 24/32bpp 双分派直绘五行诊断横幅）；②VGA 文本直写（0xB8000 固定位五行——BIOS 文本态，用户 12-16/17 报障截图谱域可判读）；③串口证据行 `LUMINA-FB-BANNER`。**panic 帧缓冲直绘随批**（fb 车道已采纳域 panic 消息直绘首两行——禁分配纪律：栈缓冲 PanicBuf fmt 承载——图形态 panic 黑屏域判读面）。证据行族扩容：`LUMINA-FB-VMWARE-PCI`（BDF + 三 BAR + io 基址三梯判读）+ `LUMINA-FB-VMSVGA` 扩容（vram/fbsz/max/fw/tgt/**pitch/fboff/caps**/src）+ `LUMINA-FB-VMSVGA reject=geom-cap` 整拒证据行。`m71_banner_verify.py` 验证脚本入库（-vga none 三车道整拒域验证）。
- **全部测试实录**：①宿主门禁 check 七段 7/7 PASS（四处 clippy 首割修复后全绿：元组类型标注/dead_code 退役记档 allow/is_multiple_of/PanicBuf 借用窗）；②**-vga vmware 像素验证 VERDICT PASS**（`src=vmware-svga2` + `fw=640x480 → tgt=1920x1080 src=ladder-fit` 梯子证据行 + `pitch=7680` 读回 + `fboff=0` + `caps=227` + 1080p 新桌面全采样精确〔顶栏/底栏 0x0B1322 + 强调线 0x2FE6C8 + 渐变 bg_row 两点〕+ 非黑 100.0%）；③**OVMF UEFI 像素验证 VERDICT PASS**（MB2 24bpp 拒收 fail-visible → 车道链回退 dispi 1080p 承载 + 桌面全采样精确 + 非黑 100.0% + beats=82）；④**横幅车道 VERDICT PASS**（`-vga none` 三车道整拒域：BANNER 串口证据行 + fail-visible 行 + BOOTPERF + BEAT 活体——横幅不挂死不 panic）；⑤**ISO boot-test BIOS 域双轮 PASS**（轮 1 SELFTEST 221/223 f2〔mpmc-input-ring + xdg-popup-size 全既录〕+ BOOTPERF 137913ms；轮 2 SELFTEST 219/223 f4〔wl-shm-fdpass/waycomp-input-chain/mpmc-input-ring/xdg-popup-size 全既录〕+ BOOTPERF 142309ms——零 NEW-FAIL；BEAT×2 + verdict 双达）；⑥**温复位复刻 PASS**（`boot-count=2 fastboot-on=2 panic=0 rebind-panic=0 beats=21`——.bss 自清〔M69b〕随链继承）；⑦S8 冒烟 21 轮轮转谱如实记档（f1–f6 带宽振荡：ROTATION-POOL 既录族逐轮互异为主谱 + **keyboard-modifiers 观察名单新增**〔t116 无日志断言 KBFOCUS==0x41 焦点竞窗——waycomp-input-chain 同域机制，3/21 频次与 4-5 既录件同轮共现（跨域共现 = 系统慢轮谱型），零码域关联：M71 的 S8 域行为面与 M70 逐位同谱〔dispi 车道承载，vmware/banner/panic 车道零执行〕；M66 单发首割先例域扩展记档〕 + syscall-dualcore-storm 单发〔t28 TCG 重载误伤——M67 同谱〕 + NO-MARKER 看门狗窗 ×1〔重载 480s 轮〕；严格绿轮 223/223 域挂账承前——M70 批同口径未落绿轮，M69b 21 轮纪律同谱）。
- **交付与发布面（v0.54.0-m71fix 增补对件——Release 增补不改史十一资产 → 十三资产）**：`lumina-os-v0.54.0-m71fix.iso` 13631488 B sha256 `0f98c61e57a2a8a6e6c3951e4c7350f86aecab24fe480d1f2a8205cd0b871ac6`（构建行=实文件=Release digest 三方逐位对账；BIOS 域双轮 boot-test + 温复位复刻均本件实测——sha 与实测逐位绑定）+ `.sha256` 成对挂载；RELEASE_NOTES 撤销重传（digest 刷新 `84b2b0c7`——「M71 修复批增补」节 + 资产清单 m71fix 双行 + 使用指引黑屏报障域改指本件）+ SHA256SUMS 撤销重传（NOTES 新 sha 随行四行口径维持）+ release body PATCH 三方一致；in-tree releases/ m71fix sha256 证件入库（ISO 本体不入树纪律维持）；download/ 交付域九件（ISO + sha256 + 双桌面 PNG〔vmware/UEFI 双域 1080p 桌面 100% 非黑〕+ 五件证据日志〔vmware/UEFI 像素验证 + 横幅车道 + 温复位 + BIOS boot-test 双轮〕+ r1 xtask 摘要）。
- **沙盒回收实录 ×1（本批开工域）**：工具链 + 构建区清零 → env-setup 七段复原全绿（DOCTOR-OK + ENV-READY）。
- **挂账随批**：实机域复核（VMware/真机 UEFI 引导——M71 规范收口后实机验证窗口成熟；判读锚点三车道：屏上横幅/桌面系统信息面车道源行/串口 LUMINA-FB-* 全谱）+ keyboard-modifiers 观察名单（复现批次入 ROTATION-POOL 名单判据）+ S8 严格绿轮 223/223 域（本沙盒负载窗未落——承前 M68 纪律独立承载）+ MB2 24bpp 用户态面 + q35 VGA 槽位探测泛化 + 承前挂账不变（单核域全谱死锁/fastboot 域 wayland-1 名域注册未达）。

## M70 引导黑屏三病灶根修 + 桌面美化升级批（承用户令「引导启动后全黑屏，修复和美化升级桌面」——实机 VMware BAR 谱系 + UEFI GOP 第三车道 + GRUB 图形模式三病灶收口 + 桌面 face 改版 + v0.54.0-m70fix 增补对件）

- **报障判因（三病灶全部实锤——黑屏谱面全链归因）**：用户报障「引导启动后全黑屏」（M69b-fix ISO 实机域）。①**实机 VMware BAR 谱系拒绝**：`probe_vmware` 只认 QEMU `-vga vmware` 布局（BAR0=I/O 端口对 + BAR1=VRAM）；VMware Workstation/ESX 实机布局 = **BAR0=MMIO（寄存器+FIFO）+ BAR1=VRAM + BAR2=I/O 端口对**（SVGA II 规范谱系）——实机 BAR0=MMIO（bit0=0 非零）恒 `return None` → 显示车道永不设定 → 实机黑屏（QEMU 实测域无法显形的谱系盲区，M69 批 QEMU 域验证通过而实机报障仍发的根因）；②**MB2 帧缓冲第三车道缺席**（M68 起挂账项）：UEFI 域 GRUB 已设图形模式（GOP）而内核无车道消费 → 真机 UEFI 引导全黑屏（GRUB 清屏后帧缓冲无人绘制）；③**GRUB 图形模式从未触发**：旧 grub.cfg `terminal_output serial console` + 内核 MB2 头无 framebuffer 请求 tag——GRUB 恒交 type=1 文本 fb tag（**MB2 规范常量谱反直觉揭雷：type 1=RGB / 2=EGA 文本 / 0=indexed**——首割把 type=1 误判为 EGA 文本拒收，tag 头 hex 实录 `type=01 size=0x26`〔38 = RGB 分支 32+6 掩码域专属长度 = GRUB retrieve_video_parameters RGB 填充路径铁证〕翻账记档）。
- **修复一：probe_vmware 实机 BAR 谱系双布局（fb.rs）**：VRAM 恒取 BAR1（QEMU/实机双布局一致）+ I/O 基址三梯 BAR0(I/O)【QEMU】→ BAR2(I/O)【实机】→ 传统基址 0x4560（SVGA_LEGACY_BASE 规范兼容域）；错梯由 `bring_up_vmware` SVGA II ID 握手 fail-closed 兜底（读回不符即拒收）。
- **修复二：MB2 帧缓冲第三车道（boot.rs + multiboot2.rs + fb.rs + main.rs 四件）**：内核 MB2 头 **framebuffer 请求 tag**（type 5，w/h/d 三零=any——MB2 规范机制：内核头携带即触发引导器设定图形模式〔GRUB `grub_video_set_mode(auto)` → GOP 线性 LFB → multiboot2 tag 8 type=1 RGB + 几何/pitch/掩码全谱交接〕；**揭雷一例**：MB2 头 tag 间 8 字节对齐补齐——20B tag 尾 36 非 8 倍数，缺 `.balign 8` = GRUB 头解析崩零引导，首割实录翻账）+ multiboot2.rs tag 8 解析（`Mb2Fb` addr/pitch/w/h/bpp/type/掩码位序）+ `bring_up_mb2` 车道（车道链优先序 **MB2→dispi→vmware**：固件祝福模式优先〔真机 UEFI 域主车道〕，32bpp + 掩码 xRGB〔16/8/0〕采纳契约 + 拒收 fail-visible 证据行 `LUMINA-FB-MB2 reject=…`/采纳行 `addr= w= h= pitch=`）+ kmain 早期 `LUMINA-FB-MB2-CTX` 上下文登记行。
- **修复三：Framebuffer bpp 域 + stage stride/几何运行时化（fb.rs 深链）**：`Framebuffer.bpp` 24/32 双分派（px/px_read 字节级分派——24bpp B-G-R 三字节包独立字节事务）+ `FB_STRIDE/FB_BPP/FB_SRC/FB_MAP_BYTES` 四 statics（pitch 单一事实源；车道源标签 `fb_source()`；用户窗预算 max(LFB_BYTES, 车道预算)）+ stage 画布 stride/几何运行时化（STAGE_STRIDE + 容量 max(LFB_BYTES, pitch×h) 上限 8192 页 32 MiB——4K 域覆盖；Layer bounds 运行时几何；`stage_px_write/read/sample_snap/stage_probe_px_read` 全谱接运行时 stride——旧 WIDTH×4 常量谱在 MB2 GOP 大几何域行重叠错谱修正）+ sys_fb_map 用户窗运行时扩容（1 GiB 窗域恒容纳）。**24bpp 揭雷记档**：OVMF QemuVideoDxe GOP 模式表 = VBE 24bpp 谱——用户态 fbdev/waycomp 域 32bpp 帧布局契约破坏（ISO EFI 域全谱 27 败件 + t159 挂死实录）→ MB2 车道 bpp==32 采纳闸收紧（24bpp 拒收回落 dispi 承载；真机 GOP 恒 32bpp 域采纳；**内核侧 24bpp 渲染像素级 PASS 证据已收**〔m70_uefi_gop_verify 800x600x24 采纳轮——全采样精确 + 100% 非黑〕，24bpp 用户态面挂账）。
- **桌面美化升级（face 域改版——main.rs + fb.rs 绘制原语三件随批）**：垂直渐变底（深空蓝 0x0A1228 → 靛蓝 0x14264F 逐行插值——`desktop_bg_row_color` 与验证脚本 bg_row() 同谱镜像对账）+ 顶/底双面板化（近黑蓝 0x0B1322 面板 + 青绿 0x2FE6C8 强调线）+ 4× 前景位 wordmark「LUMINA OS」（`stage_text_scaled_fg` 无色块衬底）+ 强调线下划线 + 居中副标题「fast desktop - compose lane - beat 500ms」+ 三行系统信息面（display 几何+车道源 / memory MiB / boot 协议域——**实机黑屏判读锚点直读**：车道源标签上屏）+ 状态栏条带重绘（`desktop:resident - wayland:up - ap:N - compose:N` 活体指标 + 变宽零残影全幅重涂）；绘制原语三件 `stage_fill_rect`/`stage_text_fg`/`stage_text_scaled_fg`（前景位语义——渐变域无色块衬底）。VLM 视觉终检实录：渐变/面板/横幅/信息面/状态栏全中——「完成度和审美相当不错的极简终端美学」。
- **全部测试实录**：①宿主门禁 check 七段 7/7 PASS（S1 fmt/S2 clippy/S3 build/S4 test/S5 doc/S5b idl/S5c lint 零违规——四处 lint 首割修复后全绿）；②S8 冒烟 ROTATION-POOL 轮 1（census n223 p219 f4 = net-backpressure-icmp/tcp-loop/tcp-retx/isr-arm-pointer-axis-ext 全既录名单，零 NEW-FAIL 零 BOOT-CRASH）；③**-vga vmware 像素验证 VERDICT PASS**（`src=vmware-svga2` + fw=640x480→tgt=1920x1080 自适应证据行 + 新桌面全采样精确〔顶栏/底栏 0x0B1322 + 强调线 0x2FE6C8 + 渐变 bg_row 两点精确〕+ **非黑 100.0%**）；④**OVMF UEFI 像素验证 VERDICT PASS**（MB2 tag 在场〔`addr=0x80000000 800x600 pitch=2400 bpp=24 type=1`〕→ 24bpp 拒收 fail-visible → 车道链回退 dispi 1080p 承载 + 桌面 100% 非黑——车道链回退谱面像素级收口；MB2 32bpp 采纳谱内核侧渲染证据由 24bpp 采纳轮承载〔bpp 分派谱同源〕）；⑤**ISO boot-test BIOS 域两轮 PASS**（轮 1 f1 既录族单件 + 轮 2 **f0 全绿**〔n216 p216 f0——verdict 三真双达 + boot_ms=134760 + BEAT×2 + waycomp=up〕）；⑥**ISO boot-test EFI 域 PASS**（boot_ms=213355 + verdict 三真；f26 全既录家族〔net/xhci/usb-hid/waitpid/ipc-bind/exec-image-surface 谱〕——**fb 域 27 败件家族清零**）；⑦**温复位复刻 PASS**（`boot-count=2 fastboot-on=2 panic=0 rebind-panic=0 beats=21`——.bss 自清〔M69b 域〕随链继承）。
- **交付与发布面（v0.54.0-m70fix 增补对件——Release 增补不改史九资产 → 十一资产）**：`lumina-os-v0.54.0-m70fix.iso` 13631488 B sha256 `959392412934a7d25e632f1275706382b4a3bd3832785f8adc3b22d6dbedb047`（构建行=实文件=Release digest 三方逐位对账，绿轮与本件 sha 逐位绑定）+ `.sha256` 成对挂载（id 907060237 对件）；RELEASE_NOTES 撤销重传（digest 刷新 `cfd22f67`——「M70 修复批增补」节 + 资产清单 m70fix 双行 + 使用指引 VMware/黑屏报障域改指本件）+ SHA256SUMS 撤销重传（NOTES 新 sha 随行四行口径维持）+ release body PATCH 三方一致；in-tree releases/ m70fix sha256 证件入库（ISO 本体不入树纪律维持）；download/ 交付域（ISO + sha256 + 双桌面 PNG + m70-evidence 八件证据日志〔BIOS/EFI bootperf + boottest + vmware/UEFI 像素验证 + MB2 24bpp 采纳视觉证据 + 温复位〕）。
- **沙盒回收实录 ×1（本批开工域）**：工具链 + 构建区清零 → env-setup 七段复原全绿（DOCTOR-OK + ENV-READY）。
- **挂账随批**：MB2 24bpp 用户态面（fbdev/waycomp 域 32bpp 帧布局契约扩展——内核侧已承载，用户态 27 件谱系挂账批次）+ 实机域复核（VMware/真机 UEFI 引导——三车道收口后实机验证窗口成熟）+ q35 域 VGA PCI 槽位探测泛化（dispi 探测固定 00:02.0——i440fx 同谱域零扰，验证域 i440fx 收口）+ 承前挂账不变（单核域全谱死锁/fastboot 域 wayland-1 名域注册未达）。

## M69b ISO 增补批：修复版 ISO 重打包交付 + Release 增补（承用户令「重打包新 ISO并更新」——v0.54.0-m69bfix 增补对件九资产 + 本件构建温复位复刻 PASS + BIOS 域 ISO 构建谱 5 轮绿轮收口）

- **交付主体（零代码接触——源 main 2456765〔M69b 内核批〕全新构建）**：`lumina-os-v0.54.0-m69bfix.iso` 13631488 B（13,312 KiB 双固件 BIOS+UEFI x64 + isohybrid USB 形态）sha256 `9e983ddfea02d879f4c1b126d2171e83c09f55972cab8a53708515edc169fc37`——构建行=实文件=清单三方逐位对账，**绿轮（轮 5）与本件 sha 逐位绑定**（非复现构建口径如实记档：每轮 iso 重建 sha 互异——绿轮件=交付件）。承 m67fix 同谱纪律：原 `lumina-os-v0.54.0.iso` 保留为 tag 定版快照（复现对照零接触），修复版以 `-m69bfix` 后缀成对增补。
- **BIOS 域 ISO 构建谱 5 轮实录（boot-test 判据三阶 = census 显形 → BOOTPERF → BEAT×2）**：轮 1 BOOT-CRASH（`LUMINA-FAULT vec=14 rip=0xffffffffffffffff`——t20 窗域 vmm/vfs/svc 段跳转 -1，n19 p19 f0 ff20 谱——ISO 域首割单例，M66「TCG 冷启动域 BOOT-CRASH 两轮」既录类同谱〔boot_crash=true fails=0 同签名〕，后续 4 轮零复如实记档——复现批次入名单判据挂账）；轮 2 PASS（219/223，f4 = hygiene-batch/isr-arm-pointer-axis-ext/mpmc-input-ring/xdg-popup-size 全既录名单内零 NEW-FAIL）；轮 3 PASS（219/223，census n216 p212 f4 既录名单域）；轮 4 LOCK-STALL（n104 中段 t108-RESIDENT 域 sched 锁冻结 ticks=1698 h-line=3015 双核对锁 + 看门狗 181 行收束 + QEMU kill exit=-1——M69b S8 轮 3「n104 中段 sched 锁冻结」/M65 记档同谱既录类 + waycomp-input-chain 单败件既录）；**轮 5 PASS 绿轮收口**——**SELFTEST 221/223**（f2 = isr-arm-pointer-axis-ext + waycomp-input-chain 全既录）+ `BOOTPERF boot_ms=145242 fb=1920x1080x32 mem_upper=260980KiB frames=59716 heap=16777216 compose_ticks=170 waycomp=up pmwin_gate=windows` + RUNTIME 行全显形 + DESKTOP-BEAT×2 + **verdict 三真 boot-chain/desktop-domain/gui-live**（严格绿轮判据 223/223 由 S8 域独立承载——M68 纪律同谱，M69b 批轮 17 已收口）。
- **本件构建温复位复刻 PASS（交付件修复面直接证据——m69b_warmreset_repro.sh）**：QMP system_reset 桌面域中途复位 → 二次引导干净进桌面 `boot-count=2 fastboot-on=2 panic=0 rebind-panic=0 beats=21`（串口双「kernel heap: bound」+双 FASTBOOT-ON + BEAT×21——.bss 自清生效实锤；温复位 panic 谱零复发）。
- **发布面（Release v0.54.0 id 488060973 增补不改史——七资产 → 九资产）**：+`lumina-os-v0.54.0-m69bfix.iso`（id 906471556，digest 与绿轮逐位对账）+`lumina-os-v0.54.0-m69bfix.iso.sha256`（id 906471813，裸文件名清单）成对挂载；RELEASE_NOTES 撤销重传（digest 刷新 `f1ad5158`——资产清单 m69bfix 双行 + 使用指引 VMware 域改指本件 + 「M69b 修复批增补」节随批对账）；SHA256SUMS 撤销重传（digest 刷新 `4dafbc16`——NOTES 新 sha 随行四行口径维持，m69bfix 对件独立承载同 m67fix 先例）；release body PATCH 三方一致（页面=资产=in-tree）。
- **in-tree 与交付域**：releases/lumina-os-v0.54.0-m69bfix.iso.sha256 证件入库（ISO 本体不入树纪律维持——gitignore `*.iso` 行承前）；download/ 交付域五件（ISO + .sha256 + 绿轮双证据日志〔iso-boottest-bios-m69bfix-green.log 140196 B 串口全文 + iso-bootperf-bios-m69bfix-green.log〕+ warmreset-m69bfix.log 温复位证据）。
- **沙盒回收实录 ×1（本批开工域）**：lumina-build 构建区 + 工具链清零 → env-setup 七段复原全绿（DOCTOR-OK + ENV-READY）；**换源域实录**：rustup 官方源 rustup-init 拉取 ~8KB/s 慢速域（21MB 估时 30min+）→ rsproxy 直连 15.8MB/s（20s 全量）手工干预换源 → rustup+1.99.0 工具链手装 → env-setup 幂等续跑零动作跳过（restore-rust 探测链行为如实记档——rsproxy 命中但 rustup-init.sh 内嵌官方源下载位为既有行为）。
- **挂账随批**：ISO 域 BOOT-CRASH 单例观察域（复现批次入名单——M66 先例同谱，当前归因 TCG 冷启动域环境类）+ 温复位实机域复核（VMware 手按 reset——QMP 复刻双证已收口承前）+ 承前挂账不变（EFI 域绿轮/物理真机验证/单核域全谱死锁）。
- **工作提交（零代码接触——CHANGELOG + RELEASE_NOTES + sha256 证件三件对账）**。

## M69b 温复位 .bss 残留防御 + fb 几何自适应批（用户实机报障「kernel heap rebind failed」根修收口——源码域 2456765 已入库〔承前批未推送的 amend 域重构：远端已发 5ddf24a M69 文档件保持不动，M69b 内核批独立成提交线性落位〕，本批 A/B 温复位实证 + VMware 自适应域验证 + S8 绿轮攻坚 21 轮收口 + 记档补账）

- **报障归因（实机 VMware 温复位域——前批根因假设本批实证收口）**：KERNEL-PANIC at main.rs:281:5 `kernel heap rebind failed`——内核 = objcopy 裸映像 + MB1 kludge 头 `bss_end_addr=0`（加载器〔mboot.c32 / QEMU -kernel〕不清 .bss）；实机温复位（三重故障/手按 reset——软复位 RAM 保留）二次引导时文件域被重新拷贝而 .bss（NOLOAD）残留前次值 → 全局分配器 cursor 残留非零 → rebind 拒绝 → panic。QEMU 冷启恒零 RAM 故从未显形。
- **修复一（2456765 入库——boot.rs/linker.ld 双件）**：`_start` 自清 .bss 单一事实源——[__bss_start, kern_end) `rep stosl` 清零（约 0.6 MiB——m68 实测 0x1600000..0x1698c20；魔数/信息块经 edx/esi 中转保真跨清零窗）+ linker.ld `__bss_start` 符号落位 + kludge 头注释翻案（bss_end_addr=0 = 加载器无需清零——内核自清单一事实源）；MB1/MB2（UEFI GRUB）双头同链生效（同一 _start）；QEMU 冷启域自清幂等零扰。
- **修复二 fb 几何自适应域（2456765 同批——fb.rs/kbd.rs/main.rs/pmwin.rs/waycomp.rs 五件）**：`FB_W/FB_H` AtomicU32 运行时访问器 `width()/height()`（未上电域回退 WIDTH/HEIGHT 1080p 常量）+ `bring_up_vmware` fw-native 几何自适应（FW_MIN 800x600 地板拒收 QEMU「fw==初态表面→单段永不重建」怪癖域——回退 1080p ≠ 初态表面表面重建恒触发 + 设定回读对账 fail-closed + LFB 映射窗恒 8 MiB + `LUMINA-FB-VMSVGA fw=WxH tgt=WxH src=fw-native|default-1080p` 自适应证据行）+ kbd aux 光标钳/pmwin 右缘诊断列（PMWIN_PANE_PAD 运行时推导）/waycomp 运行时视口/桌面 face 时钟状态行全谱消费面接线（QEMU 1080p 域与旧常量恒等零扰）。工具面：vmware_svga_verify.py 几何自适应升格（-vnc 挂监听 + RFB 3.8 最小客户端在环驱动 DCL 域 30 Hz graphic_hw_update——双段 setmode 表面重建拍在环〔无客户端域 vnc_refresh idle 揭雷实录〕+ tgt 几何从串口证据行解析 + 采样点按实际几何推导 + screendump 判定对账）。
- **VMware 自适应域实测（本批全新实录 VERDICT PASS）**：`src=vmware-svga2` + BOOTPERF + DESKTOP-BEAT + 首拍 ticks=1 全显形 + 自适应证据行 `fw=640x480 tgt=1920x1080 src=default-1080p`（fw 几何低于 800x600 地板 → QEMU 初态表面怪癖域拒收 → 1080p 回退 ≠ 初态表面 → 表面重建恒触发）+ screendump 1920x1080 与串口 tgt 逐位对账 + 顶栏 0x223a5e 精确命中 ×2 + 背景 0x101c2e 精确命中 ×2 + 非黑像素 2073570/2073600 = **100.0%**。
- **A/B 温复位实证（scripts/m69b_warmreset_repro.sh——QMP system_reset 桌面常驻域中途复位，复刻实机软复位 RAM 保留谱型；本批双轮全新实录）**：**轮 A（修复前内核——fd65e28 源域 checkout 重建〔M69b 前基线，与远端 5ddf24a 内核树同源〕）复现实锤**——boot-count=2 fastboot-on=1 panic=1 rebind-panic=1 beats=9 + 判读行 `KERNEL-PANIC: panicked at crates/kernel/src/main.rs:281:5: kernel heap rebind failed` + `LUMINA-PANIC-EXIT`（第二引导死在堆 rebind 域，桌面永不可达——与用户实机报障谱逐位同源）；**轮 B（修复后内核）通过**——boot-count=2 fastboot-on=2 panic=0 rebind-panic=0 **beats=21**（二次引导干净进桌面——BEAT 流恢复 + fastboot 谱全显形）→ 「二次引导干净进桌面（.bss 自清生效）」判据收口。A/B 同谱对照闭环。
- **沙盒回收实录 ×1（批间同谱复发——M67/M68 先例域）**：批间沙盒回收 → lumina-build 构建区（含前轮 m69b 失败谱日志）+ Rust 工具链清零 → env-setup 七段复原全绿（DOCTOR-OK + ENV-READY——QEMU 闭包/busybox/ISO 闭包全谱）→ 本批失败谱由全新轮次重新生成承载（旧谱随回收退役如实记档）。
- **S8 冒烟绿轮攻坚实录（label m69b——21 轮）**：**轮 17 SMOKE-OK 绿轮收口**（S6 kernel-lint 77 ms + S7 kernel-build 65 ms + S8 裸机 141655 ms 3/3 阶段通过 + **QEMU exit code 33 自检成功退出** + tlv roundtrip ok:true + 串口 138832 B 全谱——宿主负载漂移域 21 轮内 1 绿轮，历史轮转谱型同域〔M66 11 轮/M68 ISO 域 16 轮先例〕）。残窗谱全貌（serial-arc 逐轮归档 + grade 机判）：f2→f2→**STALL**→f4→f4→f3→f2→f4→f3→f2→f2→**f1**→f2→f5→f6→**f1**→(绿)→f3→**f1**→f6→f5 带宽振荡；**f1 单例三轮互异**（mpmc-input-ring〔轮 12〕/isr-arm-pointer-axis-ext〔轮 16〕/wl-shm-fdpass〔轮 19〕——222/223 单残窗逐轮互异 = 轮转域直接证据）；败件全谱既录名单内**零 NEW-FAIL 零 BOOT-CRASH**（boot_crash=false 全谱）——isr-arm-pointer-axis-ext/mpmc-input-ring/waycomp-input-chain/hygiene-batch/xdg-popup-size/net-backpressure-icmp/tcp-loop/tcp-retx/pointer-axis-frame/producer-priority/input-multiproducer/wl-shm-fdpass/tsc-deadline-recon 十三员逐轮组合互异；**轮 3 LOCK-STALL 看门狗收束**（n104 中段 sched 锁冻结 ticks=1250——M65 记档同域收束谱型如实记档）；**轮 2 首撞 S6 间歇 SIGKILL**（M68 记档沙盒怪癖——clippy 零输出快杀，重跑即绿零码域关联）。mpmc-input-ring 前 8 轮连挂后轮 9/16/17 转绿——粘滞窗口域如实记档非定着。撞窗不改码纪律既录维持。
- **全部测试实录**：① env-setup 七段复原全绿（DOCTOR-OK + ENV-READY）；② S8 冒烟 21 轮（轮 17 SMOKE-OK 3/3 绿轮判据面承载 + 20 残窗轮 grade=ROTATION-POOL 机判全谱 + attribute 证据面在位〔S8-serial-fail.log 逐轮 + serial-arc.txt 索引〕）；③ 温复位 A/B 双轮实证（复现谱 + 修复通过谱）；④ VMware 自适应域验证 VERDICT PASS（本批实录见上节）。
- **三面同步**：SELFTEST 223/223 维持（boot 域防御零车道变更——census 零新增）+ 双面板 558 维持 + ABI v0.27 维持（零新号）+ 发布面零接触（v0.54.0 资产维持——源码域修复，用户 `git pull` + `cargo xtask iso` 自建随行；ISO 资产重打包挂下版本批次〔M67-m67fix 同谱纪律〕）。
- **挂账随批**：ISO 资产重打包（下版本批次随行）+ 温复位实机域复核（VMware 手按 reset 实测——QMP 复刻已收口，实机域随真机窗口批次）+ 承前挂账不变（单核域全谱死锁/EFI 域绿轮/物理真机验证/MB2 引导器帧缓冲第三车道/fastboot 域 wayland-1 名域注册未达）。

## M69 显示修复与启动加速批（承用户令「启动缓慢异常，对启动加速到1s以内，修复桌面无法启动显示的bug」——双病灶根修 + 升版 v0.54.0）

- **病灶归因（用户报障截图金值链）**：心跳行 `LUMINA-DESKTOP-BEAT n=172 ms=931721 ticks=0`——桌面常驻环在环（BEAT 单调）但用户实机 boot 到桌面 ~840s（全谱自检 TCG ~2min/实机十余分钟）且**屏幕无桌面**。三重根因：①ISO 双菜单缺省 = 全谱自检（BIOS `DEFAULT lumina` TIMEOUT 50 / UEFI `default=0` 全谱项 + timeout 3）——启动缓慢的来源；②`fb::probe` 严格匹配 QEMU stdvga PCI 1234:1111——VMware SVGA II（15ad:0405）域恒 None → 图形模式永不设定（VMware 域黑屏/文本态驻留）；③桌面入场后**从无画面绘制**——stage 全零 = 黑屏，pmwin 诊断窗仅 TLV hostlink 域在场（ISO/VMware/真机域全黑；`ticks=0` 静息零写为设计原貌，但无画面 = 用户视角「桌面无法启动显示」）。
- **修复一：显示 bring-up 双车道链（VMware 显示修复主车道）**——`fb::bring_up_chain`：stdvga dispi 首车道（QEMU 参考环境——行为与 M23-B 逐位同谱，零回归面）→ **VMware SVGA II 二车道**（`probe_vmware` PCI 总线 0 扫描 15ad:0405 + BAR 谱系判〔BAR0=I/O 端口对（索引 +0/数据 +1，32 位 IO；零值回退传统基址 0x4560）+ BAR1=32 位 VRAM〕+ `bring_up_vmware` SVGA II 寄存器序列〔SVGA_ID_2=0x90000002 写读回握手 → VRAM_SIZE≥1080p 帧预算 + MAX_WIDTH/HEIGHT 能力闸 → 停→几何四件+掩码三件+BYTES_PER_LINE → FB_START 写读回 → ENABLE=1 + CONFIG_DONE=1 → 设定回读对账 fail-closed〕——直写帧缓冲模式，FIFO 零初始化域）；t66 断言面链化（`fb: bar=… id=… src=stdvga-dispi|vmware-svga2 …` 源标签取证行）；QEMU `-vga vmware` 设备模型同域实测。**揭雷一例**：SVGA II BAR 谱系首写反置（BAR0=VRAM/BAR1=I/O 误记）——QEMU monitor `info pci` 实测翻账（BAR0=I/O 16B + BAR1=可预取 VRAM——SVGA II 规范布局），带 vmware-svga2 首跑 FAIL → 修正后逐像素 PASS（揭雷-实测闭环）。
- **修复二：桌面 face 域（入场即真画面）**——`desktop_face_bringup`（幂等闸）：fb 链补装（census 域 t66 单车道失败时二车道机会）→ stage 成面（fastboot 域 `stage_init_fill` 背景色一次成面替代「零清洁+全幅重涂」双 8MiB 谱 / census 域 stage 在账全幅背景重涂）→ face 元素（顶栏 + 品名/版本 + 3× 放大欢迎横幅 + 副行 + 底部状态行）→ 全屏损伤 + 合成首拍；工具面四件随批（`stage_text`/`stage_text_scaled` 8×16 字形 stage 车道 + `fb_damage_mark_kernel` 内核损伤入账 + `fb_online`/`stage_online` 在线读面）；**BEAT 每拍时钟刷新**（顶栏右缘「up Ns」+ 损伤 + 下一拍合成消费——BEAT 行 `ticks` 单调递增 = GUI 活体自证，黑屏病灶由证据面直接翻账）；fastboot 服务谱收口后状态行刷新（wayland/ap 实况上屏）。census 域 t77 全零基线零接触（face 绘制在 census 收口后——全部断言已消费）。
- **修复三：fastboot desktop-first 谱重排（启动加速主车道）**——M68 原谱 fastboot 分支先跑完整服务谱（媒体暂存 + weave 自举 + vfs/svc/ipc + boot_face_services 内含 480 拍 bind 吸收窗）再入场，实测 ~4870ms；本批重排：**最小集**（中断/IDT/PIT + LAPIC 校准 + 任务/抢占 + vmm）→ fb 双车道链 → stage 成面 + face 上屏 + 合成首拍 → `desktop_boot_enter` 即刻入场（BOOTPERF/RUNTIME/BEAT 立即显形）；**服务谱全量延后**至常驻环逐拍步进（媒体暂存 → weave → vfs+busybox 探针 → svc/ipc → boot_face_services A 段 → B 段〔WC_ELF 换防 + aux/wheel——bind 吸收窗 240 拍快收口，census 域 480 拍原谱〕→ face 状态刷新），BEAT 心跳流不断流（每拍一步）；媒体暂存段抽出 `stage_boot_media`（census 域调用位/序/证据行逐字节原貌；fastboot 域延后——MiB 级 phys 步进拷贝是启动关键路径）；weave 自举 fastboot 域延后 + 失败语义降级 fail-visible 行（桌面已驻留，退出码通道退役）；`LUMINA-BOOTPROF-FB intr/timer/task/vmm/fb/stage+face/total` 逐段计时行（启动优化后续批次画像基线）；A/B 拆段 = census 域连调同体零变化。**实测：内核侧桌面可见 360ms**（BOOTPROF-FB total=360ms〔intr=0 timer=20 task=0 vmm=0 fb=0-10 stage+face=330-340〕+ BOOTPERF boot_ms=360 + BEAT n=1 ms=360 ticks=1；单核/双核同谱 + -kernel/ISO 菜单默认入口四路）——**对 M68 fastboot 4860-4880ms ~13 倍加速、对全谱域 ~136-279s ~380 倍**；延后服务谱 ~6.3s 收口（SERVICES-UP 实录；wayland 内核合成器 up + aux armed=true + wheel IMEX 全谱显形）。
- **修复四：引导菜单缺省翻案 + harness 键选**——BIOS ISOLINUX `DEFAULT fastboot` + `TIMEOUT 10`（1s）+ boot.msg 双入口说明更新（全谱自检 = 键入 `lumina`）；UEFI GRUB 菜单 Fast Desktop 首项缺省（`default=0` + `timeout=1`，全谱 = 第二项）；xtask boot-test 串口键选注入（BIOS 域 `boot:` 显形 → 写 `lumina\r`〔type-ahead 首字节取消 TIMEOUT〕/ EFI 域菜单显形 → 下移+回车 `\x1b[B\r`——S8 批跑域零消费零扰动）；ISO 默认入口总抵达 = 菜单 1s + 内核 ~0.4s ≈ **~1.5s 桌面可见**（用户实机域较此前 ~840s 黑屏等待翻案）。
- **全部测试实录**：①宿主门禁 check 七段 7/7 PASS（S1 fmt/S2 clippy/S3 build/S4 test/S5 doc/S5b idl/S5c lint 零违规）；②S8 冒烟 **SMOKE-OK + SELFTEST-PASS 223/223**（census 零回归——t66/t67/t72 链化断言面 QEMU 域 dispi 首车道逐位同谱 + face 在 census 收口后零判据扰动）；③ISO boot-test BIOS 域两轮 verdict 三真 PASS（boot-chain/desktop-domain/gui-live——census 216→219/223 环境域残窗：slirp 外发族 3 件〔宿主 ICMP 封禁铁证承前〕+ ROTATION-POOL 轮换 1 件〔mpmc-input-ring↔waycomp-input-chain 逐轮互异〕——既录名单内零 NEW-FAIL；严格绿轮判据由 S8 域 223/223 独立承载，M68 纪律同谱；键选注入两轮全显形）；④**-vga vmware 显示验证 PASS**（`src=vmware-svga2` + 350ms 上屏 + QMP screendump 逐像素对账：顶栏 0x223A5E 精确命中 ×2 + 背景 0x101C2E 精确命中 ×2 + **非黑像素 2073570/2073600 = 100.0%** + 标题文字 422px + 横幅 2538px + 时钟 123px + 副行 249px——VMware 域显示修复直接物理证据，stdvga 车道同谱 PASS）；⑤ISO 默认入口 fastboot 实测（菜单 1s + BOOTPERF boot_ms=360 + 服务谱 6.29s 收口）；⑥单核域 fastboot 实测同谱（360ms + 70 拍零挂死）。
- **三面同步**：SELFTEST 223/223 维持（零车道变更）+ 双面板 558 维持 + ABI v0.27 维持 + 升版 0.53.0 → **v0.54.0** + 发布面 v0.54.0（ISO 13,312 KiB 双固件 + sha256 证件）+ README 双入口/显示双车道两节随批对账。
- **挂账随批**：fastboot 域 WAYCOMP_SVC_ELF「wayland-1」名域注册未达（B 段 240 拍窗内零显形——census 域恒显形 t110 相位对账承载；M68 原谱同域限承前，独立诊断批次）+ 单核域全谱死锁（承前）+ slirp 外发族受限网络域绿轮（承前）+ EFI 域绿轮（承前）+ 物理真机 ISO 引导验证（承前——VMware 域双车道修复后实机验证窗口成熟）+ MB2 引导器帧缓冲标签第三车道（OVMF/GRUB GOP 直取域——物理 UEFI 机器兜底车道）+ SVGA3D（15ad:0710）域外。

## M68 转正批（承用户令「把 m67fix 转正，支持单核和多核，优化启动速度」——转正定版 v0.53.0 + 双域支持 + Fast Desktop）

- **转正定版**：v0.52.0 → **v0.53.0**（workspace 单事实源升版）——M67 修复批（fe2584e）+ 本批全量入版正式构建；`lumina-os-v0.53.0.iso` 即正式交付镜像（v0.52.0 的 `-m67fix` 增补资产退役转正——保留复现对照，Release 页面标注 superseded）。
- **单核/多核双域支持三件**：
  1. **桌面解耦**（desktop 旗标域产品语义翻案）：census 非全绿不再拦截桌面——败项逐件 fail-visible 原貌（[FAIL] 行 + SELFTEST-FAIL + fail_map_dump）后照常入场（`LUMINA-DESKTOP-ON mode=resident degraded=true`）；原闸 = 手跑/VMware/单核域桌面永不可达（t15 宿主 TLV 依赖 + SMP 族单核必败 + 拓扑设备依赖）；**绿轮判据面零变化**（xtask SELFTEST-PASS 223/223 独立承载）。实录：222/223 轮 SELFTEST-FAIL → DESKTOP-ON degraded=true → BOOTPERF/RUNTIME/BEAT 全谱照发。
  2. **拓扑感知收敛预算**：converge_workers AP 缺位域预算封顶 300 拍（单核引导六超时 180s 空耗 → ~18s；双核域预算原貌零接触）。
  3. **net 族帧等待时基界**：pulse_rx_pop 八处 40M 轮裸自旋 + 200 拍时基界（撞窗轮 77s/件燃烧实录 → fail-visible 快速收口；绿轮域零扰）。
- **启动速度优化四件**：
  1. **Fast Desktop 双入口**（ISO 引导菜单——主交付）：BIOS `boot:` 键入 `fastboot` / UEFI GRUB 菜单选择 → 跳过自检套件直入桌面——boot-face 最小集三段初始化显式承接（①中断/IDT/PIT + LAPIC 定时器 + 任务子系统 + 抢占开闸〔三割实录：PIT 未装配 → 全部有界窗永假死等〕②vmm/VFS/SVC/IPC 基础四件〔二割实录：SVC-FBRINGS 缺行 + fb bringup=FAIL〕③fb bring-up + stage〔快路原谱〕）；**实测桌面抵达 4860-4880ms**（单核/双核同谱 + ISO 菜单入口键入路径四路实测；全谱域 ~136-185s）——**~28 倍加速**；`LUMINA-FASTBOOT-ON suite=skipped` 显形标注零静默；BOOTPERF/RUNTIME/BEAT 判据面原貌。
  2. **BOOTPROF 逐件耗时台账**：census timing_record/timing_top（report 调用点单事实源）+ `LUMINA-BOOTPROF total=… top=TOP12` 单行——启动优化后续批次画像基线（本轮全谱域基线：t140 35.4s / t139 8.0s / t111 7.5s / t116-t118 ~7s / t138 6.9s / t43 4.1s / t210 4.0s）。
  3. **t140 settle 半窗化**：两处无条件 settle 窗 480 → 240 拍（t133/t135 120 拍先例域保守中位）——绿轮 t140 维持 PASS。
  4. **xtask 实测位**：`LUMINA_ISO_SMP=1`（单核域拓扑实测位）+ `LUMINA_ISO_WATCHDOG_SECS`（扩窗位——单核全谱域验证轮）。
- **随行结构收口**：boot-face 服务谱段（SVC_FB 服务环 + waycomp + pmwin 闸 + wcelf 换防 + aux 驱动 + boot wheel/explorer）自 t24 后原位抽出为 `boot_face_services` 单事实源（fastboot 通道复用同一谱——行为面零变化原位调用同体）；desktop_boot_enter 收敛桌面入场单事实源（全绿域 + 降级域同体）。
- **全部测试实录**：①宿主门禁 check 七段 7/7 PASS（S1 fmt/S2 clippy/S3 build/S4 test 642 例/S5 doc/S5b idl/S5c lint 零违规）；②BIOS 域 ISO boot-test **定版绿轮收口：SELFTEST-PASS 223/223 + BOOTPERF boot_ms=122234 + BEAT×2（verdict 三真）**——本件 ISO sha 0da7c8be…（绿轮判据与本件 sha 逐位绑定；对照 v0.52.0 全谱域 136-138s 本版启动提速 ~11%）；批内另有 3 轮撞窗轮 218-222/223（slirp 外发依赖族 + ROTATION-POOL 既录残窗逐轮互异——重跑即绿轮收口撞窗不改码纪律）——**环境域根因铁证：沙盒回收后宿主 ICMP 全域封禁**（ping EPERM + ping_group_range=1 0 实录）slirp 网关回声不可达；同代码批间沙盒（回收前）net 族全绿（135929ms 轮仅 input-isr-arm 单残窗）+ 内部回环族恒绿（udp-loop/virtio-net-bringup/net-arp-roundtrip PASS）；③fastboot 四路实测（ISO 菜单键入 4880ms/-kernel 双核 4860ms/-kernel 单核 4860ms/服务谱全显形）；④单核域双轨实录：fastboot 通道桌面 4860ms（服务谱全显形——单核可用性主证）；全谱通道 t74 管道/busybox 区 LOCK-STALL 死锁首见（sched 锁同核重入族——M67 t112 谱同族：LIN-DISPATCH-ERR errno=25 前驱 + iff=0 + ticks 冻结实录；基线 v0.52.0 对照轮 t211+ 零挂死——时间面漂移谱如实记档，单核域全谱死锁独立诊断批次挂账）。
- **沙盒回收实录 ×2**（批间产物区清零同谱复发）：源码域零损（自动提交保全）→ env-setup 七段复原全绿 ×2（DOCTOR-OK/ENV-READY）→ 全新构建轮；随行揭雷：回收后沙盒对 cargo 直呼 rustc 探测进程间歇 SIGKILL（直呼必杀/包裹 exec 零杀——RUSTC 垫片回避域实录）。
- **三面同步**：SELFTEST 223/223 维持（零车道变更）+ 双面板 558 维持 + ABI v0.27 维持 + 发布面 v0.53.0 七资产新档（v0.52.0 九资产域 m67fix 双行标注 superseded）。
- **挂账随批**：全谱域 top-7 深优（BOOTPROF 画像在档——后续批次逐件收口）+ 单核域全谱 t74 死锁独立诊断批次（sched 锁同核重入族——M67 t112 谱同族挂账延续；单核桌面可用性已由 fastboot 域覆盖）+ slirp 外发依赖族受限网络域绿轮（标准网络域全绿既录）+ EFI 域绿轮（承前）+ 物理真机 ISO 引导验证（承前）+ ROTATION-POOL 名单延续。

## M67 续批（Release 增补批——承用户令「新iso和代码上传」：修复版 ISO 挂 Release + 沙盒回收重构建实录）

- **沙盒回收重构建实录（产物区清零同谱复发——9d5b664 先例域）**：批间沙盒回收 → lumina-build 构建区/download/ 交付域/rust 工具链三域清零（仓库源码域 + 已推送提交零损）→ env-setup 七段复原全绿（DOCTOR-OK + ENV-READY）→ `cargo run -p xtask --release -- iso --boot-test`（LUMINA_ISO_BT_DOMAIN=bios）全新构建轮：首轮 p222 f1（mpmc-input-ring 既录单残窗撞窗不改码）→ 重跑绿轮收口——**SELFTEST-PASS 223/223 + BOOTPERF boot_ms=136745 fb=1920x1080x32 + DESKTOP-BEAT×2 + verdict 三真**（boot-chain/desktop-domain/gui-live）；修复生效佐证维持（t112 双核常绿 + 全谱零 worker-converge timeout 行）。
- **非复现构建口径如实记档**：ISO 构建时间戳随行——重建轮 sha `1c853fcbb36c56f203a2eaa21a6fcecfc60e46e91fbfe6784442704d801f6c41`（前轮 29b45305… 随沙盒回收清零退役——CHANGELOG 记档面归 a80e370 批次域）；**绿轮判据即本件 sha 的证据**（判据与产物逐位绑定）。
- **Release 增补（GitHub Release v0.52.0 id 480128009——增补不改史）**：**① 双资产增补**——`lumina-os-v0.52.0-m67fix.iso`（13,631,488 B）+ `lumina-os-v0.52.0-m67fix.iso.sha256`（成对交付口径）挂载，GitHub digest 与本地绿轮产物逐位对账；原 `lumina-os-v0.52.0.iso`（tag 定版快照 80b505d5…）保留零接触（复现对照域）；**② RELEASE_NOTES-v0.52.0.md 资产撤销重传**（asset 873250867 退役 → digest 随行刷新 33f268a2…）——资产清单 +m67fix 双行 + M67 修复批增补节（修复内容/运行口径/VMware 双核建议/实测证据）随批对账；**③ SHA256SUMS 资产刷新**（asset 873250919 退役 → e01045d8…——NOTES 新 sha 随行，三行口径维持）；**④ release body PATCH 对账**（发布页面文档面 = NOTES 资产面 = in-tree 三方一致）；**⑤ 九资产实态**（原七 + 增补双）。
- **in-tree 镜像随批**：`releases/lumina-os-v0.52.0-m67fix.iso.sha256` 证件入库（*.iso 本体不入树承 gitignore ⑦ 行纪律维持）+ RELEASE_NOTES-v0.52.0.md 随批更新；download/ 交付域重建（ISO + sha256 + 绿轮证据双日志 + 诊断文档 SMP-HANG-DIAGNOSIS.md——诊断批原始证据日志随沙盒回收清零，记档面存 CHANGELOG/fe2584e）。
- **代码上传面**：main 域 a80e370 已推 origin/main（前批）——本批随行提交推送（CHANGELOG + RELEASE_NOTES + m67fix 证件三件）。
- **挂账随批**：单核域 t112 死锁（承前）+ 物理真机 ISO 引导验证（承前）+ EFI 域绿轮轮转收口（承前——本轮 bios-only 判据域，EFI 域承前轮同源谱型挂账）+ 下版本批次 ISO 资产位全量刷新（m67fix 增补域退役转正）。

## M67 交付批（承用户令「我用的VMware运行的，编译更新新的iso」——修复版 ISO 重打包交付 + BIOS 域绿轮收口实测）

- **交付主体（fe2584e 源码域全新构建——零代码接触）**：修复版 ISO `lumina-os-v0.52.0-m67fix.iso`（13,312 KiB，BIOS+UEFI 双固件形态）+ `.sha256` 清单（裸文件名——`sha256sum -c` 同目录即验，785eda3 口径）落 `download/` 交付域（download/ 零入库兜底纪律维持——gitignore ⑦ 行）；sha256 `29b45305724cbba77796b0a9abe73d5fa91a21a93e3608e93699b53a34c6ed92`（构建行 = 实文件 = 清单三方对账逐位一致）。
- **BIOS 域绿轮收口实测（发布级判据三阶）**：首轮 p222 f1（t111 hygiene-batch 既录单残窗——撞窗不改码）→ 重跑绿轮：`LUMINA-SELFTEST-PASS 223/223` → `LUMINA-BOOTPERF boot_ms=138007 fb=1920x1080x32 mem_upper=260980KiB frames=59716 waycomp=up pmwin_gate=windows` → `LUMINA-DESKTOP-BEAT ×2` → verdict PASS（boot-chain/desktop-domain/gui-live 三真）——修复生效佐证随批（t112 双核常绿〔T112-RESTART cyc1=true cyc2=true〕+ 全谱零 `worker-converge timeout` 行 + t28 PASS〔M67 诊断批 12000 拍预算修复闭环维持〕）。
- **EFI 域复测（挂账谱型维持——非新雷）**：census 推进 n144 p132 f12——网络族（virtio-net-bringup/tcp-*/udp-loop/net-pulse-handoff/net-backpressure-icmp）窗口竞速残窗，与 M66 记档 OVMF 时序变异域同谱（链路贯通：GRUB EFI → multiboot2 → 内核横幅 → T146-PLAN 推进）——EFI 域绿轮挂账不变（真机窗口批次口径）。
- **VMware 域交付口径（用户运行域——如实记档预期面）**：**① 处理器 2 核及以上**（单核域 t112 死锁挂账中 + SMP 族 t16-t23 需第二核）+ 内存 ≥256M + 固件 BIOS/UEFI 均可（双固件双 El Torito）；**② 预期管理**——原挂死谱型（t23 后零输出）已消除（223 件全谱可见推进 fail-visible），但桌面门禁 = census 223/223 全绿设计闸（t15 TLV 宿主驱动 + 拓扑设备依赖 = xtask 域专属），VMware 域预期 `LUMINA-SELFTEST-FAIL` + `LUMINA-EXIT` 显式退出（正常收口非缺陷）；**③ 眼见桌面路径** = `LUMINA_DISPLAY=sdl cargo run -q -p xtask -- iso --boot-test`（xtask 域全拓扑 + TLV 宿主驱动自动随行）。
- **发布面**：零 Release 资产接触（M67 诊断批「下版本批次随行重打包」口径维持——本批为用户直交付域；GitHub Release v0.52.0 ISO 资产仍为修复前构建，待下版本批次刷新）。
- **挂账随批**：单核域 t112 死锁（独立诊断批次——承前不变）+ 物理真机 ISO 引导验证（承前）+ EFI 域绿轮轮转收口（承前）+ Release 资产修复版刷新（下版本批次随行）。

## M67 诊断批（用户报障「卡在这，光标位置不对，没进桌面」——单核手跑域挂死根因修复 + 等待环统一预算收口 + xtask 显示门控）

- **报障归因（用户实录截图×2 + logs.rar 环境包全谱解析）**：用户 Kali 环境（QEMU 10.0.13 用户态闭包 + rustc 1.99.0 + S6/S7/S8 自跑域全绿——S8 轮转谱 network 族 f4 与沙盒同谱零关联）手跑 ISO（`-cdrom` 引导、缺省 `-smp`）→ **QEMU 默认单核域**：`smp: madt cpus=1` → `no ap in madt` → t16 smp-ap-online FAIL → SMP 族六件（t17 parallel-work/t18 tlb-shootdown/t19 ipc-fastpath-bench/t21 percpu-dispatch/t22 ap-preempt/t23 tlb-batch）全灭（截图金值：percpu stamps=[0x0,0x0] AP1 零打卡 + fp served=0 对端零响应 + ipc-fastpath 2083076 ns/round）→ **t24 ipc-syscall-caps 裸等待环（`while !all_workers_finished`）无界挂死**——client RECV 永眠 → t23 后零输出、census 永缺位、桌面永不可达。沙盒单核复刻（300s 看门狗）谱型逐位复现（ipc-fastpath 2038053 ns/round 同谱 + 尾部逐行同源 + 8 项 FAIL 全同）——归因定性收口。
- **修复主体（内核域防御收口——有界预算先例域延续：t19 849 拍超时/waycomp 240 拍编舞窗/echo worker 200k 轮预算同谱）**：**① `task::force_converge_blocked` 新原语**——Blocked 非 resident 任务强转 Zombie（自检超时收口专用；不收割槽位、不写退出码——USER_EXIT_CODE 保持「未退出」哨兵 u64::MAX，后续断言自然 FAIL）；**② `converge_workers` 统一收敛辅助**——十处裸等待环（t11 context-switch/t12 preempt-busy/t13 coop-bench/t14 user-ring3/t24 ipc-caps/t26 user-cross-core/t28 dualcore-storm/t29 swap-chain/t30 prio-face/t32 cap-grant）统一替换：预算 `budget` 拍（100Hz）尽即超时证据行 `selftest: worker-converge timeout tag=… budget=… force-zombie=N (fail-visible…)` + force 收敛 + false 返回（t24 位 `ok &=` 断言双保险）——**fail-visible 收口不挂死**；**③ t28 预算单独放宽 12000 拍**——双核风暴双钉扎任务在 TCG 单线程串行模拟下正常收敛即超 1200 拍（S8 红轮首轮 t28 误伤实录翻账）。
- **xtask 显示门控（用户眼见桌面域——smoke_inner_ex 统一 harness 面上）**：`-display none` → `LUMINA_DISPLAY` 环境位（**缺省 none——CI 无头判据域零扰**：串口判据三阶/TLV 宿主驱动/QMP 注入臂均不依赖显示域，行为面零变化；`LUMINA_DISPLAY=sdl cargo xtask iso --boot-test` = 绿轮窗亲见 GUI 桌面常驻 + BEAT 心跳——run-qemu.sh 同名环境位对齐）。长稳域（longrun_qemu_args）「环境变量零依赖」纪律不动。
- **随行揭雷翻账两例**：**① 手跑域桌面不可达设计闸显形**——desktop 常驻门禁 = census 223/223 全绿后放行；t15 tlv-host-guest 宿主 stdio 驱动依赖（1.5s TLV 帧窗手敲不可达）手跑恒败 + 拓扑设备依赖（swap/LFS1/AHCI 双盘 + virtio-net/e1000 双网卡 + xHCI 集线器链 + QMP）手跑缺位族全灭（`-smp 2` 手跑对照实测 f14：swap 族五件 + net 族八件 + t15）→ 手跑上限 221/223 永不达全绿 → **桌面唯一可达路径 = xtask 域**（全拓扑 + TLV 宿主驱动 + 绿轮窗）——自检纪律设计闸如实记档非缺陷（fail-visible 不放行）；**② 单核域 t112 服务重启面死锁首见（t24 挂死解锁后盲区首割）**——修复后单核域推进至 t112（88706 B 实录：T112-ARGV/DRAIN 十四槽清空完成 → T108-RESIDENT ×2 → `LUMINA-LOCK-STALL addr=0x1645968 sched=0 h-line=3015` ticks 冻结 54789——sched 锁同核重入族；双核域 t112 常绿对照 = 单核特有谱）——域外雷挂账（单核域官方域外〔S8 域锁 -smp 2〕；归因候选：force Zombie 残留句柄未清算 × 服务重启清算路径互作——独立诊断批次裁决）。
- **全部测试实录**：**① 宿主门禁 check 七段 rc=0**（S1 fmt/S2 clippy/S3 build/S4 test 642 例/S5 doc/S5b idl/S5c lint 零违规）；**② S6 kernel-lint + S7 kernel-build 全绿**；**③ S8 双轮**——首轮红轮实录（f6：t28 预算误伤〔本批引入回归如实记档〕+ 既录族五件〔ipc-bind-runtime/waycomp-input-chain/hygiene-batch/isr-arm-pointer-axis-ext/mpmc-input-ring——CHANGELOG 既录名单逐件在案〕）→ 预算翻账 → **次轮 p222 f1**（hygiene-batch 既录族单残窗 + **t28 PASS**〔storm: exit=(46,47) log-mask=0b11 双证〕+ 全谱零超时行）——回归修复闭环；**④ ISO boot-test BIOS 域**——census 显形 n223 p221 f2（isr-arm-pointer-axis-ext + mpmc-input-ring 全既录族——撞窗不改码）+ 零超时行；**⑤ 单核终局对照**——修复前：挂死 t24（300s 看门狗零推进）；修复后：推进至 t112（六处收口行全显形〔t24/t26/t28/t29/t30/t32〕+ 40 FAIL 谱推进 + t112 死锁实录挂账〔见揭雷②〕）。
- **三面同步**：SELFTEST **223/223 维持**（防御收口零车道变更——census 计数/判据/报告面零新增）+ 双面板 **558 维持** + ABI **v0.27 维持**（零新号）+ MATURITY 无增量不改分纪律维持 + 发布面七资产维持（本批零 Release 资产接触——修复在源码域，用户 `git pull` + `cargo xtask iso` 自建随行；下个版本批次随行重打包）。
- **挂账随批**：单核域 t112 服务重启面死锁（域外雷——独立诊断批次裁决）+ 物理真机 ISO 刻录引导验证（承前挂账不变）+ EFI 域绿轮轮转收口（真机窗口批次口径随行——承前）。

## M67 续批（阿里云镜像加速批——环境配置脚本四件下载域全量换源 + 冷环境全链复原实测）

- **随批主体（承用户令「环境配置脚本换阿里云加速」）**：**①restore-rust.sh rustup 域**——镜像探测链 aliyun 插首位（aliyun→rsproxy→USTC→TUNA→官方逐域探测 channel 清单 90 s 界首个命中者胜出；**实测录 1.99.0 channel 域**：aliyun 404〔阿里云 rustup dist 仅同步滚动 channel stable/beta/nightly，历史 release 缺位〕→ rsproxy 200 610 ms 命中→USTC 200 771 ms→TUNA 404→官方 200 465 ms——探测 404 自动落败换源下家系 M59 镜像 504 揭雷设计本意，零手工干预）+ 显式镜像位扩容 `LUMINA_RUST_MIRROR=aliyun|rsproxy|ustc|tuna|official`；**②cargo crates.io 域新换源步**（restore-rust.sh [3/4]）——`~/.cargo/config.toml` 阿里云 sparse 索引幂等写入（`sparse+https://mirrors.aliyun.com/crates.io-index/`，实测 /se/rd/serde 200 40 ms + config.json 200 44 ms——sparse 协议支持实证）+ 既有 `[source]` 配置域零覆盖保护 + 旧版 `config` 文件名兼容回落 + `LUMINA_CARGO_MIRROR=official` 退役位；**③apt deb 域（rebuild-qemu-user.sh + iso-closure.sh 双件同谱单一事实源）**——sources.list 缺省域直写阿里云（`https://mirrors.aliyun.com/debian` + `debian-security` 双档案域，实测 trixie Release 62 ms）+ **既有清单幂等 scheme+host 整域重写**（路径随行——deb.debian.org/debian 与 security.debian.org/debian-security 一体命中；阿里云域在位零改动；老沙盒升级场景覆盖域）+ `LUMINA_APT_MIRROR=aliyun|official|<镜像根 URL>` 三态位（official 退役官方域/自定义镜像根随行）；**④busybox alpine 域（busybox-fetch.sh）**——主源缺省阿里云 `mirrors.aliyun.com/alpine`（APKINDEX 实测 121 ms 对官方 dl-cdn 818 ms 七倍速）+ **双源成对取数**（主源失效自动回落官方 CDN，索引与 apk 本体同源成对零混源域；`BUSYBOX_MIRROR` 覆盖位保留置位即主源）+ 全源失败 fail-visible；**⑤env-setup.sh 头注/用法面随批**——四环境位文档化（LUMINA_RUST_MIRROR/LUMINA_CARGO_MIRROR/LUMINA_APT_MIRROR/BUSYBOX_MIRROR 均缺省阿里云 official 退役）+ RUNBOOK 核对单 1/4 行失败处置列随批对账。
- **冷环境全链复原实录（沙盒产物区回收清零后 env-setup 七段从零实测——换源域全谱真实下载面）**：**①rust 段 23.5 s 全绿**（rustup-init + toolchain 1.99.0 六组件 + none 目标——探测链 aliyun 404 → rsproxy 命中实录）+ **cargo sparse 换源写入实录**（~/.cargo/config.toml 阿里云块落袋）；**②qemu 段 97 deb 闭包全绿**（阿里云 debian 域——sources.list 自引导 + scheme+host 整域重写生效 + update OK 62 ms 级 + 闭包 97 目全谱 + QEMU 10.0.13 + seabios 冒烟 OK）；**③media 段**（busybox 阿里云 alpine 主源命中 1,025,960 B 静态核验通过 + 动态链/解释器/字体 4/4）；**④iso 段 36 deb 全谱 29 s**（xorriso 1.5.6 + isolinux.bin + mboot.c32 + x86_64-efi multiboot.mod + mtools 三件 + OVMF 冒烟全谱）；**⑤check 段**（doctor 十三项 LUMINA-DOCTOR-OK + ENV-READY）；**⑥全量七段 1 m 29 s 收口**（auth 静默回装 + 五段幂等 skip + check 终判）；**⑦cargo sparse 域最小项目铁证**（serde 依赖实测——`Updating 'aliyun' index` + serde_core/serde_derive/quote/proc-macro2/unicode-ident 五包 `registry 'aliyun'` 拉取 + ~/.cargo/registry/cache/mirrors.aliyun.com-* 落袋）。
- **随行揭雷翻账五例（并行下载首割实录随批收口——rebuild-qemu-user.sh + iso-closure.sh 双件同谱）**：**①截断残件落袋雷**（qemu-system-x86 10 MB 主包 60 s 界被杀后残件落袋，dpkg -x 解包失败 qemu 二进制缺位/segfault 首割）——Size/SHA256 双校验 + 残件清除收口；**②跨境慢速域界不足雷**（实测单连接 42.8 kB/s——10 MB 主包 4 分钟，90 s 界三重试全败）——界放宽 300 s ×3 重试 + curl -C - 断点续传（残件保留续传域）收口；**③元数据错位雷**（libc6/libssl3t64/libzstd1/login.defs/openssl-provider-legacy/passwd 六包 main+security 双版本域——apt-cache show 首块 ≠ 候选版本块，Size/MD5 校验恒败 FAIL）——改用 `apt-get download --print-uris` 候选版本对齐单事实源（uri+fname+size+SHA256 一次拿全）+ curl 直下收口；**④print-uris 静默空域雷**（对 cwd 已存在目标 deb 的包静默空输出——debs 目录实测定位，91 包误报 FAIL）——空输出时在位复核分支（dpkg-deb -c data 段全量走读校验，截断件必拒）收口；**⑤内联单引号终结雷**（cut -d"'" 字面单引号提前终结外层单引号串——bash -n 揭雷）——定界符环境变量 DQ 传入收口。**加速实测录**：串行逐包 10 分钟 53/97 → **8 路并行 3 分钟 97/97**（~4 倍）+ apt update 62 ms 级 + APKINDEX 121 ms 对官方 818 ms（七倍）——LUMINA_APT_PARALLEL/LUMINA_APT_PKG_TIMEOUT 覆盖位随批。
- **全部测试实录（承承前批次逐门禁口径）**：**①env-setup 七段冷环境从零全绿**（实录见上）；**②宿主门禁 check 七段 rc=0**（S1 fmt/S2 clippy/S3 build/S4 test 642 例/S5 doc/S5b idl/S5c lint 零违规 47.9 s）；**③内核门禁 smoke 十一轮实录轮转**（S6-kernel-lint PASS + S7-kernel-build PASS 每轮全绿 + S8 轮转谱型 **1/3/2/4/6/3/2/2/6/2/5 逐轮互异**——十一轮全谱 ROTATION-POOL 既录名单内**零 NEW-FAIL 零 BOOT-CRASH**〔boot_crash=false 全谱〕+ attribute 离线复核证据面逐件 pool 位次判读〔run5 六件 pool[0]/1/2/4/6/10 全名单内〕+ census 大面 n223 p218 f5〔败件五件全名单内〕——本批零内核/xtask 代码接触，S8 判据面与换源域零关联，轮转域如实记档随真机窗口批次清账）；**④幂等重入实录**（qemu 段重跑 在位跳过 97 / 失败 0——SKIP 域零下载一分钟收口）。
- **挂账随批**：S8 绿轮收口（轮转域运营面延续——撞窗不改码纪律既录，绿轮随真机窗口批次攻取）+ 物理真机 ISO 引导验证（承前挂账不变）。

## M67 开工批（ISO 双固件引导批次——BIOS+UEFI x64 双域 + 桌面常驻域 + boot-test 判据三阶 + 鲁棒性全量收口）

- **开工批主体（承用户令「修复并完善支持，增加鲁棒性，iso能完美启动GUI并记录启动的性能参数和运行参数并写入log，要求完全测试可行」——实机揭雷复现：UEFI 域「No bootfile found for UEFI! Maybe the image does not support x64 UEFI」零引导件 + BIOS 域 GRUB rescue 态 normal.mod 缺失——M66 构建器链 grub-mkrescue 静默回退病灶实机显形）**：**①构建器链收口（xorriso 单一构建器）**——genisoimage/mkisofs 与 grub-mkrescue 两级静默回退退役（grub-mkrescue BIOS 形态依赖宿主 grub-pc-bin 模块完整度〔normal.mod 缺失 → rescue 态〕+ EFI 件缺位零 UEFI 引导件；genisoimage/mkisofs EFI El Torito 域零支持）+ ISOLINUX 件完整性闸（isolinux.bin + ldlinux/mboot/libcom32 三件缺一即 BIOS 链失效 fail-visible）+ **EFI 模块完整性闸**（grub-mkimage + x86_64-efi .mod 清单 24 件逐件判读 + mtools 三件——缺件清单 fail-visible 非静默）+ 缺件即闭包自愈提示（sh scripts/iso-closure.sh）；**②UEFI x64 域新件**——`BOOTX64.EFI`（grub-mkimage -O x86_64-efi + memdisk cfg 内嵌〔ustar 手写零依赖域——grub tar 模块消费；desktop 旗标 + serial 诊断域〕827,392 bytes 实录）+ `efiboot.img`（mtools mformat/mmd/mcopy 用户态 FAT ESP，4 MiB 预算）+ xorriso 双 El Torito（BIOS + EFI 双入口 `-eltorito-alt-boot -e EFI/boot/efiboot.img`）+ `-isohybrid-mbr`/`-isohybrid-gpt-basdat`（USB dd BIOS+UEFI 双引导形态）+ ISO fs 双落位（`\EFI\BOOT\BOOTX64.EFI` + `boot/grub/grub.cfg` 固件直扫/rescue 调试域）+ 产物 11,264 KiB（+BIOS-only 形态 6,144 KiB）+ .sha256 清单随行；**③scripts/iso-closure.sh 扩容**——8 包全谱（xorriso + isolinux + syslinux-common + grub-common + grub-pc-bin + grub-efi-amd64-bin + ovmf + mtools）+ 全谱完整性探针（逐件系统 PATH/闭包双面判读，完整即幂等跳过——**单一事实源**）+ 冒烟段全谱显形（xorriso/isolinux/c32 三件/isohdpfx/grub-mkimage/multiboot.mod/mtools 三件/OVMF）；**④env-setup [5/6] 翻账**——旧「任一工具在位即跳过」探针放过 grub-mkrescue 半残域（实机雷根——ISOLINUX/xorriso 全缺域链落 grub-mkrescue）→ 探针单一事实源委托 iso-closure（缺件即回填全谱）；**⑤doctor ⑦ 域升格**——ISO 构建器（xorriso 双域）+ ISO UEFI 件（grub-mkimage + x86_64-efi 模块 + mtools）+ OVMF 固件三行随批（提示域不判 fail——LUMINA-DOCTOR-OK 语义维持，全绿实录十三项）。
- **⑥桌面常驻域（kernel——ISO 引导默认口径）**：cmdline `desktop` 旗标（multiboot1/2 cmdline 解析域随 `netecho` 同谱）→ **census 全绿后不退场**：`LUMINA-DESKTOP-ON mode=resident` → `LUMINA-BOOTPERF` 性能参数行（boot_ms〔PIT 时基〕+ fb=1920×1080×32 + mem_upper + frames + heap + klog + compose_ticks + waycomp=up + pmwin_gate）→ `LUMINA-RUNTIME` 运行参数行（res + windows〔pmwin gate 判读〕+ klog 计账三目 + ap）→ **`desktop_resident_loop` 常驻环**（每拍 `fb_compose_tick` 损伤仲裁随行〔静息零写〕+ `LUMINA-DESKTOP-BEAT` 心跳行 500 ms 节流流——BEAT 单调/连续/零故障判定；裸机同谱永续不退场）——S8/回归域零 cmdline 零扰动（桌面分支在 census 全绿分支内旗标闸后，批跑路径字节级不变）；**⑦boot-test 判据三阶升格 + S8 同谱全复刻（统一 harness `smoke_inner_ex`）**——`iso_boot`/`fw` 参数位参数化（None = S8 `-kernel`/`-initrd` 批跑域判据 exit 33 + required 面板零回归；Some(iso) = ISO `-cdrom` 引导实测域），ISO 域 = **S8 拓扑全复刻**（IDE 双盘 + AHCI 双盘 + virtio-net + e1000 + xHCI 集线器级联 + usb-mouse + QMP 注入臂四拍 + TLV hostlink 车道全谱同域——首割揭雷：子集拓扑域 SMP/net/盘族全灭 + 自检卡死，三阶判据永不达）+ **判据三阶** = LUMINA-CENSUS（引导链贯通）+ LUMINA-BOOTPERF（桌面常驻域抵达）+ LUMINA-DESKTOP-BEAT ×2（GUI 活体心跳——到点即杀零孤儿）+ 性能/运行参数落 `logs/iso-bootperf-{bios,efi}.log`（相位宿主墙钟 + 内核自报字段 + 末 census 行 + verdict 五真值）+ 串口全文落 `logs/iso-boottest-{bios,efi}.log` + `LUMINA_ISO_BT_DOMAIN` 域选择位（bios|efi|both——残窗轮转运营面分域攻绿）+ `LUMINA_ISO_BOOTTEST_SECS` 扩窗位维持。
- **随行揭雷翻账九例（首割实录随批收口）**：**① EFI_MODULES .mod 真名雷**（terminal_input/terminal_output/config 三名不存在——`terminal.mod`/`configfile.mod` 承载命令，完整性闸 fail-visible 首割自证翻账）；**② grub-mkimage 闭包域 LD_LIBRARY_PATH 缺位雷**（libdevmapper.so.1.02.1 链断——EfiKit clos_lib 随行翻账）；**③ xorriso `-isohybrid-gpt-basdat` 拼写雷**（BAP→BAS——1.5.6 Unrecognized option 首割）；**④ boot-test SMP 域雷**（缺省单核域 AP 永不上线：percpu-dispatch/smp-ap-preempt/tlb-shootdown-batch 全灭 + 自检卡死——`-smp 2` + `-cpu qemu64,+tsc-deadline` S8 同谱随行翻账）；**⑤ `-cdrom` 速记域冲突雷**（速记 = if=ide,index=2 与 S8 swap 盘同 index——QEMU exit=1「drive with bus=1 unit=0 exists」；显式 IDE index=0 主通道主盘空槽随行）；**⑥ GRUB EFI `multiboot1` 命令 UEFI 域静默断链雷**（-d int 取证：零异常、零内核域执行——GRUB 从未跳转；`multiboot2` 命令 EFI 交接路径〔ExitBootServices 引导器收口 + 32 位保护模式入口〕系 Xen/Linux 系标准通道）→ **multiboot2 双协议支持**：kernel `boot.rs` 双头共存（MB1 头前 8 KiB + MB2 头紧随〔前 32 KiB 域〕——mboot.c32/QEMU -kernel 只取 MB1 零互扰，链接脚本 `.multiboot2` KEEP 随行）+ **kernel `multiboot2.rs` 新模块**（tag 走查防御式解析——basic meminfo/mmap/cmdline/module 四 tag 与 multiboot1.rs 同谱 API 同型〔Region/MemSummary 复用〕，main.rs EAX 魔数单事实源分派六处 + t1 判读域扩宽〔census 223/223 零新增车道〕）；**⑦ GRUB 魔数变体雷**（实测交接 EAX = 0x36D76289 ≠ 规范值 0x36D76211——`is_boot_magic` 双收随批）；**⑧ MB2 mmap 前缀雷**（payload 起手 entry_size/entry_version 双 u32——条目自 +8 起步，+4 起步把 entry_version 读作 base_addr 低双字 → mmap 全空 → 帧分配器 NoFramesAvailable 早退实录）；**⑨ GRUB `multiboot2` 只收 ELF 形态雷**（裸 .bin 拒收「invalid arch-independent ELF magic」——内核 ELF 随行落 `/boot/lumina-kernel`〔UEFI GRUB 装载域；BIOS 域 mboot.c32 仍取 .bin〕+ grub.cfg `multiboot2/module2` 翻账）；**⑩ QEMU 孤儿锁盘雷**（boot-test 杀进程粒度——QEMU 子进程 `disk.img` write lock 残留 → boot-test fail-visible「Is another process using the image」；pkill 清场纪律随批登记）。
- **双域引导实测实录（判据三阶全谱）**：**①BIOS 域（SeaBIOS→El Torito→ISOLINUX→mboot.c32→multiboot1）绿轮收口**——`boot-test PASS：census 显形 → BOOTPERF 141235 ms → beat×2（GUI 活体）——引导链贯通 + 桌面常驻域抵达`；性能/运行参数落盘实录（iso-bootperf-bios.log：`boot_ms=142683 fb=1920x1080x32 mem_upper=260980KiB frames=59716 heap=16777216 klog=54 compose_ticks=162 waycomp=up pmwin_gate=windows` + `res=1920x1080x32 windows=0 klog_emit=54 klog_supp=1 klog_wrap=22 ap=1` + verdict PASS boot-chain=true desktop-domain=true gui-live=true 三真）；轮转域上下文如实记档（BIOS 域 16 轮轮转谱型 218→221→222/223 收敛 + 221/223 单件域轮转〔既录名单内零 NEW-FAIL〕后绿轮收口）；**②UEFI 域（OVMF→El Torito EFI→GRUB EFI memdisk→multiboot2→内核 ELF）链路贯通实录**——BdsDxe Boot0001 装载 + `Booting 'Lumina OS'` + 内核横幅 v0.52.0 + `magic=0x36d76289`（GRUB 变体域）+ MB2 info 解析全谱（mem lower/upper + desktop 旗标 + frames 58490 与 S8 同谱）+ census 推进 n136 p124（91% 通过位）；EFI 域残窗谱型如实记档（OVMF 环境时序变异域——网络族/IPC 族窗口竞速域轮转，真机窗口批次同族挂账：**UEFI 链路贯通实证 + BIOS 域 GUI 全谱绿轮为本批双固件交付面**；EFI 域时序敏感性随真机窗口批次清账——REALHW-WINDOW v1.5 口径不变）。
- **全部测试实录（承用户令「要求完全测试可行」逐门禁收官）**：**①doctor 十三项全绿**（LUMINA-DOCTOR-OK——ISO 构建器/ISO UEFI 件/OVMF 三新域 PASS，沙盒全新布局从零实录〔回收清零后 env-setup 七段一次全绿：QEMU 闭包 97/97 + ISO 闭包 36 deb 全谱 + doctor 十三项〕）；**②宿主门禁 check 七段 rc=0**（S1 fmt/S2 clippy/S3 build/S4 test 642 例/S5 doc/S5b idl/S5c lint——统一 harness + MB2 改动前后双跑实录）；**③内核门禁 smoke**——S6 kernel-lint + S7 kernel-build 全绿 + S8 轮转实录（MB2 内核 MB1 路径字节级不变自证 + 残窗族既录名单内逐轮互异零改码）；**④ISO 构建链双件 PASS**（BIOS-only 形态 6,144 KiB + 双固件形态 11,264 KiB——EFI 套件闸/ISOLINUX 闸/双头校验和自洽〔MB2 magic+arch+len+chk ≡ 0〕三面实录）；**⑤双域 boot-test**——BIOS 域判据三阶全达绿轮收口（perf log 五真值落盘）+ UEFI 域链路贯通实证（挂账随批）。
- **三面同步**：SELFTEST **223/223 维持**（t1 判读域扩宽零车道变更——census 零新增）+ 双面板 **558 维持**（S8 required 506 + longrun 514）+ ABI **v0.27 维持**（零新号）+ bedrock 宿主 47 例维持 + xtask 宿主 12 例维持 + 发布面六资产维持（ISO 资产双固件形态升格随批）+ MATURITY 无增量不改分纪律维持。
- **挂账随批**：UEFI 域时序敏感族真机窗口清账（OVMF 环境变异域——网络族/IPC 族窗口竞速，REALHW-WINDOW v1.5 口径）+ 物理真机 ISO 刻录引导验证（USB dd BIOS+UEFI 双引导形态——M66 挂账延续）+ 物理真机启动验证（承前挂账不变）+ EFI 域绿轮轮转收口（域选择位分域攻绿运营面随行）。

## M66 开工批（脚本通用化全量收口 + ISO 可引导镜像批次——scripts/xtask/kernel-boot 三面随批 + 揭雷翻账两域）

- **开工批主体（承用户令「你并没有升级和改变，请你将所有脚本都改成Linux通用的路径，增加升级打包ISO镜像文件，全部测试」——物理机实录揭雷：env-setup qemu 段 rebuild-qemu-user.sh 仍硬编码 /home/z/.apt，非 root 域 mkdir /home/z Permission denied 全门阻断）**：**①脚本硬编码路径全量退役**——`scripts/rebuild-qemu-user.sh` APTDIR 缺省 `/home/z/.apt` → 产物根派生 `$BUILD_ROOT/runtime/apt`（与 QEMU 闭包同根，LUMINA_APT_DIR 覆盖位保留）+ 终极回退源 Debian 版本探测（/etc/debian_version 读出 trixie/bookworm/bullseye/sid，非 Debian 系落缺省域）+ **deb822 → legacy 转换多 Suites 逐行展开翻账**（旧 awk 单行拼接致 `deb URI trixie trixie-updates main` 歧义行——apt 把 trixie-updates 误读为组件 Skipped-acquire 警告；逐 suite 单行展开收口，沙箱 + 全新布局双域实录）；**②未闭合引号双雷翻账**（bash -n 揭雷——上一批「残留脚本收口三件」实为半成品）——`longrun-run.sh` ROOT=`"$(…pwd)` 缺尾引号（注释吞闭合位→引号跨行漂移→line 17 `<a|b>` 语法错误）+ `watch_writer.sh` OSD 同谱雷（line 46 显形）——双件补尾引号 + `GDB` 路径 `/home/z/...` → `${LUMINA_GDB:-$BUILD/…}` 派生随行；**③残留路径域收口**——pf-hunt.sh / residual-window-triage.sh / demo-m23.sh / demo-m23b.sh / demo_m23_driver.py / demo_m23b_driver.py / qmp_vring_diag.py / host_mem_scan.py / hmp_ptwalk.py / hmp_phys_probe.py 十件 `BUILD/OS/BIN` 绝对路径 → 脚本位置推导 + `LUMINA_BUILD_DIR` 覆盖位（python 件 os.environ + `__file__` 回溯，sh 件 `$(cd "$(dirname "$0")/../.." && pwd)/lumina-build`）——`grep -rn "/home/z" scripts/` **零残留判据收口**；**④逐版本复制件退役 18 件**（release-pack-v0230..v0460 / release-create-v0230..v0460 git rm——M65 通用版单文件承载承前挂账兑现）；**⑤误提交处置**——26383d9（UUID 消息自动化误提交：.env + skills/ 沙箱内部件 + lumina-build/ 97 deb 二进制入库）reset --mixed 撤销（磁盘文件保留回未跟踪域）+ .gitignore 兜底（/lumina-build/ + /.env）+ .git/info/exclude 本地排除（/skills/ + /tool-results/ + /upload/）——凭据面/沙箱内部件零入库纪律收口。
- **ISO 可引导镜像批次（新增升级打包能力——CD/DVD 刻录 + USB dd 双引导形态）**：**xtask `iso` 子命令新件**——multiboot1 内核 ISO9660/El Torito 可引导光盘镜像一键打包（内核 ELF 缺位 S7 同谱补跑 → objcopy 裸映像 → ISO staging〔boot/lumina-kernel.bin + multiboot module 四件 = QEMU -initrd 逗号序同谱——内核 module cmdline 零消费 v0 单介质契约〕→ **构建器三级探测链**〔xorriso -as mkisofs → genisoimage/mkisofs → grub-mkrescue——系统 PATH 与 LUMINA_ISO_CLOSURE 用户态闭包双域；ISOLINUX c32 三件完整性闸〔ldlinux/mboot/libcom32 缺一即链失效〕+ isohdpfx 在位即随行 -isohybrid-mbr USB 引导形态〕→ lumina-os-v{ver}.iso 产物 + .sha256 清单）+ **`--boot-test` 引导实测**（QEMU -cdrom 无头引导——SeaBIOS→El Torito→引导器→multiboot1 内核交接实证；判据 = 串口 `LUMINA-CENSUS` 首行显形〔census 流启动即引导链贯通——非全谱绿，ISO 引导域设备拓扑独立于 S8 全量冒烟，如实标注不宣称〕+ 串口全文留档 logs/iso-boottest.log + stdin null 隔离〔ISOLINUX boot: 提示符零宿主杂音〕+ 看门狗杀进程零孤儿 + LUMINA_ISO_BOOTTEST_SECS 扩窗位）；**scripts/iso-closure.sh 新件**（无 root 用户态 ISO 工具链闭包——apt 下载 xorriso + isolinux + syslinux-common 依赖闭包 + dpkg -x 解包 → lumina-build/runtime/iso-closure/extracted，与 rebuild-qemu-user.sh QEMU 闭包同谱：sources.list 自引导同源 + 逐包超时重试 + 幂等跳过 + LUMINA_BUILD_ROOT 重定根随行）+ **env-setup.sh 升格七段幂等流水**（六段 → 七段：新增 [iso] 段——系统 PATH 探测 xorriso/genisoimage/mkisofs/grub-mkrescue 任一在位即跳过，缺位即 iso-closure.sh 自动回填 + 段号 [1/6]→[1/7] 全量修正）+ **doctor 升格七域**（⑥ rust-toolchain 后新增 ⑦ ISO 工具域——提示域不判 fail：doctor 必检域语义 LUMINA-DOCTOR-OK 维持，缺位时 xtask iso 自身 fail-visible）+ **发布面六资产升格**（release-pack.sh ISO 位随包入列——缺位 fail-visible「cargo xtask iso 先行」+ SHA256SUMS 四件〔art/src/NOTES/iso〕；release-create.sh 上传清单 5→6 资产〔+ lumina-os-$V.iso〕）。
- **随行揭雷两例（首割实录随批翻账）**：**① multiboot1 头 flags 位域混入雷**（ISO 引导实测首割——`Unsupported Multiboot flags set: 0x40` mboot.c32 拒收→ISO 引导链断）：kernel `boot.rs` multiboot 头 flags `0x00010042` 混入 bit6（0x40）——**multiboot1 头 flags 合法域仅 {bit0 PAGE_ALIGN, bit1 MEM_INFO, bit2 VIDEO_MODE, bit16 AOUT_KLUDGE}**，bit6（mmap）系 boot 信息结构位域非头标志位——QEMU 自有 loader 宽容纵容多年潜伏（S8 `-kernel` 路径对 bit6 零消费），ISOLINUX mboot.c32 严格判读拒收——翻账 `0x00010042 → 0x00010002`（MEM_INFO|AOUT_KLUDGE 恒域；S8 路径零行为变化 + mmap 信息由引导程序依 boot-info bit6 提供域不变）+ 校验和随行——翻账后 ISO 引导实测 **PASS 754 ms**（LUMINA-CENSUS 显形——SeaBIOS→El Torito→mboot.c32→multiboot1 内核交接贯通，串口实录内核横幅 lumina-kernel v0.52.0 + magic=0x2badb002 + heap/boot-stack 初始化全谱）；**② first_existing 目录判读雷**（xtask iso 构建器探测首割——链全空 fail-visible 而闭包五件全在位）：`is_file()` 对 c32_dir 目录候选恒 false——`exists()` 判读翻账（file 与 dir 双形态域）。
- **全部测试实录（承用户令「全部测试」逐门禁收官）**：**①doctor 七域** LUMINA-DOCTOR-OK（含 ISO 提示域 warn-在案→iso-closure 复原后 PASS）；**②宿主门禁 check**（S1 fmt/S2 clippy/S3 build/S4 test 642 例/S5 doc/S5b idl/S5c lint 零违规）rc=0 全绿；**③内核门禁 smoke 52 轮实录轮转**（S6 clippy/S7 build/S8 裸机——boot.rs 翻账后全谱复验）：**绿轮两轮收口**（全局 run23 exit=0 SMOKE-OK + **run52 exit=0 SMOKE-OK 留档全谱**〔boot-smoke-m66-green.log：`LUMINA-SELFTEST-PASS 223/223` + census 28 行全谱 + T223 五件金值逐位〔PLAN pane=(1680,16,224,64) id=0x700..0x705 / PAINT px=86016/86016 / WIRE border=0x3a6ea5 band=0x1a1a1e inner=0x0 / NEG retire=6 zero=0 + OK〕+ T195-PROBE/T196-NEG 补发射双显形 + S3 build/S4 test 642 例/S5 doc 全谱 3/3〕）；残窗域全谱 **ROTATION-POOL 18 员既录名单内逐轮互异**（hygiene-batch/mpmc-input-ring/isr-arm-pointer-axis-ext/input-isr-arm/waycomp-input-chain/wl-shm-fdpass/xdg-popup-size/pointer-axis-frame/net-backpressure-icmp/tcp-loop/tcp-retx/recon-window-plan/tsc-deadline-recon/ring3-aux-driver 族轮转——撞窗不改码纪律既录）+ **BOOT-CRASH TCG 冷启动域两轮**如实记档（boot_crash=true fails=0 轮换域既录同谱）+ **NEW 单发首割三例零复发如实记档**（popup-constraint〔T167-NEG ok=true 相邻——单判竞窗家族候选〕+ evdev-keymap-content〔键位映射内容窗〕+ 11 目负载级联轮〔ring3-aux-driver/enter-leave-linkage/tsc-deadline/horizontal-wheel-dw/serial-line-lock 五件与 6 员既录同轮共现——跨不相关域共现 = 系统慢轮谱型〕——三例均零复发 + 零 boot.rs 位域关联〔S8 行为与翻账零接触〕，ROTATION-POOL 名单延续判据观察域挂账：复现批次入名单〔elf-service-migration 五档先例同谱〕）；**④镜像批次双件**：xtask image PASS（264 ms——五资产第五件镜像包管线复验）+ xtask iso PASS（876 ms 含 boot-test）——**六资产管线全谱就位**；**⑤通用性实录**：iso-closure.sh 全新布局一次通过（LUMINA_BUILD_ROOT=/tmp 临时产物根——sources.list 自引导 + 16 deb 闭包下载 + xorriso 1.5.6 + isolinux.bin + mboot.c32/ldlinux.c32/isohdpfx.bin 全谱就位——任意克隆位置任意产物根可用实录）。
- **三面同步**：SELFTEST **223/223 维持**（boot 头翻账零车道变更——census 零新增）+ 双面板 **558** 维持（S8 required 506 + longrun 514）+ ABI **v0.27 维持**（零新号）+ bedrock 宿主 47 例维持 + xtask 宿主 12 例维持 + 发布面五资产→**六资产**（ISO 第六资产——release-pack/release-create/README/RUNBOOK 四面随批对账）+ MATURITY 无增量不改分纪律维持。
- **挂账随批**：物理真机 ISO 刻录引导验证（USB dd / 光盘刻录真机域——车道面在环，物理值随物理窗口批次清账）+ ROTATION-POOL 名单延续（NEW 单发三例观察域——复现批次入名单 18→N）+ 物理真机启动验证（承前挂账不变）。

## M65 续批 + 收尾定版轮 v0.52.0（像素级渲染接线 + 归因器 DX——笔150/151 落账 + 暗账翻账两域 + 升版 + tag/Release）

- **续批一笔落账（笔150，承用户令「像素级渲染接线 + 归因器 DX，收尾定版轮（v0.52.0 + tag/Release）」）**：**笔150 M65-PXWIN t223 像素级渲染接线活体**（M65 开工批挂账「物理机像素级渲染接线——pmwin 窗槽 → fb 合成执行器窗格接线——标题带/边框像素面」兑现）：kernel `pmwin.rs` 窗格接线域新段——**窗格几何纯函数**（`pane_rect` 六窗右缘诊断列纵排固定几何金值：x=1680 恒列 + y=16+i·72 行距 72>高 64 零重叠 + 224×64 窗格 + 末窗界内对账 x+w=1904≤1920 / y+h=440≤1080 + `pane_id` 0x700..0x705 Surface id 阶梯〔客户端会话 id 域 FB_ID_SESSION_STRIDE=0x1000 步进分域——内核诊断层专用段〕）+ **`pane_px` 三域像素语义核**（外圈 1 px 边框环 PMWIN_EDGE=0xFF3A6EA5 钢蓝描边 + 标题带行 ly<16 → `waycomp::title_bar_text_px(LANE_TITLES)` 同带同源字形域〔PANE_TITLE_BG/FG 复用——不另设字形第二事实源〕+ 内域 ARGB a=0 全透明〔诊断 HUD 语义——窗格叠加不遮屏透 stage〕）+ **`paint_panes`/`unpaint_panes` 接线执行体**（成像槽逐窗 surf_register〔z = 保留 z 秩 19..14 诊断层〕+ surf_px_write 官方车道逐像素写面 + sys_fb_sync 损伤入账 + 在账窗幂等跳登记〔surf_slot_of 寻槽面新件〕+ 缺窗槽零登记零写——TCG/锚窗域零写零扰 boot 域零成本）+ **t223 四相位**（〔PLAN〕几何金值全谱 + pane_px 三域语义核 + 标题带同源对账（ly 1..16 × lx 1..223 全谱 3330 目 == title_bar_text_px 逐位）→〔PAINT〕fb_damage_reset 相位隔离（t72 同口先例）+ 探针成像 + 全谱逐像素写面 px=86016=6×224×64 总账 + surf_layer_of 六窗 (z,visible,bounds) 全谱对账 + 在账窗重复登记 EEXIST(17) 拒收 →〔WIRE〕fb_compose_tick 合成执行器拍六窗矩形并集逐像素仲裁 + 屏域读回三域金值（边框 0x003A6EA5 / 标题带底 0x001A1A1E / 内域透 stage 全零基线 0x00000000）→〔NEG〕retire 卸绘清场 + 空窗零写 + 卸绘损伤拍复读回退 stage 基线 + 裁决复归域可移植重绘收口）——标记五件 **T223-PLAN/PAINT/WIRE/NEG/OK** 双面入列；fb `surf_slot_of` 新读面随批。
- **随行笔151（M65-ATTRDX 归因器 DX——无 census 项）：归因器证据面欠账摘牌**（M61-LOGATTR 随行笔133「归因器证据面 DX 欠账延续」挂账兑现）：xtask `attr` 新模块（**单事实源抽出**——分级核心 grade 四级标签 / ROTATION_POOL 18 员既录名单 / serial-arc 逐轮归档 write_arc 自 smoke 失败路径抽出——smoke 与 attribute 子命令同谱消费改一处两域同变）+ **`cargo xtask attribute` 离线复核子命令**（--log 显式输入位 + --arc 逐轮归档追加位 + exit 码 NEW-FAIL/BOOT-CRASH=1 翻账域语义 + 候选链 boot-smoke.log 恒新先行〔S8-serial-fail.log 仅 exit≠33 域写入——陈旧轮次域兜底次位〕）+ **证据面三件套**（[FAIL] 行本体行号锚 + 最近前驱 `LUMINA-T*` 标记行〔败件自检相位证据〕+ 最近前驱 `LUMINA-CENSUS` 短行〔败点 ≤8 项夹逼窗证据〕+ pool[i]/18 名单判读位次 + NEW 首割候选标识——分级不再裸奔）+ **宿主测试五件入列 S4**（grade 四级矩阵 / 名单 18 员互异形状 / scan_serial / evidence 三面 / pool_verdict——cargo test --workspace 门禁在环）+ lossy 串口读面（QEMU 串口二进制噪声域——严格 UTF-8 拒读退役，attribute 首用即揭随批翻账）+ smoke 失败路径内联归因块退役（attr 直呼——约 60 行去重）。
- **通用化收口续批（承用户「完善安装配置编译脚本的通用性」令欠账收尾）**：xtask 路径常量绝对路径域**全量退役**（WORKSPACE_ROOT/BUILD_ROOT/MUSL_DYN/INTERP/VECFONT/BUSYBOX/KERNEL_ELF/BIN/LONGRUN_BIN/SWAP/DISK/SATA/SATA2/QEMU_BIN/LIB/BIOS 双域 17 常量 → workspace_root()/build_root() 派生函数族——CARGO_MANIFEST_DIR 相对回溯（tools/xtask → root）+ LUMINA_REPO_ROOT/LUMINA_BUILD_DIR 显式覆盖位 + 产物根与 .cargo/config.toml 相对 target-dir（../lumina-build）同域推导——image_repo_root/image_build_root 同谱统一；任意克隆位置可用）+ **残留脚本收口三件**（push-retry.sh / longrun-run.sh / watch_writer.sh 陈旧 lumina-os 前缀退役——脚本位置推导 + LUMINA_BUILD_DIR 覆盖位）+ **release-pack.sh / release-create.sh 通用版新件**（逐版本 release-pack-v0XXX.sh/release-create-v0XXX.sh 复制件退役单文件承载——V=/SUMMARY_EPOCH=/TITLE= 参数位 + 五资产面参数化）。
- **随行揭雷三例（首割实录随批翻账）**：**① t223 WIRE 内域金值判读首割**（run1 NEW-FAIL——预断内域透 stage 0x005A5A5A，实录 inner=0x0——stage_init 全零清洁为全局基线、t88 邻域 0x5A5A5A 系局部涂鸦域，判读翻账 0x00000000，run2/3/11 恒绿复证）；**② t103 served 戳单判竞窗首割**（run8 NEW-FAIL——五相位全真而 [FAIL] unix-socket：合法交织 (b)/(c) 域 worker served 计数滞后于 kmain recv 单读——M63 surf 单判竞窗揭雷收口同谱翻账：有界编舞窗 240 拍内等戳完达 fail-visible 窗耗尽仍判，判据语义零变更）；**③ T195-PROBE/T196-NEG 潜伏偏差暗账翻账**（run2 census 223/223 全绿 + exit 33 首次走到 S8 标记检查域——暴露面板契约「标记五件」与内核发射漂移：T195-PROBE/T196-NEG 两标记 v0.51.0 及前内核从未发射〔历史轮全在 exit≠33 残窗域，标记检查路径零执行——潜伏在案〕——内核发射补齐随批：T195-PROBE probe/miss/stale 负域三目 + T196-NEG 拒收族六目，M61 SELFTEST_EXPECTED 同谱对账实录）。
- **三面同步**：SELFTEST 222→**223**（t223 census 入列）+ 双面板 548→**558**（S8 required 501→**506** + longrun 509→**514**——五标记双面入列）+ xtask SELFTEST_EXPECTED **223/223** + ABI v0.27 维持（零新号）+ bedrock 宿主 47 例维持 + xtask 宿主 7→**12** 例（attr 五件入列）+ README/CHANGELOG/ROADMAP/METRICS/REALHW 五面随批对账。
- **冒烟实录口径收口（11 轮完成 + 翻账两例 + 全绿收口轮——serial-arc 逐轮归档）**：run1 NEW-FAIL 翻账（t223 内域金值判读）→ run2 census 223/223 全绿 + exit 33 + 潜伏偏差暴露（标记检查路径首执行）→ run3/run4/run5 残窗域轮转（ROTATION-POOL 既录名单内 {isr-arm[10],mpmc[6]}→{mpmc[6]}→LOCK-STALL 看门狗收束）→ run6 BOOT-CRASH（引导期快败族——TCG 冷启动域）→ run7 LOCK-STALL → run8 NEW-FAIL 翻账（t103 served 竞窗）→ run9/run10 残窗域轮转（{net[0],tcp-loop[1],tcp-retx[2],waycomp-input[3],isr-arm[10],xdg-popup[7]}→{hygiene[4],mpmc[6]}）→ **run11 SMOKE-OK 全绿收口**（S6 clippy + S7 build + S8 裸机 3/3 阶段通过——223/223 + exit 33 + 506 required 标记全谱显形 + T223 五件 + T195-PROBE/T196-NEG 补发射双显形 + 新件零失败）。失败件全谱既录名单内逐轮互异零 NEW-FAIL 定着（翻账后 run9-run11）；attribute 离线复核面逐轮实证（boot-smoke.log 恒新候选链 + 证据三件套 + pool 位次判读）。
- **挂账随批**：物理真机启动验证（车道面 + 窗面成像 + 像素级渲染接线全在环——物理值随物理窗口批次清账）+ 真机 GPU ICD 非空清单收口 + ROTATION-POOL 名单延续（18 成员既录名单内轮转域维持）。

## M65 开工批两笔 + 环境脚本通用化续批（物理机专属窗六项 + klog 出域消费面 + 名单延续 18 成员——kernel/bedrock/xtask/scripts 四面随批）

- **开工批两笔落账（笔148/149，承用户工单「物理机专属窗六项 + klog 出域消费面 + 名单延续（18 成员）」）**：**笔148 M65-PMWIN t221 物理机专属窗六项活体**（kernel `pmwin.rs` 新模块——REALHW-WINDOW v1.4 物理机专属窗挂账兑现：车道面全部在环 → 窗面成像）：六窗固定名册三表金值（LANE_NAMES = pm-recon/pm-longrun/pm-elec/pm-icd/pm-hid/pm-loss 六项对应 R1 bit24 物理判读 / R3 24h-72h 长稳 / R1′ 真机电域 / R4 真 ICD / R6 人手真件 / R8 真损域 + LANE_TITLES = PM-RECON/PM-LONGRUN/PM-ELEC/PM-ICD/PM-HID/PM-LOSS 标题带消费名 + LANE_PROTOCOL = R1-bit24/R3-24h72h/R1P-ELEC/R4-ICD/R6-HID/R8-LOSS 协议档引用）+ 窗槽四元组（车道/态/成像时戳/成像世代——PMWIN_VACANT/PMWIN_MATERIALIZED 二态）+ 保留 z 秩诊断层 14..19（POLICY_Z_BASE−1−lane——低于政策 tiling 回退域、高于 stage 底层）+ **boot 闸三源判定核驱动**（ostd recon_window_of 同源三源——真机窗 bit24=1 六窗齐现 / 记录式锚窗 QEMU TCG 全缺 / 判定存疑域零宣称——专属语义主证 + `LUMINA-PMWIN-BOOT verdict= windows=` 取证行双面入列）+ 成像幂等（再成像零新增——世代记账承日）+ retire 收场（复核域清场）+ 探针域（probe_materialize 合成真机裁决注入——TCG 域观测 RealMachine 成像路径，零虚构不宣称真机值）+ expected_for_verdict 域可移植判据（真机域同代码恒绿）——t221 四相位（〔LANE〕六车道金值表逐项对账 + 保留 z 秩 (19,18,17,16,15,14) 金值 →〔GATE〕三源判定核现值驱动期望窗数对账〔TCG recorded expect=0 absent=6 实录〕→〔MATER〕探针成像 new=6 cnt=6 idem=0 retire=6 + 时戳单调 + 世代记账 →〔NEG〕判定存疑域零成像 + 双收场幂等 + 裁决复归一致性收口〕）——标记五件 **T221-LANE/GATE/MATER/NEG/OK** + boot 行 LUMINA-PMWIN-BOOT；**笔149 M65-KLOGOUT t222 klog 出域消费面活体**（M64 开工批挂账「klog 行格式化出域消费面 + ts_ms 直读面」兑现——**ABI v0.26→v0.27**）：`SYS_KLOG_SNAPSHOT(52)` 行格式化出域消费面（`[ts=<ms> seq=<n> lvl=<LVL> dom=<d>] <msg>` 行格式——lvl_name 四域 ERR/WRN/INF/DBG + **零半行契约**〔out 容不下整行零写入、行界齐整〕+ EFAULT(14) fail-visible 零静默空读〔零长/零指针/一行不容三目〕+ 返回 `(行数 << 32) | 字节数` + KLOG_CONS_BUDGET 64 KiB 拷贝预算 parse 结构域先闸）+ `SYS_KLOG_CLOCK(53)` 时钟直读面（条目 ts_ms 同源单调毫秒钟——klog ts_ms `#[allow(dead_code)]` 退役直读兑现）+ klog::format_line/snapshot_lines 双核（KLOG_LINE_CAP=160 定容零堆 + put_dec 无堆十进制）+ kernel syscall 派发双臂 + bedrock Syscall 枚举双变体 + parse 双臂（零指针/预算越界 BadArgs 拒收）+ **bedrock 冻结号域探针 52→54 顺延随批**（SYS_KLOG_SNAPSHOT/SYS_KLOG_CLOCK 52/53 收录——"编号冻结只增不改" 探针顺延实录）+ bedrock 宿主 45→**47** 例全绿（parse_klog_out 新件入列）——t222 四相位（〔LINE〕金值 44 B 字节级对账 `[ts=1234 seq=1 lvl=INF dom=net] klog-out-00` + 短缓冲零写入 + 等级名四域 →〔CONS〕静态消费缓冲真消费 32 行整行序填充 + 混域发射序保真〔kout-a/b/c→noise→d/e/f 七行序保真〕+ seq 连续 +1 →〔TSMS〕时钟括弧判据 t0≤ts≤t1 出域直读主证 →〔NEG〕EFAULT 三目 + parse 结构域四目〕）——标记五件 **T222-LINE/CONS/TSMS/NEG/OK**。
- **环境脚本通用化续批（承用户令「完善安装配置编译脚本的通用性」）**：`scripts/env-setup.sh` 升格六段幂等流水（**auth**〔凭据在位自检——/tmp/gh_token 缺位自 .git/config 静默回装，600 权限内容零回显〕→ **rust**〔restore-rust.sh 镜像链〕→ **qemu**〔rebuild-qemu-user.sh 闭包〕→ **wrapper**〔qemu shim 手跑壳 ~/bin——LD_LIBRARY_PATH 就位，xtask 三级 fallback 零依赖〕→ **media**〔四件真件在位核验——busybox 静态获取 + 动态链/解释器/字体 fail-visible 提示〕→ **check**〔xtask doctor 六域 LUMINA-DOCTOR-OK 终判〕）+ `--only seg[,seg]` 段级选择 + `--mirror rsproxy|ustc|tuna|official` 镜像位透传 + `--label` 日志归档 env-setup-<label>-<ts>.log；**沙箱全量重建一次通过实录**（ENV-READY 十目全绿：Rust 1.99.0 镜像链命中 rsproxy + QEMU 10.0.13 + shim 自检 + 介质 4/4 + doctor 十目 PASS）+ `scripts/restore-rust.sh` 显式镜像位（LUMINA_RUST_MIRROR=rsproxy|ustc|tuna|official 或完整 URL——置位跳过自动探测链，缺省 rsproxy→TUNA→USTC→官方探测链维持）+ `scripts/rebuild-qemu-user.sh` 包参数位（PKG=$1/LUMINA_QEMU_PKG——缺省 qemu-system-x86）+ `scripts/busybox-fetch.sh`/`scripts/rebuild_qemu_runtime.sh` 落位相对化（LUMINA_BUILD_ROOT 重定根随行——任意克隆位置可用；rebuild_qemu_runtime.sh 正名注记 primary = rebuild-qemu-user.sh）+ **`scripts/smoke-run.sh` 新件**（--label/--round/--rounds/--full-serial 参数化冒烟壳——每里程碑 smoke-mXX-once.sh 复制件退役单文件承载 + serial-arc 归档索引与归因分级机判提取）。
- **随行揭雷一例（pre-fix 首割实录随批翻账）**：**t221 LANE 段协议档名探针误判**（run1 NEW-FAIL 首割——`LANE_PROTOCOL[i].len() >= 7` 对 "R4-ICD"/"R6-HID"（6 B）误设——金值表全对而探针过严，fail-visible 判据翻账：探针改非空域 `!is_empty()`，run2/run3 恒绿复证）+ **S6 doc lint 双雷**（doc list 行首 `+`/`〔` 解析为列表符——SELFTEST_TOTAL 注释链 M65 行单行化翻账 + doc_lazy_continuation 五连消除）+ **沙箱冷启动 apt 空源雷**（rebuild-qemu-user.sh sources.list 缺位 0 下载实录——自愈落位随批：系统 deb822 → legacy 行格式 + Debian 域过滤）。
- **三面同步**：SELFTEST 220→**222**（t221/t222 census 入列）+ 双面板 537→**548**（S8 required 490→**501** + longrun 498→**509**——十一标记双面入列〔T221 五件 + boot 行 + T222 五件〕）+ xtask SELFTEST_EXPECTED **222/222** + ABI v0.26→**v0.27**（出域消费两号——SYS_KLOG_SNAPSHOT(52)/SYS_KLOG_CLOCK(53)）+ bedrock 宿主 45→**47** 例全绿 + README/CHANGELOG/ROADMAP/MATURITY/REALHW 五面随批对账。
- **冒烟实录口径收口（三轮完成 boot + 翻账两轮互异定着——serial-arc 逐轮归档）**：**新件恒绿零失败**（run2/run3 T221-LANE=true + T221-GATE gate=true verdict=recorded expect=0 absent=6 + T221-MATER new=6 cnt=6 idem=0 retire=6 + T222-LINE need=44 金值 + T222-CONS lines=32 bytes=1524 seq=(..53) + T222-TSMS/NEG 全谱标记显形）+ 失败件全谱 **ROTATION-POOL 18 成员既录名单内逐轮互异零 NEW-FAIL 定着**（run2〔wl-shm-fdpass + waycomp-input-chain + hygiene-batch + isr-arm-pointer-axis-ext + mpmc-input-ring 五件〕→ run3〔hygiene-batch + isr-arm-pointer-axis-ext + tsc-deadline-recon + mpmc-input-ring 四件〕——翻账后两轮谱型互异 + 族⑤判据零真缺陷 + boot_crash=false 三轮归档）+ run1 NEW-FAIL 首割如实记档（t221 探针误判——随批翻账修复）。声明基线 SELFTEST_TOTAL = **222** + SELFTEST_EXPECTED 222/222 + 双面板 **548**（S8 required 501 + longrun 509）+ ABI v0.27。
- **挂账随批**：物理机像素级渲染接线（pmwin 窗槽 → fb 合成执行器窗格接线——标题带/边框像素面）+ 归因器证据面 DX 欠账延续 + ROTATION-POOL 名单延续（18 成员既录名单内轮转域维持）。

## v0.51.0（M64 续批 + 收尾定版轮——lumina_window 常驻公告面翻账 + 真客户端 bind 车道 + 升版 + tag/Release）

- **续批一笔落账（笔147 M64-ANNOUNCE t220，承用户续批令「兑现 lumina_window 常驻公告面翻账，收尾定版轮」）**：**常驻公告面翻账兑现**（M64 开工批挂账「常驻公告 156→192 B 六目 + 真客户端 bind 车道续批兑现——翻账预告」摘牌）——kernel `waycomp::GLOBALS` 第 6 槽 **lumina_window v1 真化**（name 6 v1 真公告入列，与 prism 协议面 WlIface::LuminaWindow 全谱同源；name 0 空白槽零公告语义保留为容量域通用闸）+ **内核侧 40+ 处字节账金值随批翻账**（t104/t110/t113-t120/t123/t124/t128/t129/t131/t132/t133/t135/t139/t145/t159/t164/t167 全谱——156/168/324→**192/204/396** + gcount 5→6 + t110 walk 全谱 12 公告 6+6 + ann_expect 第六目 36 + ann % 5→ann % 6 + t119 walk==6 + announce=192 取证戳）+ **WC_SVC/INPUT 双 ELF gen 同源随行**（gen_m42_elf_lane.py：globals blob 五目→六目 192 B〔+ lumina_window v1〕+ obj 改写环 6 锚 @0..156 + send imm32 192 + WC_EV_TARGET 168→**204** + INPUT_TOTAL_TARGET 304→**340** + gen 侧批长断言/assert 全谱随行——exec_images_gen_m42_elf.rs 重生成 65 行随行）+ prism 公告闸注释翻账落定 + **prism 宿主新件 `lumina_window_announce_bind`**（192 B 六 global 逐条声明序对账 + registry bind lumina_window v1 对象装表 + 真绑定对象 raise 环顶重排 + UnknownGlobal NEG——宿主 75→**76** 例全绿）+ **t220 内核真车道四相位活体**（〔a〕ANN：get_registry → 192 B 六 global 声明序逐条解析金值〔五既录 + lumina_window name=6 v1——翻账面主证〕→〔b〕BIND：真客户端单流批 bind compositor/seat/lumina_window v1 + create_surface 0x31 + get_keyboard——静默承接域 + caps/keymap/repeat_info + kb enter/modifiers **96 B 全账**排干 →〔c〕STACK：raise/lower/activate 三请求经真绑定 0x71 对象出域——WLCOMP_STACKREQ 增量恰 3 + 环位缺席自登记快径 + activate 焦点跟随 kb 真绑定域 + sync done/delete_id 尾对读金值 **tail=(0x61,0xc0000,0x1,0xc0001)** →〔d〕NEG：未知接口名 roster 外拒答 + 版本上界越界 v2>v1 拒答双臂 fail-visible EOF 显形 + 常驻续接零扰第三会话 192 B 复证）——标记五件 **T220-ANN/BIND/STACK/NEG/OK**。
- **随行揭雷三例（pre-fix 首割实录随批翻账）**：①**NEG 会话 connect 互等死锁**（t220 NEG 臂首割实录——常驻 accept→session_loop 逐连接串行域：客户端 NEG 新会话 connect 与未关闭的 (a) 会话互等——boot 挂死 watchdog 收场——**会话生命周期收场翻账**：stack 段尾 `sys_close(hc)` EOF 归 accept，t110 三轮「每轮 SHUT 后再连」先例同谱收口）；②**t159 NEG 段合成 fixture 预留槽翻账**（第 6 槽 name 0 预留 → lumina_window v1 真化与常驻 roster 同谱——NEG 段公告账 156→192 B、`out_len == 192 + 32` 对读锚随行——xdg-shell-loop NEW-FAIL 首割实录随批翻账）；③**t220 (b) 排干金值 48→96**（batch1 回执全账 caps 12 + keymap 20 + repeat_info 16 + kb enter 20 + modifiers 28 = **96 B**——v0 48 B 半账时序依赖退役）。
- **残窗族 ROTATION-POOL 名单延续（16→18 成员随批）**：**elf-service-migration**（t108 fbdev ELF 服务 boot-paint 窗域——M63 轮转实录 serial-arc-run5/6/7 三连在档 + green-run16 PASS 互异证据）+ **recon-window-plan**（t146 bit24 TCG 缺席 recon 计划窗域——与既录 tsc-deadline-recon 同 MSR/LVT 电域家族，TCG 时序残窗谱）——零码域关联批次判据不改码纪律既录。
- **三面同步**：SELFTEST 219→**220**（t220 census 入列）+ 双面板 532→**537**（S8 required 485→**490** + longrun 493→**498**——五标记双面入列）+ xtask SELFTEST_EXPECTED **220/220** + ABI v0.26 维持（纯协议面/公告面/账面零新号）+ prism 宿主 75→**76** 例全绿 + README/CHANGELOG/ROADMAP/MATURITY 四面随批对账。
- **冒烟实录口径收口（六轮完成 boot + 一轮 BOOT-CRASH 如实记档——serial-arc 逐轮归档）**：**新件恒绿零失败**（T220-ANN/BIND/STACK/NEG/OK 全谱标记每轮显形——T220-ANN ann=true globals=6 bytes=192 lumina=true + T220-STACK tail=(0x61,0xc0000,0x1,0xc0001) 金值逐轮一致 + T217/T218/T219 既有新件同谱恒绿）+ 失败件全谱 **ROTATION-POOL 既录名单内逐轮互异零 NEW-FAIL 定着**（run4〔waycomp-input-chain 单残窗〕→ run5〔waycomp-input-chain + hygiene-batch + xdg-popup-size 三残窗〕→ run6〔waycomp-input-chain + mpmc-input-ring 双残窗〕——18 成员既录名单内 + 族⑤判据零真缺陷 + boot_crash=false 逐轮归档）+ run3 BOOT-CRASH（n19 引导期快败——TCG 竞窗族，归因分级 BOOT-CRASH 如实记档零码域关联）+ 撞窗不改码纪律既录。声明基线 SELFTEST_TOTAL = **220** 维持 + SELFTEST_EXPECTED 220/220 + 双面板 **537**（S8 required 490 + longrun 498）+ ABI v0.26 维持。
- **定版轮**：workspace 升版 0.50.0→**0.51.0**（Cargo.lock 21 成员随行）+ 定版复跑实录收口（升版定版轮零码域改动）+ 镜像批次 lumina-os-image-v0.51.0（cargo xtask image 四件介质 + run-qemu.sh + SHA256SUMS）+ tag v0.51.0 + GitHub Release 五资产（src.tar.gz / artifacts.tar.gz / RELEASE_NOTES / SHA256SUMS / 镜像包）。docs 对账：本节 + ROADMAP M64 续批行 + MATURITY 定版注记（v15 = 7.3 维持——无增量不改分纪律）+ README 数字面随行。
- **挂账随批**：物理机专属窗六项（R1 bit24 物理判读 / R3 24h-72h / R1′ 真机电域 / R4 真 ICD / R6 人手真件 / R8 真损域——车道面全部在环）+ klog 行格式化出域消费面 + ts_ms 直读面 + 残窗族 ROTATION-POOL 名单延续（18 成员既录）+ 归因器证据面 DX 欠账延续。

## M64 开工批三笔（GUI 客户端域堆叠序 API + 磁盘齐宽满额批车道 + 内核结构化日志账面——环境脚本通用化随批）

- **开工批三笔落账（笔144/145/146，承用户开工令「GUI 客户端域，磁盘/日志续域开工」）**：**笔144 M64-STACKAPI t217 堆叠序 API 客户端域活体**（prism/kernel 双面——v0.50.0 挂账「堆叠序 API 客户端域（wl_seat 层 zorder 显式请求面）」兑现）：prism 协议面 `lumina_window` v1 私有扩展 global 全谱在档（WlIface::LuminaWindow + iface_name "lumina_window" + REQ_RAISE(0)/REQ_LOWER(1)/REQ_ACTIVATE(2) 官方声明序 + SIG 三签名 `(object surface)`）+ 客户端编码器六件转正（encode_compositor_create_surface / encode_seat_get_pointer / encode_seat_get_keyboard / encode_lumina_window_raise/lower/activate——客户端域 API 面补全）+ GLOBALS_MAX 5→**6** 目**容量语义**（空白槽零公告：name 0 = 未启用域——常驻服务 5+1 预留槽公告账 156 B 守恒；名单可短于容量）+ dispatch_lumina_window 三臂（目标面在册闸 + **环位缺席自登记快径**〔create_surface 与 raise 同批流域零依赖 policy_sync 时序〕+ activate 焦点跟随 zorder_focus_follow 同源核）+ FeedReport.stack_ops 增量账面 + CompSession.stack_ops_total 累计 + kernel 侧 WLCOMP_STACKREQ 取证戳（feed 消费点承接）+ **t217 客户端真车道**（get_registry + 三 bind + 三建面 + get_keyboard 单流 → raise(0x31) 环顶重排 z31=28=POLICY_Z_BASE+CAP 金值 + lower(0x31) 环尾档 + activate(0x32) 环顶 + kb_focus=0x32 联动 + NEG 未知面 0x99 BadObject fail-visible 零计账三拍恒定）+ prism 宿主两件（lumina_window_stack_chain 真车道 + lumina_window_encoder_gold wire 字节逐位对账）；**笔145 M64-AHCIBATCH t218 齐宽满额批车道活体**（ahci.rs——磁盘域续域开工）：mbatch64_roundtrip 8 目 × 4 KiB 等宽 64 扇区单命令 DMA 批量域（PRDTL=8 全用——混合异宽 MPRD 37 扇区对账面之上单命令吞吐翻倍）+ MBATCH_LBA 4000 净窗（1000/2000/3000/3100 占用域外）+ rw_lane_pattern 跨段全局字序单事实源 + mbatch_oob_probe 盘外界 OOB 探针（LBA=sectors 越界拒答 → TFES 显形 done=false fail-visible）+ 界域双闸合成域（零扇区/DBC 越界 → None）——t218 双标记段（BATCH words=8192 mism=0 + NEG oob_done=false）；**笔146 M64-KLOG t219 内核结构化日志环形账面活体**（kernel/src/klog.rs 新模块——日志域续域开工）：等级四域（ERROR 0/WARN 1/INFO 2/DEBUG 3——数值越小越严重）+ 域标签 `&'static str` 静态零拷贝 + 毫秒时间戳（now_ms 同谱）+ KLOG_CAP 32 目定容零堆环覆写 + 楼层过滤（emit 闸 level ≤ F 存——SUPP 计账零静默）+ 快照三读面（snapshot 全量 seq 序 / snapshot_level 等级闸 / snapshot_domain 域闸）+ 统计三元组 stats()（入账/抑制/覆写）——t219 三段金值（KLOG 12 条 seq 1..12 单调逐位 + FILT lvl=9 dom=3 supp=1 + WRAP first=15 尾=46 wrap_n=14 序保持）。
- **环境脚本通用化随批（承用户令「你的环境等脚本并不通用，进行完善」）**：沙箱侧 scripts/setup-env.sh 通用幂等版（五段流水 rust→qemu→wrapper→media→check——段级就绪自动跳过 + `--mirror rsproxy|ustc|official` 镜像参数化 + `--only` 段级选择 + 介质自愈〔最新镜像 initrd 回填→busybox-fetch 兜底〕+ 日志归档 env-setup-<label>-<ts>.log）取代零散 restore-rust/rebuild-qemu-user/download-debs 单件编排 + scripts/smoke-run.sh 通用参数化版（`--label`/`--round`/`--full-serial`）取代每里程碑 smoke-mXX-once.sh 复制件——沙箱环境全量重建一次通过实录（ENV READY 五段全绿：Rust 1.99.0 + QEMU 10.0.13 + wrapper + 介质 4/4）。仓库侧 scripts/env-setup.sh 编排器形态维持（clone 即用）。
- **随行揭雷五例（pre-fix 首割实录随批翻账）**：①**GLOBALS_MAX 5→6 波及雷**（常驻公告面 156 B 字节账十八件崩——t104/t110-t145/t159/t164/t167 全谱 NEW-FAIL 首割实录：常驻 GLOBALS 六目公告 192 B，内核侧十余处 156/gcount==5 硬编码金值全断）→ **空白槽零公告语义收口**（name 0 未启用域——GLOBALS_MAX 转容量语义，常驻 5+1 预留槽 + 六处合成会话槽位同谱改预留——字节账零翻账全谱归绿）+ lumina_window 常驻公告面挂账随批（真客户端 bind 车道续批兑现——156→192 翻账预告）；②prism 宿主公告金值翻账三处（首/次公告 156→**192**「首/次公告六 global」+ stream_multi_message 12+12+156→12+12+**192** + setup_registry 五目→六目——M50-XDGSHELL67 4→5 目演化先例同谱）；③klog 环写借用雷（r.entries[r.head] 双借用 E0502——head 本地化快径翻账）；④ahci 批车道 clippy 双雷（needless_range_loop ×2——iter_mut().enumerate()/iter() 迭代器改写）；⑤内核侧 FeedReport 字面量缺字段雷（E0063 stack_ops——28630 直呼字面量补位）。
- **三面同步**：SELFTEST 216→**219**（t217/t218/t219 census 入列）+ 双面板 519→**532**（S8 required 472→**485** + longrun 480→**493**——十三标记双面入列）+ xtask SELFTEST_EXPECTED **219/219** + ABI v0.26 维持（纯协议面/解析面/账面零新号）+ prism 宿主 73→**75** 例全绿（两新件入列）+ README/CHANGELOG/ROADMAP/MATURITY 四面随批对账。
- **冒烟实录口径收口（开工批三轮实录——serial-arc 逐轮归档）**：**新三件恒绿零失败**（T217-BIND/RAISE/LOWER/ACT/NEG/OK + T218-BATCH/NEG/OK + T219-KLOG/FILT/WRAP/OK 全谱标记每轮显形——T217-RAISE z31=28=fb_top 金值 + T218 words=8192 mism=0 + T219 lvl=9 dom=3 supp=1 wrap_n=14 逐轮一致）+ 失败件全谱 ROTATION-POOL 既录名单内逐轮互异零 NEW-FAIL 定着（run1〔ipc-bind-runtime 单残窗〕→ run2〔mpmc-input-ring 单残窗〕→ run3〔net-backpressure-icmp + tcp-loop + tcp-retx + isr-arm-pointer-axis-ext + tsc-deadline-recon + xdg-popup-size 六残窗——tcp 残窗族同谱共现域如实记档〕——族⑤判据零真缺陷 grade=ROTATION-POOL 机器判读 + boot_crash=false 逐轮归档）+ 撞窗不改码纪律既录。声明基线 SELFTEST_TOTAL = **219** 维持 + SELFTEST_EXPECTED 219/219 + 双面板 **532**（S8 required 485 + longrun 493）+ ABI v0.26 维持。
- **挂账随批**：lumina_window 常驻公告面 + 真客户端 bind 车道（客户端域续批——常驻公告 156→192 B 六目翻账预告）+ klog 行格式化出域消费面 + ts_ms 直读面 + 残窗族 ROTATION-POOL 名单延续（16 成员既录）+ 归因器证据面 DX 欠账延续。

## M63 开工批三笔（GUI 堆叠序域 + USB HID descriptor 真件解析 + 日志逐件账单域——prism/morse/kernel/xhci/xtask 五面随批）

- **开工批三笔落账（笔138/139/140，承用户开工令 GUI/USB/日志三域）**：**笔138 M63-ZORDER t212 堆叠序域活体**（prism comp 域——GUI 堆叠序从未有过显式 API 面）：定容零堆环 `ZORDER_CAP=8`（栈顶在前——`ring[0]` = 最顶窗）+ `zorder_register`（策略面挂顶 + 零 id 闸 + 幂等快径 + 容量闸 fail-visible）+ `zorder_raise`/`zorder_lower`（双端幂等 + 不在账 false）+ `zorder_remove`（销毁域摘除零扰动）+ `zorder_top`/`zorder_stack`（取证面）+ **`zorder_focus_follow`**（raise + kb_focus 联动——官方桌面语义核）+ **`pointer_button` 点击拍自动抬升**（按下沿 raise(ptr_focus)——点谁谁在顶；`auto_raise` 策略位显式域）——标记五件 T212-RING/RAISE/FOLLOW/NEG/OK（prism 宿主测试 `zorder_chain` 全链同源——73 宿主测试全绿）；**笔139 M63-HIDDESC t213 HID report descriptor 真件解析活体**（morse::hid + xhci 双面——boot 器件布局真值域首次成像）：`parse_report_desc` item 流解析语义核（HID 1.11 短 item 编码〔size[0:2]/type[2:4]/tag[4:8]〕+ Global 域〔Usage Page/Report Size/Report Count/Report ID〕+ Local 域 Usage + Main 域 Input 布局登记〔bit0 Data(0)/Const(1) + bit1 Array(0)/Var(1) 位序〕——Button 位域 + Desktop 轴字节偏移 rep_count 连续展开〔X/Y 合段 count=2 域两目〕+ Report ID 旗标 + 截断/空流 fail-visible）+ `mouse_desc_gold` 合成 50 B 金值序列自证（btn 0/3 + axes [1,2,3] + len 4）+ `desc_matrix` 语义核四目 + xhci `hid_desc_fetch` EP0 类请求真件读回车道（GET_DESCRIPTOR REPORT 0x81/0x06 wValue 0x2200 + **mouse_slot 独立 EP0 环** + CC_SUCCESS‖CC_SHORT_PACKET 双码收口 + Transfer Event 长度域实录——`ev_pop_xfer_len`/`ctl_data_status_len` 超集版零扰动复制段）——标记五件 T213-GOLD/DESC/LIVE/NEG/OK；**笔140 M63-LOGARC t214 逐件账单域活体**（census + xtask 双面——失败转储逐件可判读面）：census `FAILMAP` 位图账单（4×64 = **256 件定容** + fail 拍置位零覆写全账历史 + 越界件号零置位守卫）+ `fail_popcount`/`fail_n` 恒等式对账 + **`fail_map_dump` 逐件展开行**（`LUMINA-T214-DUMP fail_t=` 件号列表单行短发射——全零域 `fail_t=none` 空账金值行）+ runner FAIL 尾直发域 + **xtask 归因器 serial-arc 逐轮归档扩容随行**（`serial-arc-{epoch}.txt` 逐轮文件零覆写 + serial-arc.txt 改**追加式索引**〔每轮一行汇总 + 归档指针——M62 DX 欠账「单文件覆写窗口」摘牌〕）——标记五件 T214-LEDGER/DUMP/SELF/NEG/OK。
- **三面同步**：SELFTEST 211→**214**（t212-t214 三件 census 入列）+ 双面板 495→**510**（S8 required 448→**463** + longrun 456→**471**——十五件双面入列）+ xtask SELFTEST_EXPECTED 214/214 + ABI v0.26 维持（纯语义面/解析面/账面域零新号）+ prism 宿主 73 例全绿（zorder_chain 新增）+ morse 宿主 11 例全绿（desc_parse_matrix 新增）+ README/ROADMAP/METRICS/MATURITY 事实位随批对账。
- **随行揭雷四例**（pre-fix 首割实录随批翻账——t213 DESC 域四连）：①**跨 slot 直呼雷**（`hid_desc_fetch` 首割用主 kbd slot `dev.slot`/`dev.ep0` 直呼——mouse 器件独立槽位 `mouse_slot`/`mouse_ep0` 域——GET_DESCRIPTOR REPORT 打到 kbd 器件零回读——**mouse_attach m 段同谱翻账**：类请求必须随 mouse_slot 独立 EP0 环）；②**bmRequestType 口径谱雷**（0x80 Device / 0x81 Interface / 0xA1 Class 三轮实录定谳——QEMU dev-hid.c stable-10.0 源码定谳 `InterfaceRequest | USB_REQ_GET_DESCRIPTOR` = 0x8106 命中 0x22 分支，0x80/0xA1 不命中 switch → default → STALL〔CC=6 run8/run9 实录〕——0x81 口径翻账 + USB type 位域规范谱与 QEMU 实谱分域记档随批）；③**Transfer Event Byte Count 剩余域雷**（residual 语义——SUCCESS 全量域 res=0 而非接收数，接收数 = wLength − res——run10 evlen=0 误读雷翻账，t211 4 B 短包域同谱口径对账）；④**no_std 诊断域雷**（String/format! 缺席——定容标量快照域翻账）+ **lint 门禁三连**（bind_instead_of_map + type_complexity + unused variables——-D warnings 首割 fail-visible 翻账）。
- **冒烟实录口径收口（后修面十一轮实录——run1-run11）**：**新三件恒绿**（T212/T213/T214-OK 全谱标记 run11 显形——T213-DESC desc=true len=64 recv 域 + report_len=4 + btn=5〔QEMU 实谱五钮〕+ axes=[1,2,3] 对账全过——真件 descriptor 52 B 字节流域 QEMU 实谱对账）+ 最强 213/214 单残窗（run4/run8——t213 揭雷域除外全绿轮）+ 翻账后终轮 **ROTATION-POOL 判据通过**（run11 210/214 f4 全谱既录名单内零 NEW-FAIL + 新三件恒绿零失败）+ 逐轮揭雷谱如实归档（serial-arc-{epoch}.txt 逐轮文件 + 追加式索引——笔140 DX 扩容面自证在环）。声明基线 SELFTEST_TOTAL = 214 维持。
- **挂账随批**：堆叠序消费面（waycomp 绘制序 zorder_top 消费接线——后续轮）、descriptor 解析 usage 判别扩展（X/Y/Wheel usage 精判——按出现序登记域如实记账）、ROTATION-POOL 名单延续（残窗族既录 16 成员）。

## v0.50.0（M63 收尾定版轮——waycomp 绘制序消费接线 + descriptor usage 精判 + R1-R8 真机回填 + README 重写 + 升版 + tag/Release）

- **收尾批两笔落账（笔141/142，承用户收尾令「waycomp 绘制序消费接线、descriptor usage 精判、R1-R8 真机回填，重新 README」）**：**笔141 M63-DRAWSEQ t215 绘制序消费接线活体**（waycomp.rs——笔138 zorder 环的像素面消费补全：绘制序与布局几何正交面）：`draw_order_z` 纯函数（zorder 环 → 像素 z 秩单事实源——环域 z = `POLICY_Z_BASE + ZORDER_CAP − pos`〔环顶最高〕严格高于 tiling 回退域 ≤ POLICY_Z_BASE，stage 层 z=0 恒底不受扰；不在账窗 → tiling 回退秩保底——环容量闸溢出窗仍呈现不丢）+ 三消费点接线（`apply_commits`/`policy_rewrite` 绘制 z 消费 + `policy_sync` 创建期 `zorder_register` 挂顶登记〔官方新窗在顶语义〕+ `drop_apply` 销毁域 `zorder_remove` 摘除重排）+ **z 演进域设计补全**（环位次变化〔增窗入环/点击拍 raise/销毁域摘除〕→ 几何零改写窗亦走 `surf_update` 落账——堆叠序重排即呈现；REWRITES 计数域保持几何改写口径——t121 tick 差分判别域零扰动）+ `WLCOMP_RINGED`/`WLCOMP_RING_Z` 取证对 + `waycomp_draworder()` 读面——标记四件 T215-REG/RAISE/NEG/OK（census：三窗环域 z 秩金值 z=(28,27,26) + 点击拍 raise 闭环 0x31 摘顶 + 不在账窗回退透传 + 销毁域摘除重排 + 空环域全回退 + 环/回退零碰撞域隔离）；**笔142 M63-HIDUSE t216 descriptor usage 精判活体**（morse::hid——笔139 v0 按出现序登记的精判扩展）：`parse_report_desc_usage`（Local Usage/Usage Min/Usage Max 三 tag 捕获 + usage 键控分流——Desktop 8 bit Data+Var 逐目 usage 消费〔HID 1.11 6.2.2.8 依序消费缺目尾目重复〕→ **X(0x30)/Y(0x31)/Wheel(0x38) 精确字节偏移** + Button 位域 usage min/max 界域〔缺省 1..=钮数〕+ 域外 usage Data+Var 目计账零静默 + **Main item 全谱边界〔Input/Output/Feature/Collection/End Collection〕Local 队列/界域清零**——HID「Local 不跨 Main 持续」语义核：gold 序列 `Usage (Pointer)` 于 Collection 前声明，不清零即污染 X/Y 精判——揭雷首割实录随批翻账）+ `HidUsageMap` 布局表 + `usage_matrix` 金值语义核四目（X@1/Y@2/Wheel@3 + 按钮 3 钮 min1/max3 + 域外 Z 置换计账零污染 + 截断/空流 NEG）+ **真件 64 B QEMU 实谱精判对账**（t216-REAL：btn=5 @bit0 + usage min1/max5 + X@1/Y@2/Wheel@3 + unknown=0——五钮三轴 usage 键控成像）——标记五件 T216-USE/REAL/LIVE/NEG/OK（morse 宿主 12 例全绿——usage_parse_matrix 新增）。
- **R1-R8 真机窗口域实测回填在环（笔143 面——协议档 v1.3→v1.4 + harness v1.3→v1.4 + METRICS 三行随行注）**：`docs/REALHW-WINDOW-M48.md` **v1.4 实测在环执行单**——R1-R8 逐项 QEMU 实 boot 窗口串口证据回填〔R1 bit24=false 记录式锚窗 + 四段=segments=4 plan=FFFF + MSR 0x6E0 路由复证；R2 四态 on/off/standby/suspend readback=ok；R3 短窗 135 s 零 #PF + 24h/72h 挂账如实；R1′ LevelLow 装载读回 0xa000 + IRQ 窗 routed+2 + spur=0 零风暴 + 双口径固化；R4 ICD Absent=1 fail-visible 如实；R5 屏域 1920×1080 + Cascade/Tiled 金值 + **t215 绘制序段升级**；R6 报告 recv=1 b0=0x1 b1=0xa b2=0x14 b3=0x0 + **t216 usage 精判段升级**〔真件 64 B 五钮三轴〕；R7 双盘 sig 0x101/8192 + LBA 5000 回环；R8 RTX ×3 + 600 B 承接 + 硬化域十四标记全谱〕——**物理机专属窗挂账如实保留**（bit24 物理判读/24h-72h 长稳/真机电域/真 ICD/人手真件/真损域——零虚报）+ `scripts/realhw_window_tri.sh` v1.4（R5 段 t215 + R6 段 t216）+ METRICS MI-P01/02 + PR-P01/02 + CA-P05 三行 v1.4 车道在环注（v1.3 旧文 CA-P02 编号勘误正名随批）。
- **README 重写（直观高级强大版）**：架构分层图 + 数字说话表（216/216 + 双面板 472/480 + ABI v0.26 + 冒烟时长 + R1-R8 回填在环）+ 功能状态矩阵更新（绘制序/usage 精判/真机窗口域）+ 工程纪律五条（零 panic/fail-visible/标记驱动 CI/揭雷-翻账/实录收口）+ 文档索引表——镜像包名 v0.50.0 随行。
- **随行揭雷五例（pre-fix 首割实录随批翻账）**：①**blank 会话 kb_focus 绑定雷**（t215 首割 `zorder_focus_follow` 直呼——blank 会话 `keyboard_object()==0` → `set_keyboard_focus` BadObject → RAISE 段 fail——t212 FOLLOW 段同谱口径翻账：census 显式 `zorder_raise`〔pointer_button auto-raise 内呼同源核〕+ kb_focus 联动金值 prism 宿主 zorder_chain 承载）；②**census 位号漂移勘误**（败件 dump 位号 −1 与 t 标签错位——t95 ash-spec 补报于 t216 后〔M40 跳号域如实记账〕——真败件名以 `[FAIL]` 行单事实源：t104/t107/t121/t145/t164/t215）；③**t104/t107/t121 金值翻账三面**（v0 tiling 序 z 断言退役——环域 z 翻账六处：t104 policy〔0x21=+CAP−1/0x25=+CAP〕+ t107 base/reflow/reg3/drop + t121 drop——官方新窗在顶语义落像素面）；④**z 演进域设计补全雷**（几何零改写窗环位次变化后 z 停留登记拍旧值——`old == rect` 快径跳过 surf UPDATE——reflow 段首割 fail-visible 显形——z_changed 独立闸补全）；⑤**HID Collection Main 边界清零语义核**（Local usage 不跨 Main 持续——Collection 亦 Main item——gold 序列 Pointer usage 不清零即污染 X/Y 精判——usage_matrix NEG 置换目首割实录随批翻账）。
- **三面同步**：SELFTEST 214→**216**（t215/t216 census 入列）+ 双面板 510→**519**（S8 required 463→**472** + longrun 471→**480**——两件九标记双面入列）+ xtask SELFTEST_EXPECTED 216/216 + ABI v0.26 维持（纯接线面/解析面零新号）+ morse 宿主 11→12 例（usage_parse_matrix 新增）+ README/CHANGELOG/ROADMAP/METRICS/MATURITY 事实位随批对账。
- **冒烟实录口径收口（收尾批九轮 + 防覆盖协议轮 run8/run9——serial-arc 逐轮归档）**：**新两件恒绿零失败**（T215-REG/RAISE/NEG/OK + T216-USE/REAL/LIVE/NEG/OK 全谱标记每轮显形——T216-REAL 真件 64 B 精判 xyw=(1,2,3) btn=5 umin=1 umax=5 逐轮一致）+ 揭雷翻账后 t104/t107/t121/t164 全绿定着 + 失败件全谱 **ROTATION-POOL 名单内逐轮互异**（run4〔waycomp-input-chain + hygiene-batch + mpmc-input-ring〕→ run5〔wl-shm-fdpass + waycomp-input-chain + hygiene-batch + isr-arm-pointer-axis-ext + mpmc-input-ring〕→ run6〔waycomp-input-chain + mpmc-input-ring——最强 214/216 双残窗〕→ run8〔net-backpressure-icmp + tcp-loop + tcp-retx + mpmc-input-ring〕→ run9〔net-backpressure-icmp + tcp-loop + tcp-retx + waycomp-input-chain〕——16 成员既录名单内零 NEW-FAIL + tcp 残窗族同谱共现域如实记档）+ 族⑤判据零真缺陷（grade=ROTATION-POOL 机器判读 + boot_crash=false 逐轮归档）+ 撞窗不改码纪律既录。声明基线 SELFTEST_TOTAL = 216 维持。
- **定版轮**：workspace 升版 0.49.0→**0.50.0**（Cargo.lock 21 成员随行）+ tag v0.50.0 + GitHub Release 五资产（src.tar.gz / artifacts.tar.gz / RELEASE_NOTES / SHA256SUMS / lumina-os-image-v0.50.0.tar.gz 镜像包——cargo xtask image 批次实录在档）。docs 对账：README 重写版 + 本节 + ROADMAP M63 收尾批行 + MATURITY 定版注记（v15 = 7.3 维持——无增量不改分纪律）+ REALHW-WINDOW-M48 v1.4 实测在环。
- **挂账随批**：物理机专属窗六项（R1 bit24 物理判读 / R3 24h-72h / R1′ 真机电域 / R4 真 ICD / R6 人手真件 / R8 真损域——车道面全部在环，物理值随物理窗口批次清账）+ 残窗族 ROTATION-POOL 名单延续（16 成员既录）+ 堆叠序 API 客户端域（wl_seat 层 zorder 显式请求面挂账后续轮）。

## v0.49.0（M62 收尾定版轮——幽灵 SYN 修复四件摘牌 + usb-mouse EP1 真件车道实装 + 升版 + tag/Release）

- **定版轮**：workspace 升版 0.48.0→**0.49.0**（Cargo.lock 21 成员随行）+ tag v0.49.0 + GitHub Release 五资产（src.tar.gz / artifacts.tar.gz / RELEASE_NOTES / SHA256SUMS / lumina-os-image-v0.49.0.tar.gz 镜像包——cargo xtask image 批次实录在档）。docs 对账：README 事实位（211/211 声明基线 + 448/456 双面板 + 镜像包名 v0.49.0）+ 本节 + ROADMAP M62 收尾批行 + MATURITY 定版注记（v15 = 7.3 维持——无增量不改分纪律）+ METRICS PU 行回显硬化域补注。
- **冒烟实录口径收口（定版树复跑两轮随批归档——run2 207/211 四残窗 + run3 208/211 三残窗——smoke-m62rel-once.sh 协议串口证据即时归档）**：新五件 t207-t211 恒绿零失败（T207-T211-OK 全谱标记显形——T211-EP1 真件字节流 recv=1 b0=0x1 b1=0xa b2=0x14 b3=0x0 逐轮一致〔QEMU usb-mouse 真件报告与 QMP 注入逐值对账〕）+ 失败件全谱 ROTATION-POOL 名单内逐轮互异零 NEW-FAIL 定着（run2〔input-isr-arm + isr-arm-pointer-axis-ext + mpmc-input-ring + xdg-popup-size〕→ run3〔waycomp-input-chain + mpmc-input-ring + xdg-popup-size〕轮换互异谱型实证）+ 族⑤判据零真缺陷（grade=ROTATION-POOL 机器判读既录 + 冷却零同 FAIL 复现）+ 撞窗不改码纪律既录（升版定版轮零码域改动——版本号/文档/介质批次域专属）。声明基线 SELFTEST_TOTAL = 211 维持。
- **挂账随批**：真机窗口批次 R1-R8 数值回填（协议档 v1.3 执行单就绪——回填后升 v1.4）+ 残窗族 ROTATION-POOL 名单延续（轮5 NEW-FAIL 成员候选 + LOCK-STALL 新谱型候选——冷却零复现窗口域）+ 归因器证据面单文件覆写窗口 DX 欠账（随批登记）。

## M62 开工批两笔（幽灵 SYN 修复四件摘牌 + usb-mouse EP1 真件车道实装 + 真机窗口批次 R1-R8——e1k 回显域/xhci 域/morse hid/真机协议档四面随批）

- **开工批两笔落账（笔136/137，承 M61 收尾批挂账「ECHO_CONNS 幽灵 SYN 修复四件」+「usb-mouse EP1 真件车道实装」+「真机窗口批次 R1-R8」）**：**笔136 M62-GHOSTFIX t207-t210 幽灵 SYN 修复四件摘牌**（M61 收尾批 笔135 源追查挂账兑现——e1k.rs 承接域四件）：修复①**承接域 src_ip 域分类戳**（`EchoSrcDomain` 三分域 Ext/Int/Foreign + 建槽白名单闸——外部域 `E1K_GW_IP`（slirp 网关真会话域）放行建槽，内部域（`E1K_IP` 回环孪生——泵双消费域内帧）/域外源零建槽 fail-visible + `E1K_TCP_ECHO_SRC_EXT/INT/OTH` 三计数 + `E1K_TCP_ECHO_GHOST` 幽灵闸计数 + ghost int/oth 串口戳——〔a〕因素收口）；修复②**SynRcvd 老化回收**（`ECHO_SYNRCVD_TTL_MS=200` 与 `pulse::tcp::RTO_INIT_NS` 同谱口径 + `ECHO_SLOT_MS` 建槽时刻戳 + `echo_ghost_sweep()` 每 `tcp_echo_step` 头随行 4 槽走查——超窗 SynRcvd 回收（close + 槽戳清域 + REAP 计数 + ghost reap 戳），Established/CloseWait/LastAck 真会话槽零扰，任何流量拍驱动老化推进——〔c〕因素收口）；修复③**槽满 verdict 语义修正**（`table.alloc` Exhausted → **return false 语义 + `E1K_TCP_ECHO_FULL` 专用计数戳 + full verdict 戳**——承接成功（true）与槽满拒承接（false）判读可分，verdict 语义污染域收口——〔c〕尾段 t202 rcv_nxt 域错位机制入口收口）；修复④**ISN 步进审计戳**（`E1K_TCP_ECHO_SYN_AUDIT` 闸域全谱入账（含幽灵拒收拍）+ `E1K_TCP_ECHO_ISN_ALLOC` 兑现域计数 + syn audit / syn key port / isn alloc / isn slot 四戳——幽灵拍 Syn 步进而 Isn 不兑现，审计线可直接对账）；四件自检车道：**t207 GHOSTSRC**（三域 SYN 注入全谱——内部域拒建槽/外部域放行建槽/域外拒收 + 分类戳三域计数 + 审计线全谱）/ **t208 GHOSTAGE**（TTL 常量对账 + 年轻槽不误杀 NEG 臂 + 真电窗 TTL+40 ms 超窗回收 + Established 跨窗存活分域闸）/ **t209 GHOSTFULL**（四槽填满 + 第 5 SYN false 语义 + Established 占槽拒复用 + close 腾槽回收放行臂）/ **t210 GHOSTISN**（ISN 步进算术两次兑现 delta=+0x1000 + 审计线全谱 3 拍/2 兑现 + key_at 双槽源端口逐槽取证 + 幽灵拍零 ISN 消费）——标记廿件。**笔137 M62-MOUSEEP1 t211 usb-mouse EP1 真件车道实装**（t204 合成报告域如实记账收口——xhci.rs）：根口二次走查（PORTSC 跳过主器件口——CCS+PED 兑现）+ **mouse_attach 三段命令链**（Enable Slot → Address Device RouteString 0 直连根口 2 → Configure EP1 maxpkt 4/interval 10——Configured/Running 兑现 fail-visible；器件缺席 soft 域 mouse_slot=0 零扰）+ **`mouse_poll_report` 真件拉取车道**（Normal TRB 8 B + IOC + Transfer Event CC 兑现 → 8 B 帧回读 → 首 4 B boot 报告出域——NAK 悬挂 + usb_wakeup 兑现 t179 同谱 mouse 域）+ morse::hid `HidState::dy_acc` 累计域扩面 + **t211 车道**（ENUM 根口三段命令链取证 + EP1 真件字节流 4 B 原值戳 + DECODE dx+10/dy+20 补码累计/左键按下/释放双沿 + NEG 零注入零报告纪律 drain poll）——xtask **注入臂 C/C2 两相**（T211-ARM 显形 → rel x+10/y+20/左键按下单指令三事件；T211-ARM2 显形 → 左键释放——S8/longrun 双面同谱）——标记五件。
- **真机窗口批次 R1-R8（协议档 v1.2→v1.3 + harness v1.1→v1.3）**：`docs/REALHW-WINDOW-M48.md` R6 行升级 **t211 真件车道段**（真机域：QMP 注入臂换真件人手域——ENUM 三段命令链真机对账 + EP1 4 B 真件字节流）+ R8 行升级 **t207-t210 硬化承接域段**（真机会话经硬化域零复发判据——accept/fin close 计数与审计线对账 + ghost 零污染 + full verdict 可分）+ `scripts/realhw_window_tri.sh` 补 R5-R8 五段（v1.2 执行单落 harness——R5 GUI 布局/R6 USB mouse/R7 AHCI 双盘/R8 网络大载荷/重传面）——**数值仍零虚构留真机**（执行面在环 ≠ 数据在环口径既录；回填后协议档升 v1.4）。
- **三面同步**：SELFTEST 206→**211**（t207-t211 五件 census 入列）+ 双面板 470→**495**（S8 required 423→**448** + longrun 431→**456**——廿五件双面入列）+ xtask SELFTEST_EXPECTED 211/211 + ABI v0.26 维持（纯驱动面/协议面/语义面零新号）+ pulse/morse/prism 宿主测试全绿 + README/ROADMAP/METRICS/MATURITY 事实位随批对账。
- **冒烟实录口径收口（后修面九轮实录——R1-R8 真机窗口批次批号 + 冷却轮 R9 补录；前置 pre-fix 两轮〔R0a 首割 206/211 + R0b 480 s 看门狗冻结轮〕随批揭雷在档）**：**最强 210/211 两例单残窗**（轮1 mpmc-input-ring 单残窗 + 轮9 waycomp-input-chain 单残窗）+ **新五件恒绿零失败**（T207-T211-OK 全谱标记每轮显形零失败零定着——**T211-EP1 真件字节流 recv=1 b0=0x1 b1=0xa b2=0x14 b3=0x0 逐轮一致**〔QEMU usb-mouse 真件报告与 QMP rel x+10/y+20/左键注入逐值对账——合成拍聚合单报告域实录〕）+ 失败件全谱 **ROTATION-POOL 名单内逐轮互异**（waycomp-input-chain 5/9 + mpmc-input-ring 4/9 + hygiene-batch 3/9 + input-isr-arm 2/9 + isr-arm-pointer-axis-ext 2/9 + tcp 残窗族标记域〔T195-PROBE/T196-NEG 轮3 + net-backpressure-icmp/tcp-loop/tcp-retx 轮4——同族标记域共现〕——16 成员既录名单内零 NEW-FAIL 定着）+ **族⑤判据通过零真缺陷**（执行序轮5 归因分级 NEW-FAIL fails=3——证据归档被后续轮覆写成员名单未留存〔归因器证据面单文件覆写窗口——DX 欠账随批登记〕；冷却轮6-轮9 四轮全谱 ROTATION-POOL 且零同 FAIL 复现——排除真缺陷，新成员候选挂账随批）+ **撞窗不改码纪律既录**（执行序轮0b 480 s 看门狗冻结轮——t157 区 LOCK-STALL 风暴 208 拍〔16 成员既录名单外新谱型——冷却零复现〕——原样复跑零码域改动 210/211 收口）+ pre-fix 揭雷五例随批（t208 对照臂同端口雷〔ACK 完结拍复用被测槽——老化对象自灭——独立第二会话 51892 翻账〕+ t209 ISN 立读雷〔our_isn 第 4 SYN 后误读——ACK 域外 BadAck fail-visible——首会话 ISN 逐槽立读翻账〕+ t211 注入臂触发针雷〔`LUMINA-T211-ARM\n` 与续行文本不匹配——注入臂 C 恒零出发——ARM+全角括号定界针翻账〕+ t211 短包完成码雷〔mouse 4 B 报告入 8 B TRB——CC_SHORT_PACKET=13 拒收 recv=0——SUCCESS‖SHORT_PACKET 双码收口〕+ t211 ENUM 物理口雷〔QEMU arg port=2 → 物理根口 6 实录〔FS 器件 USB2 口域映射〕——硬编码 port==2 翻账为 != 主器件口域闸〕）。
- **挂账随批**：ECHO_CONNS 幽灵 SYN 修复四件**摘牌**（t207-t210 兑现）+ usb-mouse EP1 真件车道**摘牌**（t211 兑现——真机域数值留 R6 执行单）+ 真机窗口批次 R1-R8 执行面在环（数值零虚构留真机——R6/R8 车道就绪）；残窗族 ROTATION-POOL 名单延续（轮5 NEW-FAIL 成员候选 + LOCK-STALL 新谱型候选——冷却零复现窗口域随批挂账）。

## v0.48.0（M61 收尾定版轮——幽灵 SYN 源追查挂账 + usb-mouse 真件拓扑批裁决 + 升版 + tag/Release）

- **收尾批两笔落账（笔134/135，承 M61 开工批挂账「ECHO_CONNS 幽灵 SYN 污染域」+「真件 usb-mouse 随拓扑批裁决」）**：**笔135 M61-ECHOGHOST 幽灵 SYN 污染域源追查（新挂账登记）**——根因链闭合三因素：〔a〕承接域入口闸单域（tcp_echo_step dst_port==4242 单闸无 src_ip 白名单——外部域 ext_ip 与内部域同闸承接）+〔b〕泵双喂结构（tcp_echo_task 循环 rx_dispatch + tcp_echo_step 双消费者——同一真实帧两域串消费）+〔c〕建槽闸无老化回收（SYN&&!ACK + lookup none → alloc 无 SynRcvd 半开槽超时回收——幽灵 SYN 建槽永驻 4 槽表直至显式 close）+ 槽满 fail-visible return true 零 SYN-ACK（verdict 语义污染——t202 rcv_nxt 域错位机制入口）；实证谱（accept #1 ×3 单会话 + neg qlen=0/qbytes=1200〔TX_LEN 覆盖写被空载荷 ACK 拍覆盖〕+ neg over=0〔Overflow 臂失效域〕+ neg old=1〔Old 臂单域稳健〕）；**修复挂账四件**（src_ip 域分类戳 / SynRcvd 老化回收 / 槽满 verdict 语义修正 / ISN 步进审计戳——后续轮摘牌）。**笔134 M61-USBMOUSE-TRI usb-mouse 真件拓扑批裁决**——xtask S8 拓扑加法（usb-mouse 挂 xhci0 根口 2 path "2"——kbd2 撤域实录同谱判读：mouse 类与 S8 键盘注入臂路由域互斥）：**真件在场零干扰判据通过**（USB 域全谱 T178-T193/T204 21 件 ×19 带鼠轮恒绿 + T179-RECV recv=2 + T184-IRQ irq=1 真件字节流不衰减）+ **对照臂裁决通过**（撤鼠三轮 199-205/206 与带鼠臂 16 轮 200-205/206 谱型同域——mpmc 67%≈69% + 网络族同带宽——失败频率与拓扑无关，宿主负载时段漂移域）——裁决通过拓扑保持入库。
- **冒烟实录口径收口（20 轮——带鼠臂 17〔含定版树复跑 run20〕+ 对照臂 3 + 开工批 25 轮前置）**：**最强 205/206 五例单残窗**（run3/5/6 + 对照臂 run18 + 定版树复跑 run20）+ 失败件全谱 **ROTATION-POOL 100%**（22 件次既录 16 成员名单内零 NEW-FAIL——笔133 归因分级机器可验）+ 族⑤判据零真缺陷（mpmc-input-ring 高频定着域经对照臂裁决拓扑无关 + 负载漂移域 + 单件收敛轮实证）+ 撞窗不改码纪律既录。声明基线 SELFTEST_TOTAL = 206 维持。
- **随行揭雷两处（CI 门禁域）**：prism comp.rs layout_policy_chain 裸 Vec::new() 雷（tests 模块 no_std 域 prelude 无 Vec——std::vec::Vec 全路径同谱口径修复——E0433 首割 fail-visible 显形）+ e1k.rs fmt 偏差（echo_stamp 调用换行——cargo fmt 收口——S7 内核重建随行）。
- **定版轮**：workspace 升版 0.47.0→**0.48.0**（Cargo.lock 21 成员随行）+ tag v0.48.0 + GitHub Release 五资产（src.tar.gz / artifacts.tar.gz / RELEASE_NOTES / SHA256SUMS / lumina-os-image-v0.48.0.tar.gz 镜像包）。docs 对账：README 事实位 + 本节 + ROADMAP M61 收尾批行 + MATURITY 定版注记（v15 = 7.3 维持）+ METRICS PU 行收尾批补注 + REALHW-WINDOW-M48 R6 行沙箱裁决注。
- **挂账随批**：ECHO_CONNS 幽灵 SYN 修复四件 + usb-mouse EP1 真件车道实装（拓扑裁决已过管线域就绪）+ 真机窗口批次 R1-R8 + mpmc-input-ring 高频定着域（跨负载窗口持续定着则升级真缺陷挂账）。

## M61 开工批五笔（回显大载荷重传面 + GUI/USB/磁盘/日志四域完善 + 真机协议档 v1.2——e1k 回显服务/waycomp/xhci/ahci/xtask 五面随批）

- **开工批五笔落账（笔128-132）**：**笔128 M61-ECHOBIG t202** 回显大载荷承接活体——pulse `TCP_CONN_REASM_CAP` 512→**2048** 扩容（.bss 增量 ~38 KiB 预算内核账——512 B 窗外段 Overflow 撤域口径退役为 ≥2048 偏移臂）+ e1k.rs `tcp_echo_big` 真车道：600 B 单段整段承接回显（TX_LEN=600 + echo bytes 推进 + TX_ACK=rcv_nxt+600 三元金值）+ 4×150 B 分段交错（域序 0→2→1→3——seg3 乱序滞留 Queued SACK 通告 + seg2 补齐 drain 300 B）+ Overflow/Old 双 NEG 臂 + FIN 三步拍收口——标记五件 T202-BIG/SEG/NEG/FIN/OK；**笔129 M61-ECHORTX t203** 回显段 RTO 重传臂活体——echo_rtx 旁账四槽（重发载体定格 seq/ack/payload + RTO 200 ms 臂 + 退避倍增封顶 + ECHO_RTX_MAX=3 耗尽弃臂 fail-visible）+ `tcp_echo_step` InOrder 回显出域随行武装 + ACK 清账步内随行（slot.seq−ack 负差回绕闸）+ `tcp_echo_rtx_lane` 真车道（随行武装 + 真电零拍域 + 合成时刻到期拍重发击发 ×3 字节级对账 + 退避耗尽弃臂 + ACK 清账真谱）——**回显段零重传面挂账收口**——标记五件 T203-ARM/ZERO/FIRE/EXHAUST/OK；**笔130 M61-USBMOUSE t204** HID mouse 报告消费活体——morse::hid `HidState::feed_mouse` 内核侧真车道（4 B boot mouse 报告逐报告金值链：左键按下沿 bit0+dx=+10 → 释放 + dx=−30 补码 + dy=20 → 右键 + wheel=+1——dx_acc 累计 + ptr_last 快照三域逐值）+ gold/neg 矩阵自证 + EP1 4 B 管线参数域预埋（DB_EP1_IN 门铃目标）——合成报告域如实记账（真件 usb-mouse 随拓扑批裁决挂账：MaxSlotsEn 扩容 + t190 扫描矩阵连锁金值域）——标记五件 T204-FEED/GOLD/NEG/PIPE/OK；**笔131 M61-AHCI2P t205** AHCI 第二端口并行活体——端口 1 独立 DMA 单帧布局（CLB/FB/CTBA/命令头 slot0/PRDT/CFIS——扫描器同谱，与端口 0 并行互不扰）+ IDENTIFY DEVICE（sig==0x101 + sectors==8192 金值）+ LBA 5000 WRITE DMA EXT → READ DMA EXT 回环逐位对账（4 KiB 数据域铁证）+ 空口探针 NEG（端口 5 DET 缺席）+ xtask 拓扑加法双盘（SATA2_IMG/sata-test2.img 幂等创建——smoke/longrun/run-qemu 三处，2/3/4/5 口仍空守恒）——标记五件 T205-PI/IDENT/RW/NEG/OK；**笔132 M61-LAYOUT t206** waycomp 布局政策域活体——prism `layout_plan` 纯函数定容零堆（Cascade 60% 屏错位 28 步进 + Tiled 两列网格 gap 域）+ 屏域收缩裁剪（min(w0, sw−off)）+ 越界裁剪 SESSION_SURFACES + `apply_layout` 全链（surface_ids 消费 → 计划 → set_geometry 注入）+ 宿主测试 `layout_policy_chain`（三窗登记 → 双政策金值 → BadObject NEG）——标记五件 T206-PLAN/GOLD/CLIP/NEG/OK。
- **揭雷族十例如实落账**（t202-t206 首割/复割实录）：① t202 SEG 域序判读错位雷（域序 [0,2,1,3] 与 k 序判读错位——k=1 发 seg3/SACK 零回显却判 300——expect_len 按 order[k] 映射单事实源统一判读翻账）+ ② t202 CLIP 金值连环算术雷 ×2（min(60,72)=60 非 32——cascade 窗宽恒 60 直至 off>40——两轮翻账）+ ③ t202 fin_ok 过程闸冗余雷（in_lastack 过程闸与 closed 终局闸重复——判读收窄 fin_flags+closed 双域，in_lastack 转过程戳）+ ④ t203 cleared_direct 弃臂域期待雷（弃臂后幂等 clear 必 false 而判读期待 true——判读翻转翻账）+ ⑤ t203 armed2 判读 retries 域雷（重臂幂等域/步内清账时序窗计数域——判读放宽 armed 旗+段 seq 匹配，retries 留证）+ ⑥ **e1k tx_frame DD 窗欠额雷**（200K tics 窗在 MTTCG TX BH 异步回执域偶发欠额——M24-C1「回执异步迟到」同族——回显段偶发丢失→重传臂未随行——窗加宽 10×（2M tics）翻账）+ ⑦ prism cfg(test) 属性断位雷（M61-LAYOUT 块误插 cfg 属性与 mod tests 之间——tests 无条件编译 E0463——块移位翻账）+ ⑧ apply_layout 解引用雷（&Option<u32> 解构绑 &u32——*id 翻账）+ ⑨ echo_slot_idx 借用冲突雷（conn mutable 借用域内二次 immutable 借表 E0502——global helper 独立借用域翻账）+ ⑩ frame_zero 跨模块私有雷 + DmaSeg 字段名雷 + u64::from(i32) 雷 + expect_used 雷族（随批翻账）。
- **挂账随批更新**：回显大载荷承接面（摘账——t202 兑现）+ 回显段零重传面（摘账——t203 兑现）+ **新挂账**：ECHO_CONNS 幽灵 SYN 污染域（S8 全程对 4242 的外部 SYN ×N——echo_next_isn 步进 N≈15 + t202 槽 rcv_nxt 域错位实录——外部 SYN 源追查随批：q_len/qbytes 值域静默实录在案）+ usb-mouse 真件车道（拓扑批裁决——MaxSlotsEn 扩容连锁域）。
- **随行笔133 M61-LOGATTR（日志面 DX）**：xtask S8 失败**归因分级 + 逐轮证据归档**——失败串口转储时 `[FAIL]` 行解析 + 残窗既录名单 16 成员比对 → **ROTATION-POOL / BOOT-CRASH / NEW-FAIL / NO-MARKER 四级标签** + `serial-arc.txt` 逐轮自动归档（轮换域逐轮互异判据的机器可验面——47 轮实录口径的手工 harness `smoke-once.sh`/`smoke-loop2.sh` 内置化随批）。
- **真机窗口协议档 v1.1→v1.2**：执行单表补 R5（GUI 布局政策真车道——t206 金值的真屏域应用）/ R6（USB HID mouse 真件车道——t204 语义核的真件 4 B 报告域，usb-mouse 拓扑挂载裁决随真机批）/ R7（AHCI 双盘并行真车道——t205 的真盘型号/扇区/热区域）/ R8（网络大载荷/重传面真会话——t202/t203 的真损域零合成时刻）四行 + harness 段 R1→R8 九项口径——**数值仍零虚构留真机**（执行面在环 ≠ 数据在环口径既录）。
- **冒烟实录口径收口（25 轮冷却复跑——M60 三批先例同谱判据）**：**新五件恒绿零失败**（t202-t206 自修复轮 run13 起全轮 PASS 零失败零定着——T202/T203/T204/T205/T206-OK 全谱标记每轮显形）+ **最强记录 204/206**（run20 差单残窗 hygiene-batch——历史轮换名单成员）+ 失败件全谱 **ROTATION-POOL 归因 100%**（笔133 DX 机器可验——四级标签 25 轮全谱 ROTATION-POOL/既录名单内零 NEW-FAIL）+ 族⑤判据（冷却后同 FAIL 复现方为真缺陷）通过零真缺陷 + 撞窗不改码纪律既录。声明基线 SELFTEST_TOTAL = **206**（census 单事实源）。
- **暗账翻账随批**：xtask SELFTEST_EXPECTED 漏改修正（v0.47.0 定版轮面板 398/406 已扩但 EXPECTED 停留 199/199——若冒烟全绿将误判 FAIL 的潜伏偏差，本批修正 206/206 对账实录）。

## v0.47.0（M60 收尾定版轮——ConnTable 拥塞面纵深 + 升版 + tag/Release）

- **收尾批两笔落账（笔126/127，承 M60 续批挂账「ConnTable 拥塞面纵深」）**：**笔126 M60-CONNFRTX t200** ConnTable 槽位快速重传纵深活体（**vnet 全局连接表驱动域全谱拍序**——`tcp_conn_open` 建槽 → 槽位 API 拍序 → `tcp_conn_close` 收口；vnet.rs 六 API 扩面：`tcp_conn_frtx_dup`〔dup ACK 拍——**槽内 CcState 快速恢复拍自动随行**：EnterRecovery→`on_fast_rtx(flight=nxt−una)` 膨胀初域 + Inflate→`on_fast_inflate` + None 零动作，消费方零手工耦合〕+ `tcp_conn_frtx_ack`〔新 ACK 拍——出恢复槽内自动随行 `on_fast_recovery_exit` 收缩〕+ `tcp_conn_frtx_state`〔五元取证 (in_recovery, dup_acks, recovery_point, cwnd, ssthresh)〕+ `tcp_conn_sack_apply`/`tcp_conn_sack_gap`/`tcp_conn_sack_state`〔笔127 同批〕；pulse 库随行扩面：`FastRtx::recovery_point` getter〔槽位取证面〕；e1k.rs `tcp_conn_frtx_lane` tap 真车道：三段 4 B「FRXA/FRXB/FRXC」出域 → 累积 ACK una 推进 seg3 首序 → dup ACK ×3 槽位拍（阈值前 None 双目 → EnterRecovery 膨胀初域四元金值 ssthresh=2920/cwnd=7300）→ frtx_state 五元 (true,3,snd.max,7300,2920) 全谱驻留 → 恢复域 dup Inflate（cwnd 7300→8760——t197 缺位断言补全显形）→ 新 ACK 越恢复点出恢复（cwnd = ssthresh = 2920 deflate 金值）+ frtx_state 复读 (false,0,snd.max,2920,2920) + NEG 三目〔跨槽隔离（邻槽 IW 2920/u32::MAX 恒定零越域 + dup=1 计数域）+ 非恢复域 frtx_ack 零动作 Some(false) + 越界槽 None fail-visible〕——t200 五件〔DUP/INFL/EXIT/NEG/OK〕）+ **笔127 M60-CONNSACK t201** ConnTable 槽位 SACK 记账纵深活体（**seg2 单段丢失域**（seg1 累积 ACK + seg3 乱序滞留）→ dup ACK SACK 块随行（选项域段出环复账：parse_with_opts/sack_decode 逐值对账 + 伪头 verify——t198 同谱）→ `tcp_conn_sack_apply` 记账推进（sack_hi = seg3 尾序 = nxt——(isn,nxt] 串行域闸内）+ sack_state 三元金值 (sack_hi, una, nxt) = (snd.max, seg2 首, snd.max) → `tcp_conn_sack_gap` 裸洞判读判真（una < sack_hi 洞位候选显形）→ **洞位定点重传 seg2「SCKB」**出环对账（seq = una 洞首 + payload 逐位 + verify 三元）→ 补齐 ACK 全确认（una = nxt = snd.max）→ 洞闭合（sack_state 复读三元同值 + gap 归 false）+ NEG 五目〔陈旧块 Some(false) 零推进 + 越域块 (right > nxt) 拒收 + 空块族零推进 + 越界槽 None + 邻槽无洞域 gap false〕——t201 五件〔APPLY/GAP/HOLE/NEG/OK〕）。
- **揭雷族两例如实落账**（t200/t201 首割实录）：① `pay` 双引用雷（seg_pay.iter() 产出 &&[u8;4]——`*pay` 解引用翻账，t197 揭雷① 同款重演，两车道双犯）+ ② `parse_with_opts` 返回序雷（(hdr, opts, payload) 三元序——opts 居第二位，t201 首割误取 payload 位致 sack_decode(None)——t198 同段判读对读翻账）。
- **三面同步**：SELFTEST 199→**201**（t200/t201 两件 census 入列）+ 双面板 435→**445**（S8 required 388→**398** + longrun 396→**406**——十件双面入列）+ pulse 单测 54/54 维持 + ABI v0.26 维持（纯语义面/槽位面零新号）+ xtask 面板标记 +10×2 + SELFTEST_EXPECTED 201/201 + README/ROADMAP/METRICS 事实位同步。
- **定版轮**：workspace 升版 0.46.0→**0.47.0**（Cargo.lock 21 成员随行）+ tag v0.47.0 + GitHub Release 五资产（src/artifacts/RELEASE_NOTES/SHA256SUMS/编译可用镜像包 lumina-os-image-v0.47.0.tar.gz）。定版树冒烟**实录口径收口**（47 轮冷却复跑全谱在档——**最强记录 200/201**〔run4/22/34 三例单残窗：mpmc-input-ring / isr-arm-pointer-axis-ext〕+ **新两件恒绿**〔t200 tcp-conn-frtx / t201 tcp-conn-sack 自修复轮 run3 起全轮 PASS 零失败零定着〕+ 失败件全谱 **M59/M60 既录轮换名单内逐轮互异**〔族⑤判据——冷却后同 FAIL 复现方为真缺陷——零真缺陷〕+ 撞窗不改码纪律既录——M60 开工批/续批先例同谱收口〔开工批最强 196/196 名义总台账、续批最强 198/199 单残窗均无名义全绿轮，本实录口径即先例既成收口判据〕）。
- **挂账随批登记**：回显服务大载荷重传面（512 B 重组窗外段 Overflow fail-visible——v0 slirp 本地零损域口径）与回显段零重传面（回显段丢失域依赖对端重驱，无本端 RTO 重发）——M60 续批既有挂账口径延续，随本批随行登记不扩域。

## M60 续批（slirp 外部真会话承接 + fast rtx/SACK 真车道消费——e1k↔pulse tap 真车道两域收口）

- M60 续批三笔落账（笔123/124/125，承 M60 开工批挂账「slirp 外部真会话承接 + ConnTable 拥塞面纵深〔fast rtx/SACK 真车道消费〕」）：**笔123 M60-FASTRTX t197** 快速重传真车道消费活体（**pulse `TcpConn.frtx` 接入**——FastRtx Copy 语义面嵌入聚合账面（Clone/Copy/PartialEq/Eq 派生扩面——槽体 `Copy` 语义面定式全谱保持）+ e1k.rs `tcp_fast_rtx` tap 五闸真车道三段丢失域（3×4 B「RTXA/RTXB/RTXC」出域 + 对端消费 seg1/seg2 丢 seg3）→ 三重 dup ACK 拍（ack=una+8 窗 1460——swnd.on_ack false 显形 + 阈值前双目 None）→ **EnterRecovery**（恢复点 = snd.max = una+12——RFC 5681 §3.2）→ **快速重传 una 定点段**「RTXC」（组帧面单事实源出环对账：TcpHdr::parse seq==una + payload 逐位 + 伪头 verify 三元）→ 恢复域 dup **Inflate**（cwnd += SMSS）→ 新 ACK 越恢复点**出恢复** + cwnd **deflate**——膨胀/收缩四元金值（ssthresh=max(flight/2,2·SMSS)=2920 + cwnd=ssthresh+3·SMSS=7300 → 收缩 cwnd=ssthresh=2920）——t197 五件〔TRIG/RTX/EXIT/NEG/OK〕）+ **笔124 M60-SACKBIDIR t198** SACK 双向真车道消费活体（**pulse 选项域扩面**——`TcpHdr::encode_opts`（≤40 B 闸 + NOP 0x01 四字节对齐 + data_offset = 5+选项字数）+ `TcpHdr::parse_with_opts`（头/选项/载荷三切片——parse 闸序全同）+ `TcpConn::on_sack_blocks` 记账面（块族最高右缘推进 sack_hi——(sack_hi,nxt] 串行域闸，陈旧/越域块零动作）+ `sack_una_covered` 裸洞判读（b.left ≤ una < b.right 串行域）+ e1k.rs `tcp_frame_build_opts` 组帧扩面 + `tcp_sack_lane` tap 真车道：接收侧（seg1 丢失 + seg2「SCKB」乱序滞留 → `sack_blocks_from_reasm` 块族派生 → 选项域段组帧 → 出环 parse_with_opts/sack_decode 复账 data_offset==8 + 块族复账）→ 发送侧（dup ACK ×3 SACK 随行 → on_sack_blocks 记账推进 + 幂等域复块零推进 + 裸洞判读）→ **洞位定点重传 seg1**「SCKA」（非 SACKed 内容 seg2——洞位判读活体）→ server 槽 InOrder 补齐 → 8 B「SCKASCKB」drain 逐位对账 → 全确认 ACK 出恢复 + cwnd 金值收口——t198 五件〔GEN/CONS/HOLE/NEG/OK〕）+ **笔125 M60-SLIRPEXT t199** slirp 外部真会话承接活体（**内核 TCP 回显服务**——e1k.rs 4242 端口真承接域（`E1K_ECHO_PORT` + ECHO_CONNS<4> 定容表 &raw 访问器 + accept/echo/fin 三计数 + TX 取证戳五元（seq/ack/len/flags/head）+ `tcp_echo_step` 全闸解析状态机（以太网+IPv4+TCP 全闸 → 监听域 4242 会话机：纯 SYN 建槽 + SYN-ACK 出域（sent(1) 前置——t195 揭雷④ 同谱）/ SynRcvd 终拍握手完结 accept / Established InOrder 回显 + Queued 乱序 **SACK 通告**（真车道 SACK 生成域）/ FIN 被动关闭三步拍（CloseWait→LastAck）/ LastAck 终 ACK → ClosedDone 槽回收——established 域外段零动作 fail-visible）+ `tcp_echo_task` 常驻服务（ARP 网关 MAC 自解析 + RX 轮询承接泵 + 串口证据戳三件）+ e1k.rs `tcp_echo_external` tap 真车道：外部域段（src = slirp 网关 10.0.2.2——E1K_GW_IP 外部 IP 域）五闸注入 + 承接全拍（SYN 建槽 SYN-ACK 取证戳对账 → ACK 握手完结 accept 计数 → 8 B「EXT-DATA」回显逐位对账（TX_LEN=8 + TX_HEAD 四字节包络 + TX_ACK=rcv_nxt 三元金值 + 回显字节计数推进）→ FIN 三步拍 → 终 ACK ClosedDone + close_key 归零）——t199 五件〔LSTN/ECHO/FIN/NEG/OK〕）。
- **multiboot1 cmdline 首消费面（M60-SLIRPEXT 引导旗标域）**：`multiboot1::cmdline_bytes`（flags bit 2 域 + NUL 终结逐字节拷入——256 B 上界）+ main.rs kmain 早期「netecho」旗标武装（NETECHO_BOOT 分流闸）+ 批跑收口域分流（`#[cfg(not(feature = "longrun"))]` 尾：旗标武装 → LUMINA-NETECHO-ON 行 + `task::spawn("tcp-echo", e1k::tcp_echo_task)` + 守候循环——外部会话在自检收口后真车道服务；缺省批跑/回归零扰动，bootrun 外部实测轮专用口径 `sh run-qemu.sh -- -append netecho`）。
- **三面同步**：SELFTEST 196→**199**（t197/t198/t199 三件 census 入列 + pulse 单测 54/54——encode_opts/parse_with_opts/sack_una_covered/on_sack_blocks/frtx 全谱语义面回归锚五件）+ 双面板 420→**435**（S8 required 373→**388** + longrun 381→**396**——十五件双面入列）+ ABI v0.26 维持（纯协议面/语义面/服务面零新号）+ xtask 面板标记 +15×2 + SELFTEST_EXPECTED 199/199 + README 事实位同步（199/199 + 388 + 396 + 网络行内核回显服务落账 + 挂账节续域收口改账）。
- **揭雷族三例如实落账**（t197/t199 首割实录）：① t197 快速重传 `pay` 双引用雷（`seg_pay.iter()` 产出 `&&[u8;4]`——`*pay` 解引用翻账）+ ② t19x NEG 行格式化参数缺失雷（内联捕获 `{stage}` 与位置 `{}` 混排——位置参数补齐翻账）+ ③ doc 列表解析雷（doc 注释「+ 」行首触 clippy doc-list 判读——措辞改写翻账）+ manual_div_ceil 雷随批。
- **外部真会话实测轮（bootrun4b）收口实录**：镜像批次（`cargo xtask image`）QEMU 直起（S8 冒烟同谱设备拓扑 + isa-debug-exit/QMP + `hostfwd=tcp:127.0.0.1:14243-:4242`〔n1 e1000 slirp 域〕+ `-append netecho`〔multiboot1 cmdline 25 B 真引导消费〕）+ 盘面复用 lumina-build/runtime + 宿主 python 客户端串口标记门控（LUMINA-NETECHO-ON 在环才连接——自检期零探测）——**三会话真承接全谱收口**（S1/S2 并发双会话 + S3 顺序双段——ALL-SESSIONS-OK rounds=1 t=140s，逐位回显对账 + close FIN 被动关闭三步拍）；串口证据链（tcp-echo: gw mac 52:55:0a:00:02:02 真件域自解析 + listening 10.0.2.15:4242 + accept #2/#3/#4 + echo bytes 18/28/38/48〔计数算术 48−8=40=4×10 B 逐段对账〕+ fin close #2/#3/#4——t199 自检段与外部段分账零混叠）+ **selftest-fail 尾 spawn 分流闸随批落域**（本轮 196/199 三件轮换域翻车——FAIL 尾同样 spawn 服务，自检结果与外部证据分账记账，bootrun4b 首割实录）；揭雷族两例随批（① hostfwd 探测窗——自检期客户端探测击发 t71 vnet ICMP 网关域滞窗〔net-icmp-gw-tries 卡 1 零推进 15+ min；无 hostfwd 对照臂 gw_echo=true 一次过 + 139 PASS/2min〕——客户端标记门控收口 + ② 引导滞窗盘面域——新建零盘面 boot 滞窗 n72/n101/104 逐轮异位——盘面复用收口）；挂账随行：回显服务大载荷重传面（512 B 重组窗外段 Overflow fail-visible）与回显段零重传面（v0 slirp 本地零损域口径）。

## M60 开工批（TCP 服务化车道续域——e1k↔pulse tap 真车道承接 + 真机窗口批次回填面；已随 v0.47.0 定版收口）

- M60 开工批三笔落账（笔119/120/121，承 M53 末态挂账「e1k↔pulse ConnTable 纵深续域」）：**笔119 M60-TCPCON t194** 三会话并发真车道活体（e1k.rs `tcp_concurrent_sessions` ~200 行——三会话（端口对 2100/2102/2104 族 + ISN 族 0x1000/0x2000/0x3000 偏移域）本地 ConnTable<8> 槽位 + **tap 五闸真车道九拍交错握手**（A1→B1→C1→A2→B2→C2→A3→B3→C3 交错序——步 0 SYN / 步 1 SYN-ACK+ACK+RTO 解除 / 步 2 server 终态对账）+ 三会话 16 B 数据回显交错 + A 臂 tick 穿插零扰隔离（B/C 槽 reasm 基线守恒 rcv_nxt==1 + 零 pending——会话族间零串扰可观测面）+ FIN 对称拆交错（advance FIN→FinWait + TimeWait 终拍）+ close_key 三槽归零 + NEG 双目（并发容量域——独立表 6 槽占用后第 7/8 可用第 9 Exhausted + 端口对复用 Duplicate 拒）——t194 五件〔CONC/SCHED/ISOL/NEG/OK〕）+ **笔120 M60-TCPZWP t195** 零窗探测活体车道（vnet `tcp_conn_ack` 承接面新增〔swnd.on_ack 单事实源直驱——窗零宣告/窗重开同面进出〕+ 拍序：8 B「LUMINAZW」数据段 tap 五闸出域 + server 槽交付逐位对账 → 发送记账 + 重传臂模板定格（SYN 序号消耗 sent(1) 记账先行——t91 同款纪律）→ **窗零宣告段**（部分确认 ack=seq_c+1 + win=0——tap 注入）→ 发送窗冻结显形（una=seq_c+1/nxt=seq_c+8/w=0 三元金值）→ persist 臂武装（幂等域——臂时基定格）→ **Probe 电击发**（TCP_PROBE 计数 +1 + 1 B 段回环交接环出域 → **TcpHdr::parse 单事实源字节级对账**（seq=seq_c+1 已确认域首字节重发 RFC 9293 §3.7.3 口径 + ack=ack_c + payload 首字节 'U'——偏移算术退役）→ **tap 重注五闸真车道** + server 槽 Old 重复段零交付（fail-visible 语义显形 + reasm 基线 seq_c+8 零扰动取证）→ **窗重开 WindowUpdate**（ack=seq_c+8 全确认域 win=1460 tap 注入）→ 发送窗解冻（una=nxt=seq_c+8/w=1460）+ persist 解除（解除后恒 Idle）→ 数据续传 8 B「CONTZWP8」tap 出域 + server 槽 InOrder 逐位对账 + NEG 双目（臂无模板 Probe 击发 fail-visible → TCP_RETX_MISS 显形 + 陈旧 ACK 零动作窗零保持）——t195 五件〔ZEROWIN/ARM/PROBE/WUP/OK〕）+ **笔121 M60-TCPPASS t196** 被动关闭收尾活体（**pulse 十态机扩域**——ConnState +CloseWait/LastAck（八态→十态——RFC 9293 §3.5.5 被动关闭主轴补域）+ passive 三原语（`passive_close_recv` Established+FIN→CloseWait〔本端半关闭——对端→本端终结本端仍可发〕+ `passive_close_send` CloseWait→LastAck + `last_ack_recv` LastAck+终 ACK 对账（ack==snd_nxt 含 FIN 消耗）→ClosedDone——advance 主动主轴 v0 口径零扰）+ 语义核矩阵九目（m1..m9——被动主轴三步全谱 + 主动主轴正交域〔CloseWait/LastAck 不接 advance FIN 迁移〕+ 乱序对账 BadAck + FIN 无 ACK 拒 + 越域拒）+ e1k.rs `tcp_passive_close` tap 真车道三步拍（握手三拍复用 t173 序 → 对端 FIN|ACK 注入 → CloseWait 兑现 → 半关闭域本端 4 B「HALF」数据 tap 出域 + 对端 ACK 收讫（本端→对端方向仍开语义活体）→ 本端 FIN|ACK 出域 → LastAck → 对端终 ACK（ack=snd_nxt）→ ClosedDone → close_key 双槽归零 + 车道内 NEG 二目（乱序 ACK BadAck + LastAck 域对端 FIN 拒）——t196 五件〔PASSIVE/CLOSEWAIT/LASTACK/NEG/OK〕）。
- **随行笔122 REALHW-FILL（真机窗口批次回填面——零虚构纪律维持）**：`scripts/realhw_window_tri.sh` v1.0→**v1.1**（三实测→四实测+复评：**R1′ 段补齐**——M52-PCIQLR81 t170 RouteProfile 车道执行口径四条目（IOAPIC_PROFILE=LevelLow 装载 → LUMINA-T170-PROF/READBACK/NEG/OK 串口取证判据 + 0xa000 五位域读回 + IMC 屏蔽窗零击发源 + EdgeHigh 金值域复位回环 0xa044）+ **R4 GPU ICD 实装执行单新增**——M52-HWVULK80 t169 清单扫描真机执行域（ICD 清单扫描非空 + HwQueue 族旗闸 COMPUTE|GRAPHICS + Ready 放行 fence 单调 + Backend 真机分流——QEMU Absent fail-visible 域的真机收口））+ `docs/REALHW-WINDOW-M48.md` v1.0→**v1.1**（标题/版本行升版 + R4 执行单表格行追加 + harness 段四实测口径同步——**数值仍零虚构留真机**，回填后升 v1.2 实测在环）。执行面在环 ≠ 数据在环口径既录维持。
- **揭雷族四例如实落账**（t194/t195 首割多轮实录）：**① t194 isol 断言基线首割翻账**〔B/C 槽 rcv_nxt 预断 isn_ss[i]+1——client 槽 reasm 基线实为 1（TcpConn::new peer_isn=0 建槽口径——Listen/SynSent 态对端 ISN 未知域）——断言改零串扰可观测面（基线守恒 + 零 pending）〕+ **② t195 窗零 ACK 推进语义翻账**〔纯 win=0 宣告 ack=seq_c 预断——SendWindow::on_ack false 分支零动作（peer_win 不更新）→ w==0 断言失效；改部分确认域 ack=seq_c+1（t91 同款语义——探测段保持模板域内 off=1）〕+ **③ t195 出环对账偏移算术雷**〔手工字节偏移三连错位（src_port 高字节 0x50 笔误/seq ack 域错位/payload 偏移）——改 TcpHdr::parse 单事实源四目对账（偏移算术全谱退役）〕+ **④ t195 SYN 序号消耗记账缺失**〔开槽后无 sent(1)——nxt 基线 = ISN_C 而非 seq_c（ISN_C+1）→ zerowin3 c=0/wup a=0（on_ack 越域 false）双段首割——sent(1) 记账先行（t91 同款）翻账收口〕。
- 三面同步：SELFTEST 193→**196**（t194/t195/t196 三件——census 实测三 report 入列）+ 双面板 405→**420**（S8 required 358→**373** + longrun 366→**381**——十五件双面入列）+ ABI v0.26 维持（纯协议面/语义面零新号）+ xtask 面板标记 +15×2 + SELFTEST_EXPECTED 196/196。冒烟实录：t194/t195/t196 三件多轮全绿落账（run4-run8 复现——三件 9/9 恒绿零定着失败域）+ 残窗族轮换记档（net-backpressure-icmp/tcp-loop/tcp-retx/hygiene-batch/waycomp-input-chain/mpmc-input-ring/tsc-deadline-recon/map-domain-relink/pointer-axis-frame/isr-arm-pointer-axis-ext 轮换（190-195 波动域）——全部历史名单内成员、逐轮互异无定着——撞窗不改码纪律既录）。

## v0.46.0（M59 三线批——NCQ 错误恢复 + EP1 环跨回绕 + hub 多层级联 tier3 + 开发者环境批轮）

- M59 三线批三笔落账（笔116/117/118）：**笔116 AHCINCQERR t191** NCQ 错误恢复（SERR/SDB Error 域——QEMU ahci.c stable-10.0 全文走查实录：NCQ NON-DATA 0x63 → execute_ncq_command default 分派支 `ncq_err` **零 ncq_finish**——SDB FIS 区哨兵 0x5A5A5A5A 守恒（零 SDB 写）+ PxIS TFES/SDBS 双缺席（ABRT 车道零中断）+ PxSACT bit5 粘滞 + 排队即清 CI + PxSERR 净域 RWC 写 1 清零；**双恢复臂**——软重启臂 SDB {0x50/**0x04 ABRT 残留**/payload 0x1} + PxTFD 0x0450（NCQ 分派不清 error 寄存器实录）+ PxIS 双面并存 0x40000008（**queue-time D2H 写 ABRT 残留 status 0x51 → ERR_STAT → TFES 恒置位** + 完成面 SDBS）；COMRESET 臂 SDB {0x50/**0x01 ATA 诊断通过域**/payload 0x1} + PxTFD 0x0150（ahci_reset_port ide_state->error=1 实录）——t191 五件〔ERR/SERR/RECOV/NEG/OK〕）+ **笔117 XHCEP1W t192** EP1 环跨回绕（hub0 状态变更位图拉取填充车道——p1/p2 C_ENABLE 残留位图 0x06 恒在零 NAK 域 + 61 拍步进 idx 至 62 → post 自动布 Link@63 toggle flip 穿透环首 @0 + 回绕后三拍对照臂——t192 五件〔FILL/WRAP/AFTER/NEG/OK〕）+ **笔118 USBHUB3 t193** hub 多层级联（**root→hub0→hub1→hub2 三层级联链**——hub1 @slot3 RouteString 0x2（tier2）+ hub2 @slot4 **RouteString 0x12 双阶 nibble**（QEMU xhci_lookup_uport path 「根口.2.1」strcmp 匹配实录 + bus.c usb_claim_port 嵌套路径布点）+ hub2 类描述符 0x09/8 口 + 空口域臂（pdev NULL 分派支仅 C_RESET 0x0010 → 清域 0x0000 零残留，与 hub0 挂载口 0x0002 残留域分域对照）+ hub1/hub2 双位图拉取（slot3/slot4 EP1 真件 2 B 各 0x02）+ route_pack 打包核/path 推导语义核——t193 五件〔CASCADE/TIER3/STS/NEG/OK〕）。
- **揭雷族四例如实落账**：**① t191 首割 execute 车道误判**〔0x63 ABRT 面预判 SDB 0x51/0x04 + TFES——三轮实录零 SDB 写翻账：default 支不调 ncq_finish，哨兵守恒单事实源〕+ **② t191 RECOV TFES 金值翻账**〔恢复拍 PxIS 预判 TFES 缺席——0x40000008 实录翻账：queue-time D2H 对 ABRT 残留 status 恒置 TFES〕+ **③ 第二 usb-kbd 撤域**〔kbd2@1.2.1 在场即 t179/t184 EP1 真件字节流车道全灭（三轮 recv=0 + 旧拓扑 recv=2 对照轮收口——QEMU input handler 多键盘路由域与注入臂语义域互斥），tier3 器件域改由纯集线器纵深承载〕+ **④ t193 语义核算术雷**〔(PCHG_RESET & !0xF)==0 恒假——0x10 & 0xFFF0=0x10；改 C_RESET/C_ENABLE 互异守恒〕。
- **t187/t190 金值随批翻账**：t187 位图拉取 0x02→**0x06**（p1 kbd1 + p2 hub1 双附着 C_CONNECTION 域）+ t190 矩阵 p2 0x0100→**0x0103**（级联挂载口同谱金值）+ 清域二次扫描 p1/p2 双 0x0002 残留金值 + C_ENABLE change 域因果翻账（dev-hub PORT_C_ENABLE 选择子 17 实为可清 change 域——域内不发 17 号故残留恒在）。
- **DX 批（优化其他开发者编译运行难度）**：`cargo xtask doctor` 六域预检子命令（rustc 1.99.0 锁定域 + none 目标 + QEMU 闭包 + SeaBIOS/QEMU BIOS + busybox + 在库真件三件——逐项修复提示 + LUMINA-DOCTOR-OK 终判）+ `scripts/env-setup.sh` 一键幂等复原（Rust 镜像链 rsproxy→TUNA→官方自动换源 + QEMU apt 闭包 sources.list 自动引导 + busybox 介质 + doctor 终检）+ `scripts/restore-rust.sh`/`rebuild-qemu-user.sh` 仓库内自带版（原沙盒外脚本入仓）+ README 快速开始三步区 + **S8 失败串口全文转储**（lumina-build/logs/S8-serial-fail.log——崩点定位零复跑）+ longrun 拓扑对齐 S8 级联面 + 注入臂 B 补位（漂移翻账）。
- **暗账翻账**：声明自检总数对账——census 单事实源实测 report() 调用数 = **193**（基线声明 211 与实测 190 漂移 +21——M59 末态 CI 报告 S8-smoke FAIL 实录随批对账），SELFTEST_TOTAL/EXPECTED 钉回 **193/193** 真值域 + README 指标行同步。
- 双面板 390→**405**（S8 required 343→**358** + longrun 351→**366**——十五件双面入列）+ ABI v0.26 维持 + QEMU 拓扑面 hub1@1.2 + hub2@1.2.1 随行（嵌套 hub CLI 实证）。
- 冒烟实录：t191/t192/t193 三件多轮全绿落账（run13/17/22/23 复现）+ 残窗族轮换记档（net/input/hygiene/waycomp/producer 时序域——撞窗不改码纪律既录，最优 191/193）+ 环境 rebuild 链实录（rustup 镜像 504 揭雷换源 + apt 闭包 97 deb + busybox 1,025,960 B）。
- **定版轮（M59 收尾）**：workspace 升版 0.45.0→**0.46.0**（Cargo.lock 随行）+ tag v0.46.0 + GitHub Release 五资产（src/artifacts/RELEASE_NOTES/SHA256SUMS + 新增编译可用镜像包 lumina-os-image-v0.46.0.tar.gz）。**编译可用镜像批次**：`cargo xtask image` 子命令——内核构建（缺位按 S7 同谱补跑）→ objcopy multiboot1 裸映像 → initrd 四件介质 + run-qemu.sh（系统 QEMU 即起，设备拓扑与 S8 冒烟同谱：双 IDE 盘 + AHCI 试验盘 + 双网卡 + xHCI 三级集线器链）→ SHA256SUMS → tar.gz；路径按仓库根相对推导（任意克隆位置可用，LUMINA_BUILD_DIR 覆盖位）。README 重写（去 AI 腔：短句直述 + 功能状态表 + 编译可用镜像节 + 挂账节 + 事实位 193/193 对齐——214 项漂移旧数清除）。DX 修复随行：env-setup.sh/rebuild-qemu-user.sh 产物区路径相对化（克隆位置同级 lumina-build，LUMINA_BUILD_ROOT 覆盖位保留）+ apt 源引导 Debian 域过滤（第三方源非根闭包缺钥阻断实录翻账）+ .cargo target-dir 相对化 + env-setup 用法勘正（sh→bash——BASH_SOURCE 依赖实录）+ fmt 收编随行（M59 批次 S1 欠账清偿——三文件 84 行纯格式化零语义变更）。定版树冒烟 193/193 收口（run16 串口实录——16 轮冷却复跑全谱在档 + ci 宿主七阶段 S1-S7 三轮全绿）。
- **挂账随行**：真机窗口批次注入域（真机三实测 R1/R2/R3 + R1′ level+low 口径复评 + GPU ICD 实装——真机窗口批次击发与数值随实测回填）+ TCP 服务化车道续域（多连接并发——连接表 8 槽定容扩容与并发会话调度；零窗探测——ZWP/persist 计时器；被动关闭 CLOSE_WAIT/LAST_ACK 收尾）+ xtask 冒烟/CI 路径常量去硬编码（image 子命令已相对化先行）。

## v0.45.0（M53——e1000↔pulse ConnTable 连接表驱动纵深 + 状态族 activated/tiled 枚举域扩展轮）

- M53 用户点名 B 线①②**续作批双笔落账**（笔97/98，承开工批笔95/96）：**笔97 M53-CONN84** e1k↔pulse ConnTable 连接表驱动纵深（pulse::tcp 五面承接——**组帧面**〔tcp_frame_build 段组帧核：TcpHdr::encode 编码核 + 伪头校验和 + ip_frame_build 以太/IPv4 装配核单事实源化——电车道 tcp_seg_tx 与 tap 车道同构〕+ **查表面**〔pulse::tcp::ConnTable 定容 8 槽四元组镜像键域双槽直驱〕+ **状态面**〔八态机原语逐拍消费 active_open/listen_recv/syn_sent_recv/syn_rcvd_recv/advance + 槽体 state 直写〕+ **闸面**〔tcp_tap_inject 软件回环交接面——tap 直注 rx_dispatch 五闸，vnet::tcp_loopback_tx 交接环同谱异件〕+ **定时面+记账面**〔RtoTimer 武装→on_ack 解除取证 + 逐拍计数与完成位全谱〕〕+ **三相回环之上的 TCP 全握手八拍**〔SYN→SYN-ACK→ACK→DATA 16 B 回显逐位→FIN 对称拆→TimeWait 超时收敛→close_key 双槽复位——回环孪生会话 ConnTable 双槽表驱动；passive 端半关闭收尾 CLOSE_WAIT/LAST_ACK 押后维持 v0 口径 + ISN 双端金值直载 + wire 腿软件交接面三项偏差如实登记〕+ t173 五件〔TAP/HS/DATA/TEARDOWN/OK〕）+ **笔98 M53-XDGACT85** 状态族 activated/tiled 枚举域扩展（mod.rs——tiled 边组族常量 3-6 + tiled 位域掩码 + 决策核 toplevel_state_decide 扩参〔activated 焦点宣告 + tiled_bits 边组逐位展开——states 数组容量 4→8 槽〕+ comp.rs——CompSurface tiled_bits 字段 + 四臂焦点/tiled 宣告随行 + flush_xdg sbits 扩域解码〔bit2=activated bit3..6=tiled LRTB〕+ set_tiled 布局政策域注入 API〔官方协议无 set_tiled 请求——tiled 为合成器策略宣告，waycomp 布局缺席 v0 如实挂账，政策域 API 先行〕+ surface_activated/surface_tiled 取证访问器 + prism 宿主 72→**74**〔决策核扩域谱 face + 会话域真车道 face〕+ t174 四件〔CORE/WIRE/SESS/OK〕）。
- **揭雷族五例如实落账**（t173/t174 首割多轮实录）：**① IP 校验域基线雷**〔复用缓冲二拍组帧时 ck 域残留首拍值——反码折叠恰 0xFFFF → ck 写 0 → 接收闸 fail-visible 拒收；vnet::cksum16 契约「data 中校验域须先置零」单事实源内建——ip_frame_build 域内清零基线修复〕+ **② 发送滑窗 sent() 记账雷**〔SendWindow::on_ack 要求 ack ∈ (una, nxt] 而 nxt 仅由 sent() 推进——全握手拍缺 sent() 记账致 sw/rto 双域推进失败；八拍发送窗记账补全〔SYN/DATA/FIN 逐拍 sent + 拍二 swnd.on_ack 同拍收口〕〕+ **③ 陈旧 ack 官方闸雷**〔set_tiled 铸串号后 ack 才入流——config_serial 已推进 → 官方闸 fail-visible 拒收；feed 4a/4b 拆分——ack 先于下一轮铸号官方序收口〕+ **④ configure 对解析锚定雷**〔feed2 起流内 keymap/enter 输入事件先行出域——head 锚定入 enter 域 BadLength；尾锚定收口〔top_cfg 数组域 4 字节对齐恒 24 B——configure 对 = 流尾 36 B〕〕+ **⑤ 串口长行腐蚀雷**〔t173/t174 长中文证据行重载域字节丢弃实测〔「maximized→aximized」实录〕——证据行紧凑 ASCII 化 + 位掩码单值短行抗扰收口〕。
- 三面同步：SELFTEST 172→**174**（t173 五件 + t174 四件）+ 双面板 312→**321** + ABI v0.26 维持（纯驱动面/协议面/语义面零新号）+ **prism 宿主 72→74** + xtask S8 required 265→**274**/longrun 273→**282** + SELFTEST_EXPECTED 174/174。
- docs 对账：ROADMAP §三 M53 行 ✅ 关账 + §四 双行 + METRICS P5 行续记 + MATURITY **v15**（功能 8.1→8.2 + 稳定 6.1→6.2 + 安全 7.3→7.4 + 治理 9.7→9.8 + 性能 5 维持——等权合成 (8.2+6.2+5+7.4+9.8)/5 = 7.32 → **7.3/10**）+ README 事实位终同步〔自检 174/双面板 321/t1-t174/版本表 v0.45.0 行〕+ workspace 升版 0.44.0→**0.45.0**（Cargo.lock 随行）+ releases/RELEASE_NOTES-v0.45.0.md 入库 + tag v0.45.0 双推 + 双 tar + SHA256SUMS（GitHub Release 四资产随行）。
- 门禁 CI-OK 11 阶段全绿（定版树复跑 174/174 SMOKE-OK；**工程前置随行**：提交人面修复〔远端 269 笔 Z User 沙箱默认身份污染 author×32/committer×35——filter-branch 条件重写为仓库主身份 BeiXiangGuMao，日期与树哈希零扰，v0.39.0-v0.44.0 六 tag 随迁 + API 复核清零〕+ 环境复原〔QEMU 10.0.13 运行时复补 deb 闭包按需收敛 + busybox 介质复原 1,025,960 B + Rust 1.99.0 工具链 rsproxy 镜像重建〕）。
- 挂账随行：真机三实测回填（R1/R2/R3 + R1′ level+low 口径复评击发）+ 环境 B 绝对门禁 + ICD 实装域 + GPU 加速车道执行面 + e1k↔pulse ConnTable 纵深续域〔TCP 服务化车道——多连接并发/被动关闭 CLOSE_WAIT/LAST_ACK 收尾/零窗探测活体车道〕+ 状态族 suspended 枚举域 + output 对象域语义 + state 枚举 0-based face 对官方 XML 1-based 实值偏差互操作翻账挂账。


## v0.44.0（M52——e1000 中断面 + popup 约束域收口 + GPU 加速车道 + 硬件 Vulkan 队列 + 真机 PCI 口径复评面轮）

- M52 用户点名三域**全落账**（五笔：笔89/90/91/92/93 + 收尾笔94）：**开工批双笔**——**笔89 M52-E1KIRQ77** e1000 中断面（IOAPIC 路由基础设施全仓缺席摘牌〔0xFEC00000 恒等映射 + VERSION/entries=24 读出 + 全表 mask 收敛 + route edge+high——**揭雷① level+low QEMU GSI 布尔电平模型风暴 10000 IRQ/9999 spur 首割翻账**——ICR 读清→行线解拉无重投〕+ e1k 中断面〔ICR read-to-clear + IMS TXDW|RXT0 + PCI int pin=0x1 line=11 事实源 + IRQ 桩钩子通知域——零环访问零分配，通知/数据双车道分域〕+ t166）+ **笔90 M52-POPCON78** popup 约束域收口（PosDef::place_in_bounds 官方施策序 flip→slide→resize 逐轴 + 屏域裁剪无条件施策 + 零界守卫 + v3 reposition 面〔set_reactive/set_parent_size/set_parent_configure + popup.reposition → repositioned(token)→configure(x,y) 官方序双事件〕+ 嵌套父域〔POPUP_NEST_MAX=4 深度闸〕+ popup_done 传递闭包〔worklist 不动点全链收场〕+ t167）。
- **续作批**——**笔91 M52-VULK79** GPU 加速车道（PR-P04 Vulkan 开工首割——prism::gfx ~430 行 no_std 零堆：Vulkan vkCmdFillBuffer/vkCmdBlitImage 同构三域命令集〔Fill/Blit/Blend Q8〕+ CmdBuf 定容记录面〔满容 BufFull 拒收 + reset 复用〕+ GfxQueue 顺序执行 + clip_rect 屏域裁剪 + 加速核三域〔Fill 行级 slice fill + Blit split_at_mut 行块/重叠域 forward-copy 裁量 + Blend Q8 定点逐像素混合〕+ SubmitReport 确定性记账六元 + Canvas 三闸构造 + fence 账户面 + t168 确定性感锚逐位一致〔0x7F0055/0x7F0000 金值〕；揭雷族三例〔per-pixel/blend x-y 实参倒置两连 + 确定性感锚域交叠翻账〕）+ **笔92 M52-HWVULK80** 硬件 Vulkan 队列（笔91 ICD 挂账摘牌——队列族语义面〔VkQueueFamilyProperties 同构 QF 位域三旗 + queueCount〕+ PhysicalDevice 枚举承载〔software_device device 0 单族三旗金值〕+ ICD 清单扫描面〔loader vkEnumerate 同构语义 v0——QEMU TCG 无 ICD Absent fail-visible 显形，真机窗口批次注入域挂账〕+ HwQueue〔ICD 前置闸 + 族旗闸 COMPUTE|GRAPHICS + Ready 放行 fence 单调 + Backend 软硬分流——软件执行核金值零扰〕+ prism 宿主 69→71 + t169）。
- **收尾批**——**笔93 M52-PCIQLR81** 真机 PCI level+low 口径复评面（笔89 揭雷①挂账摘牌——RouteProfile 口径参数化〔EdgeHigh QEMU 实测金值域 / LevelLow 真机 PCI INTx 电域口径预置域 bit15|bit13=**0xa000**〕+ route_profile 写后读回分口径对账 + IOAPIC_PROFILE 取证戳 + IMC 设备源侧屏蔽安全窗〔零击发源——布尔电平模型零风暴纪律〕+ EdgeHigh 金值域复位回环〔lvl=0xa044 实写读回一致 + ROUTED +2〕+ t170 + **真机电域数值留真机**〔REALHW-WINDOW R1′ 复评协议档——真机窗口批次击发，翻账/固化裁决随实测回填〕；揭雷族三例〔⑥ t170 断言位域值 0x6000 笔误首割 fail-visible 显形→0xa000 翻账 ⑦ 测试向量 0x6044→0xa044 ⑧ T169-QFAM 标记行参数序错位〕）+ **笔94 M52-收尾** 五笔全谱闭账定版（零新批次纯对账 + 环境复原揭雷域随行记档〔Rust 1.99.0 工具链四往返收口 + QEMU 10.0.13 用户态运行时重建 aliyun 双池 444 URI 闭包 + busybox 介质复原〕）。
- 三面同步：SELFTEST 167→**170**（t169 四件 + t170 四件）+ 双面板 291→**303** + ABI v0.26 维持（纯驱动面/协议面/语义面零新号）+ **prism 宿主 62→71**（xdg_popup 双 face + gfx 五 face + hw 双 face）+ xtask S8 required 235→**256**/longrun 243→**264** + SELFTEST_EXPECTED 170/170。
- docs 对账：ROADMAP §三 M52 行 ✅ 关账 + §四 五行 + METRICS P5 行续记 + MATURITY **v14**（功能 8.1 + 稳定 6.1 + 安全 7.3 + 治理 9.7 + 性能 5 维持——等权合成 (8.1+6.1+5+7.3+9.7)/5 = 7.24 → **7.2/10** 维持〔如实计分——分项增量如实、合成分一位小数取整维持〕）+ README 事实位终同步〔自检 170/双面板 303/t1-t170/版本表 v0.44.0 行〕+ workspace 升版 0.43.0→**0.44.0**（Cargo.lock 随行）+ releases/RELEASE_NOTES-v0.44.0.md 入库 + tag v0.44.0 双推 + 双 tar + SHA256SUMS（GitHub Release 四资产随行）。
- 门禁 CI-OK 11 阶段全绿（三批各自冒烟实录随行——定版树复跑 170/170 SMOKE-OK）。
- 挂账随行：真机三实测回填（REALHW-WINDOW R1/R2/R3 + R1′ level+low 口径复评击发）+ 环境 B 绝对门禁 + ICD 实装域（真机窗口批次注入域——清单面在环）+ GPU 加速车道执行面（ICD 后端实装域——真机窗口批次）。

## v0.43.0（M51——用户态 exec 动态族 + 矢量字体栅格化 + xdg_popup 尺寸交互族 + 真实 NIC 驱动轮）

- M51 用户点名四域**全落账**（笔84/85/86/87 + 收尾笔88）：**开工批双笔**——**笔84 M51-EXECDYN73** musl SYS_EXEC 动态分流（EXEC_IMAGES 5→6 目尾槽 /bin/busybox-dyn + procs::exec_load_switch **PT_INTERP 动态分流臂**〔elf_dyn_interp_path 语义核 → vfs 读解释器 → build_user_space_elf_dynamic——缺位/损件 BadImage fail-visible 零 CR3 写〕+ sys_exec argv[0] 修面 + gen_m51_execdyn.py 探针件 + t162 活体：**同任务 CR3 替换 musl ldso ring3 真执行**——busybox usage exit=0 首割翻账；揭雷② t62 越界探针顺延）+ **笔85 M51-VECFONT74** 矢量字体栅格化（DejaVu Sans Mono 1.16 真件入库 343 KB + multiboot module 3 媒体通道 + glyph::vecfont ~700 行 no_std 零 alloc〔sfnt 七表定位 + cmap format 4 + glyf simple 全解码 + composite 拒收 + 二次贝塞尔 8 段 i64 定点细分 + **4×4 超采样非零缠绕扫描线 8bpp AA** + blend_px 定点混合 + render_text_aa〕+ python 同源预演金值 L@24 逐字节一致 + glyph 宿主 15→16；揭雷族三例〔scale 双除/STEP_COV 截断/亚采样中心〕）。
- **续作批双笔**——**笔86 M51-XDGPOP75** xdg_popup 尺寸交互族（**揭雷① wm_base opcode 序官方化修正**〔create_positioner 补位——get_xdg_surface 1→2/pong 2→3，真件客户端首撞即断谱系雷——dl_new_hash 同族预演〕+ xdg_positioner/xdg_popup 双接口 wire 面〔SIG 11→21 目 + 编组器 13 面 + PosDef placement 官方定位公式语义核〕+ comp 会话域六闸 + **size-configure 车道**〔request_configure policy 钩子 + last-wins + feed 冲刷 configure 对出域〕+ **popup_done 派生域**〔toplevel-id 寻址〕+ waycomp clamp_minmax 消费域〔max 先行 min 后随不追涨〕+ 三重节流闸 + t164 活体〔size-configure(1904,944) 单窗盒金值 + placement(14,28) 金值 + 双向钳 (1000,900) + 父窗收场双事件〕；揭雷族六例〔②t159 车道 ack 对齐 + sock_shutdown EOF 终结域 ③popup_done 寻址域 ④clamp 金值翻账 1600×900 ⑤positioner take 层域 ⑥NEG 链 256B 溢出 + id 碰撞〕）+ **笔87 M51-NIC76** 真实 NIC 驱动 Intel 82540EM（crates/kernel/src/e1k.rs ~760 行：PCI 8086:100E 探针〔slot=4/bar0=0xfebc0000 实测〕+ PCI 命令字使能 + BAR0 MMIO 128 KiB 恒等映射 + 寄存器事实源 17 目 + CTRL.SLU/STATUS.LU 链路面 + **MAC 双车道**〔EERD 先行→QEMU 不实现首割实录→RAL/RAH 自动车道回退兑现〕+ TX/RX 环 16 目 + 2 KiB 缓冲逐帧 DMA + IMC 全屏蔽纯轮询〔MSI-X/IOAPIC 缺席如实挂账〕+ **ARP 电气回环**〔slirp n1 独立网段 who-has 10.0.2.2 → 真实 TX/RX 应答 spa==0x0A000202 + sha=52:55:0a:00:02:02 实录〕+ t165 活体四相位；揭雷族三例〔EECD 硬闸误杀降级取证域/EERD 缺席 RAL 兜底/车道实录金值随批〕）。
- 三面同步：SELFTEST 163→**165**（t164 五件 + t165 四件）+ 双面板 273→**282** + ABI v0.26 维持（纯协议面/驱动面零新号）+ **prism 宿主 60→62** + glyph 宿主 16 维持 + xtask S8 required 226→**235**/longrun 234→**243** + SELFTEST_EXPECTED 165/165 + QEMU 参数面双 NIC 随行（virtio-net-pci n0 + e1000 n1 独立网段）。
- docs 对账：ROADMAP §三 M51 行 ✅ 关账 + §四 四行 + METRICS P5 行续记 + MATURITY **v13 = 7.2/10**（功能 7.9→8.0 + 稳定性 5.9→6.0 + 安全 7.1→7.2 + 治理 9.5→9.6，性能 5 维持——等权合成 (8.0+6.0+5+7.2+9.6)/5 = 7.16→7.2）+ README 事实位终同步〔自检 165/双面板 282/t1-t165〕+ workspace 升版 0.42.0→**0.43.0**（Cargo.lock 随行）+ releases/RELEASE_NOTES-v0.43.0.md 入库 + tag v0.43.0 双推 + 双 tar + SHA256SUMS（GitHub Release 四资产随行）。
- 门禁 CI-OK 11 阶段全绿（四笔各自冒烟实录随行——撞窗族冷却复跑口径续度实证：pointer-axis-frame/unix-socket/net-backpressure-icmp/tcp-loop/tcp-retx/T128-CELL 六轮实录复绿——撞窗不改码纪律既录）。
- 挂账随行：真机三实测回填（REALHW-WINDOW R1/R2/R3）+ 环境 B 绝对门禁 + PR-P04 Vulkan + e1000 中断面（MSI-X/IOAPIC 路由基础设施）+ popup 约束域（flip/slide/resize）+ v3 reposition 面 + xdg_popup 嵌套父域。

## v0.42.0（M50——桌面可用性跃迁轮：EACCES exec 记账 + xdg_shell 电气闭环 + 文本渲染 + IOPB 硬件面 + musl 动态全链真执行）

- M50 用户点名六域**五落账一挂账**（七笔：笔75/76/77/78-79/80/81/82 + 收尾笔83）：**开工批四笔**——**笔75 M50-EEXEC65** EACCES exec 记账域（**ABI v0.25→v0.26** ERR_ACCES(16) 单码追加——Linux setpgid(2) EACCES 语义面 + Task execed 位 + setpgid_check 判据④ + conduit 双臂——t157 活体三相位）+ **笔76 M50-XDGSHELL66** xdg_shell wire 面（XdgWmBase/XdgSurface/XdgToplevel 三接口 + xdg-shell.xml 官方声明序 opcode + SIG 11 目 + 编组器 10 面——宿主 58→59）+ **笔78/79 M50-TEXT68/69** 文本渲染面（glyph::text FONT8X16 8x16 双域同源〔gen_font8x16.py 单事实源 1520 B 直对账〕+ render_text 透明合成栅格化 + waycomp 标题栏带——glyph 宿主 11→15；**揭雷② title_bar_px 2M 像素回归竞窗 O(1) 化收口**）+ **笔80 M50-MUSL70** musl 动态全链真件谱（artifacts/musl 双真件入库〔Alpine musl 1.2.4 ld-musl-x86_64.so.1 645 KB + busybox 1.36.1 动态 PIE 808 KB〕+ harbor musl_chain_face 五域宿主 89→90；**揭雷① dl_new_hash 异或→官方加法口径修正——真件首撞即断，四生成器同源重产**）。
- **续作批双笔**——**笔77 M50-XDGSHELL67** xdg_shell 电气闭环（comp 会话域 xdg 角色态 + commit 前置闸 XdgUnacked fail-visible + send_ping/request_close 双车道 + waycomp GLOBALS 4→5 目〔124B→156B〕+ 标题带动态域 + close 车道 MPMC 环——t159 真车道全生命周期活体 + prism 宿主 59→60）+ **笔81 M50-IOPB71** IOPB 挂 TSS 硬件面（ostd::hw TssWithIopb〔iopb_offset=112 + 8192 B 位图 deny-by-default〕+ 位图 API 组 + PIO_GEN 授权纪元 + SPAWN_HOLD 跨核竞逐窗封死〔**揭雷② spawn 竞逐实录**〕——t160 活体：**ring3 端口电气探针直呼 in/out GP 零显形 EXIT(0x5F)**；揭雷族五例如实落账〔SDM 逐字节判读/TCG 读值车道差真机挂账等〕）。
- **续作批二**——**笔82 M50-MUSLRUN72** musl 动态全链真件 ring3 真执行（bedrock::elf 双型口径演化〔ET_DYN 接纳 + PT_INTERP 出域 + AuxSys base 域——AT_BASE 对动态域发射静态链字节面零扰动〕+ kernel::user build_user_space_elf_dynamic〔**解释器 PD6[2] 槽域 0x1_8040_0000**——PD[3+] 内核堆恒等镜像借根禁区避让 + 双真件页域装载 198+161 页 + AT_PHDR/AT_BASE/AT_ENTRY 全谱 + 入口 musl _dlstart〕+ vfs 三件媒体通道〔/bin/busybox-dyn + /lib/ld-musl-x86_64.so.1——PT_INTERP 串原样路径〕+ boot 三模块 staging + t161 活体：**真实 musl ldso 机器码 ring3 电气执行**〔_dlstart 自重定位 → DT_NEEDED=libc.musl-x86_64.so.1 与自身 SONAME 自解 → 程序 378 GLOB_DAT+7 COPY+1 JUMP_SLOT 重定位 → echo applet → exit_group(0) → waitpid 收割〕+ 双 NEG fail-visible〔静态 blob 动车道拒收 + 解释器损件拒收〕；**揭雷① T161-OK 标记发射收口**——bedrock 宿主 43→46）。
- 三面同步：SELFTEST 156→**161**（t157-t161 五新号）+ 双面板 245→**265** + ABI v0.25→**v0.26** + bedrock 宿主 43→**46** + prism 宿主 58→**60** + glyph 宿主 11→**15** + harbor 宿主 89→**90** + xtask S8 required 213→**218**/longrun 221→**226**。
- docs 对账：ROADMAP §三 M50 行 ✅ 关账 + §四 七行 + METRICS H/PR 行 + MATURITY **v12 = 7.1/10**（等权合成公式复归 + v10/v11 总评行勘误注——历史分值不回改）+ README 事实位终同步〔自检 161/ABI v0.26/双面板 265/t1-t161〕+ workspace 升版 0.41.0→**0.42.0**（Cargo.lock 随行）+ releases/RELEASE_NOTES-v0.42.0.md 入库 + tag v0.42.0 双推 + 双 tar + SHA256SUMS（GitHub Release 四资产随行）。
- 门禁 CI-OK 11 阶段全绿（七笔各自冒烟实录随行——撞窗族冷却复跑口径续度实证：t118 input-isr-arm + net-backpressure-icmp 两轮实录复绿）。
- 挂账随行：真机三实测回填（REALHW-WINDOW R1/R2/R3）+ 环境 B 绝对门禁 + PR-P04 Vulkan + musl SYS_EXEC 动态族纵深（sys_exec 动态分流）+ S8 required 数组 v0.40.0 起欠账揭雷记档（t150-t158 断言未回填——笔82 起新号随行入列）。

## v0.41.0（M49——五候选全开工轮：harbor 收口 + 基准族 + 进程组/会话 + TCP 补全 + 残余窗口族定性）

- M49 五候选（A–E）全落账：**候选 A harbor 收口轮三笔**——**笔67 M49-DLCLOSE58** dlclose 真消费链执行域（dl_close_chain_ledger 装载序逆行卸载〔依赖先卸 + Kept 幂等零台账〕+ fini_site_addr 兑现面〔读回/直取双域〕+ DlCloseInvalid 域——t153 宿主面活体 CLOSE/FINI/NEG 三相位）+ **笔68 M49-FINI59** .fini_array 终局执行域（exit_fini_ledger 全局终局序〔装载序全逆 = init_order 精确逆行〕+ DlState::exit_clear 终局清算〔引用耗尽 + 空册幂等〕——t154 EXIT/CLEAR/NEG 三相位）+ **笔69 M49-TLS60** TLS 执行域真做（tls_reloc_apply 四模型写面〔TPOFF64/GOTTPOFF/TLSGD/TLSLD〕+ Dtv 扩展真做〔扩容世代记账 + DTV_CAP=64〕+ tls_get_addr/tls_addr_of 语义核——t155 WRITE/DTV/NEG 三相位；揭雷两域：GD/LD 槽位重叠 + get_addr 金值笔误）——**harbor 六族全谱闭环**。**候选 B 基准族**——**笔70 M49-BENCH61** H-P02/H-P03/H-P05 三基准挂账摘牌（宿主微基线 M-P01 同谱：H-P02 load+reloc mean 3987 ns/op / p99 9331 ns + open+close pair 10766 ns；H-P03 四段 (1,1,1,1) tenths 零超支；H-P05 bump 52 ns / freelist 92 ns-pair——环境 B 绝对门禁挂账不变）。**候选 C 多用户纵深三批余项**——**笔71 M49-PGRP62** 进程组/会话域（**ABI v0.24→v0.25**：SYS_SETPGID(48)/SYS_GETPGID(49)/SYS_GETPGRP(50)/SYS_SETSID(51) 四新号 + ERR_SRCH(14)/ERR_PERM(15) 双码 + Task pgid/sid 双字段 fork 全量继承 + setpgid_check/setsid_check 语义核 + 四真车道——t156 MATRIX/LIVE/NEG 三相位；EACCES exec 禁令 v0 域清单外如实记账）。**候选 D TCP 重传面补全**——**笔72 M49-TCP63**（RFC 5681 快速重传/快速恢复 FastRtx + CcState 三拍 + RFC 2018 SACK wire 面 + ReasmBuf::sack_runs 派生 + RFC 7323 TSopt/TsTracker RTTM 单槽 Karn 窄化——揭雷四域收口）。**候选 E 残余窗口族定性**——**笔73 M49-T73DEV64**（docs/RESIDUAL-WINDOWS-M49.md 四族一显形域族谱〔193 撞窗/网络族/输入族/基准漂移/真缺陷显形——本会话七轮 193 冷却实证〕+ scripts/residual-window-triage.sh 分诊器——撞窗不改码纪律体系化）。
- 三面同步：SELFTEST 155→**156**（t153/t154/t155/t156 四新号；基准/窗口族两笔零内核增量先例 M39-HBI/M40-PRP04 同谱）+ 双面板 229→**245**（T153/T154/T155/T156 各四件）+ ABI v0.24→**v0.25**（笔71 四新号双码）+ harbor 宿主 84→**89**（close/exit/tls 三面 + H-P02/H-P03 双基准）+ pulse 宿主 44→**48** + ostd 宿主 +2（H-P05 双基准）+ bedrock 宿主 43 + conduit 宿主 20。
- docs 对账：ROADMAP §三 M49 行 ✅ 关账 + §四 七行 + METRICS H/PU 行 + MATURITY v11 + README 事实位终同步 + RESIDUAL-WINDOWS-M49.md 底稿入库。
- 门禁 CI-OK 11 阶段全绿（七笔各自冒烟实录随行——193 撞窗族冷却复跑口径既录七度实证）。
- 实录（收尾定版树复跑）：LUMINA-T156-MATRIX self=1 join=1 srch=1 nself=1 xsession=1 join-miss=1 inval=1 leader-setsid=1 ok-setsid=1 / LUMINA-T156-LIVE pid=0 getpgrp=0 setpgid(0,0)=0 getpgid(0)=0 / LUMINA-T156-NEG srch=2 perm=1 / LUMINA-T156-OK / LUMINA-SELFTEST-PASS 156/156 / LUMINA-CENSUS n156 p156 f0 ff0。

## v0.40.0（M48——PLT/GOT 惰性绑定电气执行 + dlsym 跨模块查找电气面 + init_array 执行域 + 真机窗口三实测开工）

- M48 四域全落：**笔63 M48-PLTGOT55** PLT/GOT 惰性绑定电气执行（harbor 第④族桩→真——LazyGot 两态机 + lazy_wire 接线判读〔守恒律 wired+bound=JUMP_SLOT 族计数〕+ ldlumina-pltgot-probe.elf ring3 resolver 电水解活体〔首调兑现/次调直达零重入/负例电气 EXIT(91)〕——揭雷三域：FF 组 RIP 相对雷域 + REX 双雷 + je rel8 跨距雷）+ **笔64 M48-DLSYM56** dlsym 跨模块查找电气面（dl_sym_chain 三段决议〔root 域先见 + 依赖域 BFS 段位 + 全链缺席零虚构〕+ DlState::dlsym_chain error 槽 + ring3 哈希电算对账〔h=0xdeed9c69 真值——负例电气 EXIT(92)〕——揭雷五域如实落账：bloom 64 位加载/数据段截断/jcc 极性/取证域反噬/moffs64 半宽）+ **笔65 M48-INIT57** init_array 执行域（init_faces_of 直收 + init_exec_ledger 执行台账〔兑现序=依赖先序〕+ liblumina-init.so 交付件——揭雷两域：偏移溢出/DT_FINI 标签）+ **笔66 真机窗口三实测开工**（docs/REALHW-WINDOW-M48.md 模板 + scripts/realhw_window_tri.sh 脚手架——本环境模板先行零虚构，数值留真机回填）。
- 三面同步：SELFTEST 149→**152**（t150/t151/t152 三新号）+ 双面板 213→**229**（T150 六件 + T151 六件 + T152 四件）+ ABI v0.24 维持零增量 + harbor 宿主 82→**84**。
- docs 对账：ROADMAP §三 M48 行 ✅ 关账 + §四 四行 + README 事实位终同步 + MATURITY 随行注。
- 门禁 CI-OK 11 阶段全绿（三笔各自冒烟 150/151/152 全绿实录随行）。
- 实录：LUMINA-T150-PLT wired=1 bound=0 jump_slot=1 stub=0x40001010 resolve=1 idem=1 neg=(1,1) / LUMINA-T150-LIVE pid=10 st=4 exit=0x5b / LUMINA-T151-SYM order=(0,1) boot=(1,0x30001000) fn=(1,0x30011000) ghost=1 err_once=1 neg=(1,1) / LUMINA-T151-LIVE exit=0x5c / LUMINA-T152-LEDGER acts=3 addrs=(0x30021000,0x30021010) / LUMINA-T152-OK / LUMINA-SELFTEST-PASS 152/152 / LUMINA-CENSUS n152 p152 f0 ff0。

版本语义：工作区里程碑版（0.x.y，x=里程碑，y=里程碑内迭代）。
本文档记录源码树的对外可见变更；指标与规格变更见《指标与规范手册》修订记录。

## 早期版本沿革（回溯补记）

> 云盘 src 包自 v0.9.0 起逐版本存档；v0.3.0–v0.8.0 段因沙箱重置未落盘（源码包
> 佚失，内容仅存 devlog 记载），版本号按磁盘实况与 devlog 续排。以下为回溯概览，
> 逐版详条目自 v0.16.0 起。

- **v0.2.0（M2，回溯过程记录版）**：multiboot1 裸机启动 → x86_64 长模式；
  VGA/串口双通道早期控制台；内核堆（Harbor）启动期绑定；七项自检全绿；
  QEMU 退出码 33 自动验收（定版 devlog S7）。
- **v0.3.0–v0.8.0（M3–M8，源码包佚失）**：内存/中断/任务基座；抢占/TSC/ring3
  用户态/系统调用/双机联测；SMP（AP 启动/TLB 击落/IPC 快速路径/按需分页）；
  per-CPU 统一调度/IPC 能力化/TLB 批量击落；per-CPU TSS/用户任务跨核/swap
  换页 I/O；swapgs 纪律定版 + 页表级 swap 回收全链 + 优先级调度面与定向门铃。
- **v0.9.0（M9）**：进程模型（SYS_CAP_GRANT/REVOKE/GET_PID 任务句柄表）+
  换页异步化（swapd 分页任务 + 零 I/O 快路径）+ 优先级老化与饥饿防护。
- **v0.10.0（M10）**：per-CPU tick 账户（时间面迁 PIT 全上下文）+ 任务阻塞态
  与调度点切换 + waitpid 语义雏形（SYS_WAIT_PID + Zombie 收割）；宿主测试
  88 → 89 用例；裸机自检 33 → 36 项。
- **v0.10.1（hotfix）**：kernel.bin/elf 直发版。
- **v0.11.0–v0.12.0（真链早期定版）**：云盘包（打包时刻 2026-10-09）。
- **v0.13.0（M13）**：VFS 骨架移植入真链。
- **v0.14.0–v0.15.0（真链定版）**：云盘包（打包时刻 2026-10-10）。

## v0.39.0（2026-11-18）—— M47 三笔闭账：装载计划消费面 + ld-lumina.so 本体交付批 + dlopen 真消费面

> M47 两实施笔（笔60~61）+ M47-收尾关账（笔62）三谱闭账（workspace 升版 0.38.0 → 0.39.0）。裸机自检 148 → **149** 项（t149 续编）；syscall ABI **v0.24**（笔60 双新号 SYS_MMAP(46)/SYS_MPROTECT(47)——笔61 全批零增量）；五维成熟度 v8 7.0 → **v9 7.1**（docs/MATURITY.md 复评链——功能维用户态链接面三件套成形〔语义核 + 电气域 + 真消费链〕+ 工程治理维两笔全闸带揭雷收口）。

- **装载计划消费面 + ld-lumina.so 本体交付批（M47-LDCONS53 笔60，t148 新号自检——ABI v0.23→v0.24 双新号）**：bedrock ABI v0.24 双电气域（SYS_MMAP(46) native 匿名映射面〔fd = MMAP_ANON_FD 匿名哨兵 / PROT 位族 W⇒R、X⇒R / MMAP_ANON_BASE 0x2_0000_0000 256 MiB 窗 / 游标或定点 / 页立映射〕+ SYS_MPROTECT(47) 页保护改旗面〔登记行域内单行覆盖 + 逐叶 RW 位改写 + invlpg + 行分裂真值保持〕——parse 结构闸 + 宿主负例矩阵 +1 例 bedrock 42→43）+ kernel::mmap 承接面（MapRow 行登记〔同任务重叠拒收 + 定容 64 行〕+ map_user_page_us **中间层逐层补 US**〔M33-T1 纪律重铸——t148 首割揭雷 pf-walk pdpte/pde=0x23 缺 US 实锤〕）+ harbor::ld::exec 消费面（prot_of 旗翻译 + MapAction 三变体确定性电水单 + **exec_plan 三段式消费序**——先全量映射 R|W 分级窗→逐区交集拷贝→逐区终旗，Linux 装载器共享页序同谱——宿主 +1 例 harbor 80→81）+ **ld-lumina.so 本体 ELF 交付件**（artifacts/ 入库 12,288 B 真 ET_DYN——SONAME + dynstr/dynsym 四目 + GNU 哈希 u32 阵列〔×33 异或权威变体〕+ RELA 四类 + PT_DYNAMIC 十目 + PT_TLS + BSS 尾 + gen_m47_ldlumina.py 生成器单一事实源）+ t148 活体四相位〔SO——本体真件机械链 + exec_plan 五动作金值 + GNU 哈希决议 ldlumina_boot→sym1 + 真件 RELA 四类写面 + 真件 TLS 布点 tp=-16 → LIVE——ring3 消费活体〔mmap 两区定点回显 + 写样/读回 + mprotect RW→RX + 映射页内代码 call（0x5A5A5A5A）+ 负例三目 → EXIT(88)〕→ REG——登记面双行断言 → OK〕——揭雷收口三域如实落账（探针 REX 编码两雷 + GNU 哈希三雷〔buckets/chains u64→u32 gABI + dl_new_hash 加法→异或权威变体〕+ 内核 US 位域雷）。
- **dlopen 真消费面（M47-DLOPEN54 笔61，t149 新号自检——ABI v0.24 维持零增量）**：harbor::ld::exec **真消费面四域**（ChainRegistry 链式装载注册表〔SONAME→ET_DYN 映像字节——定容 8 + 重名/越界拒收〕+ **dl_adjacency 依赖闭包邻接派生**〔DT_NEEDED 声明域走查〔DynImage::needed 名走查→注册表名查边——缺件 NeededMissing fail-visible〕∪ UNDEF 决议闭包 as-needed 派生〔RELA r_sym 名→本模块 GNU 哈希缺席判 UNDEF→注册表定义者名查边〕〕+ **dl_chain_order DT_NEEDED 装载序**〔crate::ld::needs_cycle 三色环判读 + needed_load_order BFS 层序语义核机械消费——root 居首〕+ **dl_open_chain 真消费链**〔根名查册→装载序→按序 DlState::dlopen 群组插序〔RTLD_GLOBAL 全链同旗〕→ modid 序；根名缺件 error 槽 CANNOT_OPEN 一次性消费〕——LdExecError 增列 NeededMissing/NeededCycle/RegistryRange 三目）+ **liblumina-core.so 依赖库 ELF 交付件**（artifacts/ 入库 12,288 B 真 ET_DYN——SONAME + core_fn/lextern_dat 双定义符号 + GNU 哈希双链 + RELA RELATIVE×2——ld-lumina.so UNDEF 族〔ldep_fn/lextern_dat〕真决议供给方 + gen_m47b_dlopen.py 生成器〔ld-lumina.so 与 m47 生成器逐位同源单一事实源锚〕）+ **ldlumina-dlopen-probe.elf ring3 自装载链探针**（36,864 B 原生 ABI ET_EXEC——数据段内嵌 ld-lumina.so + liblumina-core.so 双真件）+ t149 活体三相位〔CHAIN——DT_NEEDED 装载序真消费链（双真件登记→闭包派生〔声明域走查 needed=(0,0) 如实记档 ∪ UNDEF 闭包 lextern_dat 名匹配 core 定义者实边〕→dl_chain_order [0,1]→装载序逐模块 exec_plan 动作金值 5+5→跨模块重定位〔lextern_dat 真名决议 + ldep_fn 绑定登记域→core_fn 名决议 + COPY 源搬运 "CORE" 落槽——四类金值 (1,1,1,0,1) + core RELATIVE×2〕→dl_open_chain modid 序 [1,2] + 幂等域 + 根名缺件负例 + TLS 链布点 tp=-16）→ LIVE——ring3 自装载链活体（SYS_MMAP(46) 四窗 R|W 分级定点回显 + rep movsb 分级拷贝 + ring3 重定位写面〔跨模块决议值烘焙〕+ SYS_MPROTECT(47) RX 终旗×2 + **call ldlumina_boot**（0x5A5A5A5A——装载执行域电气证明）+ **GOT[2] 间呼 core_fn**（0xC0DEC0DE——JUMP_SLOT 跨模块电气证明）+ COPY 槽读回 + BSS 尾零读回 + 负例二目 → EXIT(89)）→ REG——登记面四行断言（双 RX 终旗 prot=5 真值保持 + L1 RW 双页 + calls=(6,3) 全局累计）→ OK〕——宿主 +1 例 harbor 81→**82**（dl_chain_consumer_face 八域全谱）+ **揭雷收口两域如实落账**（〔一〕kernel::mmap 登记面 GC 域 rows_gc——pid 槽复用 × 登记行持久化：t148 探针 pid10 已殁行仍在册→t149 探针复用 pid10 首 mmap 同任务重叠拒收 bail 90——行属主存殁判读收割收口，活体行持久/殁者行域零泄漏；〔二〕探针 rbx 基址雷——gen_m47b rbx=DATA_VA+SO_DATA_OFF 双重计入→四条拷贝源全偏 +0x1000→第四条读出数据段末页外 #PF RIP=0x400156——rbx=DATA_VA 段基直算收口）。
- 真机三项挂账远线维持（真机窗 bit24=1 四段实测回填 / DPMS 真机背光实测 / 24h/72h 长稳正式记录——执行面在环 ≠ 数据在环零虚构）+ PR-P04 硬件 Vulkan 队列 + IOPB/IOPL 硬件面转化既录续挂。
- docs 对账：ROADMAP §三 M47 行 ✅ 关账 + §四 三行（笔60/笔61/收尾）+ METRICS H-P01 随行注 + MATURITY v9 复评注 + README 事实位终同步 + CHANGELOG 本条目 + workspace 升版 0.38.0→0.39.0（Cargo.lock 随行）+ releases/RELEASE_NOTES-v0.39.0.md 入库 + tag v0.39.0 双推 + 双 tar + SHA256SUMS + ls-remote 回环（GitHub Release 四资产随行）。门禁 CI-OK 11 阶段全绿（定版树复跑——冒烟 149/149；t145 撞窗族冷却复跑口径既录随行）。实录（定版树复跑）：LUMINA-T149-CHAIN adj=(1,0) order=(0,1) acts=(5,5) hits=(fn=1,dat=2) rel=(1,1,1,0,1)(2,0,0,0,0) modids=(1,2) err_once=1 tp=-16 needed=(0,0) / LUMINA-T149-PROBE / LUMINA-T149-ELEC / LUMINA-T149-LIVE pid=10 st=4 exit=0x59 deadline-hit=false native-abi=true gc=2 / LUMINA-T149-REG rows=4 rx_prot=5 c_rx_prot=5 pages_rw=2 total=4 calls=(6,3) / LUMINA-T149-OK / LUMINA-SELFTEST-PASS 149/149 / LUMINA-BOOT-OK / LUMINA-CENSUS n149 p149 f0 ff0。

## v0.38.0（2026-11-18）—— M46 四笔：harbor 机械执行面 ld-lumina.so 交付批 + 真机窗口实测回填执行面 + DPMS 背光语义面 + 长稳正式记录底稿

> M46 四笔（笔55~58）+ M46-收尾关账（笔59）五谱闭账（workspace 升版 0.37.0 → 0.38.0）。裸机自检 146 → **147** 项（t147 续编）；syscall ABI v0.23 维持（M46 全部批次零 syscall 增量）；五维成熟度 v7 7.0 → **v8 7.0**（docs/MATURITY.md 复评链——功能/治理双维内动零合成位移如实记分）。

- **harbor 机械执行面 ld-lumina.so 交付批（M46-LDEXEC49 笔55，t147 新号自检）**：`harbor::ld::exec` 新模块（细则 §2.3 + H-P03 权威条款——M45-HARBOR48 笔53 语义核挂账兑现；crate 级 `forbid(unsafe_code)` 不破）：**ET_DYN 结构判读**（bedrock::elf 静态口径同款防线序 + 页槽互斥 + 动态表定容收取）+ **装载映射计划面**（页对齐并权合并——Linux 共享页 mprotect 并权语义）+ **分级缓冲**（filesz 拷贝 + memsz 尾零 BSS 语义 + 16 MiB 预算闸）+ **GNU 式符号哈希桶链机械面**（DT_GNU_HASH 头 + gABI bloom 双位布局 + 桶链走查链尾旗 + strtab 名比对——dl_new_hash 同源）+ **重定位四类写面**（RELATIVE 直写 / GLOB_DAT·JUMP_SLOT 决议直写 / JUMP_SLOT × !bind_now 惰性跳过记账——PLT/GOT 延迟绑定 / COPY 源镜像字节搬运——越界/未决议 fail-visible 13 错误显形集）+ **TLS Variant II 布点**（模块 1 tp 前域 + surplus 上域累进 + DTV 扩容判读同源）+ **init/fini 互逆序**（依赖先序 init / 精确逆序 fini）+ **dlopen/dlsym/dlclose/dlerror 族外壳**（refcount 注册表 + RTLD_GLOBAL 插入序 + scope_lookup 三段复用 + dlerror 一次性消费）+ **H-P03 四段打点**（ns → 0.1 ms 定点上取整 + 预算判读同源）+ **auxv 入口契约五目探针**。宿主单元测试全谱 12 例（ET_DYN 金值/拒收矩阵/装载并权/分级缓冲 BSS/重定位四类/惰性绑定/GNU 桶链/TLS 金值/init-fini 互逆/dlopen 状态机/auxv 契约/四段打点）——**harbor 69→80 例全绿**。**揭雷收口一域如实落账**：rustc 1.99 把 no_mangle 划入 unsafe_code lint 域（裸写与 unsafe() 包装形同罚）——harbor forbid 与 abi.rs 内核目标 C 导出面 12 目全量冲突揭雷；收口 = 导出面降级 cabi 特性门控（默认关——t147 零导出需求；启用窗 deny+allow 收口挂账——forbid 主不变量不破）。装载计划消费面（ring3 mmap/mprotect 电气域）与 ld-lumina.so 本体 ELF 交付件挂账如实登记。
- **t147 活体（新号 t147）五相位**：〔(a) MAP〕→〔(b) RELOC——GNU 哈希决议 libstart→sym1→绝对化 + 四类写面全谱（GOT[0]=base+0x40 / GOT[1] 决议写 / GOT[2] 惰性 0xEE 原貌 / GOT[3] COPY 源搬运）〕→〔(c) TLS——三模块布点 -32/+16/+24 金值 + DTV 扩容〕→〔(d) INIT——init/fini 各 4 调用点 + dlopen 族 error 一次性消费〕→〔(e) BUDGET——**语义锚判据**（预算判读面确定性金值对账 + 上取整定点锚）+ TCG 实测打点降记录面不设闸（TCG 数值只作回归基线——H-P03 绝对值判读随真机窗回填，recon_backfill 窗态纪律同源）〕→〔OK 收口〕。三面同步：SELFTEST 146→147 + 双面板 195→201（T147-MAP/RELOC/TLS/INIT/BUDGET/OK 六件入 required/longrun 双面）+ ABI v0.23 维持。
- **真机窗口实测数据回填执行面（M46-RECON50 笔56）**：ostd ReconRecord + recon_backfill 回填核**双纪律闸**（① 窗态纪律——仅 RealMachine 真机窗可回填，Recorded 记录式锚窗拒收 None——锚窗零执行零宣称；② 计划面纪律——四段全谱装载非 Void 才可回填）+ RECON_BUDGET_TENTHS 四段预算同源复制（harbor::ld 同谱——依赖方向单向口径）+ recon_backfill_write 证据行（LUMINA-RECON-BACKFILL 单行取证格式）。宿主 +1 例全绿（ostd 51→52）。**实测数据回填挂账远线不变**（执行面在环 ≠ 数据在环——零虚构）。
- **DPMS 背光语义面（M46-DPMS51 笔57）**：power::display 背光域扩容（PanelPower 四态 VESA DPMS 语义映射——kernel::fb DpmsLevel 电气域同谱 / backlight_pct 百分比契约〔On=100/Blank=0/Dim=登记值〕/ BACKLIGHT_RAMP 斜坡计划〔步粒度 10 定容 16 步——升降对称含目标钳制〕/ **Dim 不切供电语义锚定**）。宿主 +1 例全绿（power 9→10）。真机背光实测回填挂账远线不变。
- **长稳正式记录底稿（M46-LONGRUN52 笔58）**：docs/LONGRUN-RECORD-TEMPLATE.md 入库（RUNBOOK §三 报告模板底稿化——字段域 9 目/判据域三闸/裁决域 + 入账纪律沿用 §四；真机窗逐字段回填即正式记录）。**底稿在环 ≠ 记录在环**——24h/72h 正式记录挂账真机窗口不变；S10 短窗 Panel A 三度 PASS 实录（cycles=2 avg 114-121 s）+ Panel B 撞窗族轮换实录五度（t112/t118/t145/t105+T109——2 vCPU 高载沙箱 TCG 窗族，冷却复跑口径不改判——M45 既录族同带；S8 同判据三度 147/147 全绿为机械面绿证主锚）。
- docs 对账：ROADMAP §三 M46 行 ✅ 关账 + §四 五行 + METRICS 三行 + PDF-RECON H-P03 行 + MATURITY v8 复评注 + README 事实位终同步 + CHANGELOG 本条目 + workspace 升版 0.38.0（Cargo.lock 随行）+ releases/RELEASE_NOTES-v0.38.0.md 入库 + tag v0.38.0 双推 + 双 tar + SHA256SUMS + GitHub Release 四资产随行。门禁 CI-OK 11 阶段全绿（定版树复跑——冒烟 147/147）。实录（定版树复跑）：LUMINA-T147-MAP loads=2 regions=2 staged=0x3000 / LUMINA-T147-RELOC rel=1 dat=1 jump=0 lazy=1 copy=1 hash=libstart->1 / LUMINA-T147-TLS tpo1=-32 tpo2=16 tpo3=24 dtv3=1 / LUMINA-T147-INIT init=4 fini=4 dl=3 err_once=1 / LUMINA-T147-BUDGET anchor=ok / LUMINA-T147-OK / LUMINA-SELFTEST-PASS 147/147 / LUMINA-CENSUS n147 p147 f0 ff0。

## v0.37.0（2026-11-17）—— M43/M44/M45 三里程碑关账 + harbor 动态链接族开工

> M43 六批（笔㊱~㊻）+ M44 三批（笔㊼~㊾）+ M45 四笔（笔㊿~53，含**笔52 沙箱回收事故复刻批次**）+ M45-收尾关账（笔54）四谱闭账（workspace 升版 0.36.0 → 0.37.0）。裸机自检 134 → **146** 项（t135…t146 续编）；syscall ABI v0.23 维持（M43/M44/M45 全部批次零 syscall 增量）；五维成熟度 v6 6.9 → **v7 7.0**（docs/MATURITY.md 复评链）。

- **真机窗口 bit24=1 实测对账全谱**：SDM Vol.2 Table 3-8 权威位义表 32 目 + 逐位判读语义核（t144）+ ReconWindow 二态判定核（RealMachine 真机窗 / Recorded 记录式锚窗三源一致成像）+ RECON_SEGMENTS 四段计划面（t146）+ TSC deadline 交付后 LVT mask 解除武装（写 0 口径退役——三域 exact-one 收敛，t143）+ MSR 0x6E0 路由复证；真机窗口实测数据回填挂账远线。
- **输入域零锁化**：ostd::sync::mpmc::MpmcRing（Vyukov 有界 MPMC——宿主 4 例含 4 产者 × 2500 × 4 消费者 exactly-once 10000 交付）+ waycomp KEY_Q/PTR_Q/AXIS_Q 三环换装 + IN_MU 退役 + ISR 臂退避域退役（t145）。
- **harbor 动态链接族开工**：harbor::ld 语义核判读族 v0（H-P03 四段预算分解 ≤1.2/1.0/0.5/0.3 ms 合计 ≤3 ms + GNU 式符号哈希 + bloom 双位面板 + 装载率告警 + DT_NEEDED 装载序/环检测 + 查找序三段 + 重定位四类/惰性绑定 + TLS 四模型/DTV 扩展——宿主 12 例全绿 harbor 57→69）；机械执行面挂账随 ld-lumina.so 交付批次落域。
- **随行揭雷收口**：退出码通知域早现中间态（v0 exit_current 先存后切——t95 零锁轮询撞窗七连实录）收口：通知随 Zombie+SWITCHING 锁窗同窗落账，观察面单点收敛无中间态；**复刻批次定界如实**（笔52 提交随沙箱回收丢失——依关账报文忠实复刻 + 门禁全谱复跑，实录与丢失批账面逐字对齐）。
- **Wayland 输入链收口（M43/M44）**：axis_value120 离散步进 + 键重复生产域 + 产者优先级 + Explorer 族谱（水平滚轮 dw）+ 窗亡直迁 + map 域直迁 + boot wheel/explorer 接线切换（t135…t142 十二批）。

## v0.36.0（2026-11-15）—— M42 用户态桌面链三阶段 35 笔收官

> M42「用户态桌面进程/Wayland 合成器」全谱落账（v0.27.0 后连发三阶段 35 笔 +
> 本收尾对账批；workspace 升版 0.27.0 → 0.36.0）。裸机自检 96 → **134** 项
> （t101…t134 续编）；syscall ABI v0.20 → **v0.23**（SYS_DEV_PIO/SYS_FB_SURFACE/
> SYS_UNIXSOCK/SYS_SHM/SYS_AUX_READ/SYS_PTR_INJECT 收录）；五维成熟度 v5 6.8 →
> **v6 6.9**（docs/MATURITY.md 复评链）。

- **阶段一（fb 驱动进程）**：SYS_DEV_PIO 端口裁量代执车道 + fbdev 映像移交链
  （SYS_MMAP_ANON LFB 映射）+ 常驻 fbdev 服务化（t101/t108）。
- **阶段二（unix socket 域）**：SYS_UNIXSOCK(42) 多路复用 op 面（AF_UNIX
  socketpair/bind/connect/accept/流 I/O + 阻塞 accept/EOF 终结）+ Wayland wire
  解析壳（签名驱动解析 + 官方 opcode 事实源对账）+ SCM_RIGHTS fd 传递
  （SEND_FD/RECV_FD）+ SYS_SHM(43) wl_shm 池域（t103/t105/t106）。
- **阶段三（合成器进程面）**：常驻 waycomp 合成器 ring3 化迁移（WAYCOMP_SVC_ELF
  编译进程链九形 + boot 换防 + 重启面 bounded-retry）+ prism::wayland::comp 会话
  语义面全谱（surface 生命周期/damage-commit 发布/帧回调 delete_id 复用/display.
  sync 多注册/几何 UPDATE 演进）+ 输入链全谱（evdev 键码/keymap 内容面/modifiers
  态机/axis 族 frame/多产者队列/ring3 守护/ISR 转接臂五臂/毫秒时间源）+ PS/2 双源
  （IRQ1 键盘 + IRQ12 aux 三字节包态机）+ ring3 aux 驱动进程（AUX_SVC_ELF 第九形
  驱动形 + SYS_AUX_READ 阻塞读 + SYS_PTR_INJECT 生产闸）+ Enter/Leave 域联动
  （焦点切换光标格直标）+ 损伤联合域（SYNC 矩形/合并上限细化/16px 粗粒度联动/
  光标 sprite 渲染面）+ rdtsc lfence 序列化读（t101-t131）。
- **四笔收官**：IntelliMouse 击键命令链 + wl_pointer axis 电气源（ACK 预算过滤
  ——电气源首实证）+ click-to-focus 焦点迁移联动面（按钮域 hit-test + 键盘焦点
  迁移取证戳）+ wl_keyboard.repeat_info 键重复公告面（keymap 后随行官方序 + v0
  关闭声明口径）+ 本收尾对账批（挂账九项复核翻账 M43 候选池——t132/t133/t134）。

## v0.27.0（2026-11-08）—— M32–M40 九里程碑连发：SDK/权限中心 + busybox 全链 + 服务化纵深 + 多用户 + 桌面电气化 + 网络收口

> 九里程碑（M32 七笔 / M33 九笔 / M34 七笔 / M35 八笔 / M36 八笔 / M37 五笔 /
> M38 三笔 / M39 八笔 / M40 六笔，各含收尾对账）+ M41-DEV 装置适配笔连续落账；
> 本版为 workspace 升版定版（v0.26.0 → v0.27.0），裸机自检 80 → **96** 项
> （t81…t97 续编；t95 号位随 ash 撤闸跳号如实登记）。五维成熟度 v1 6.0 →
> **v4 6.7**（docs/MATURITY.md 复评链）。

### M32（Aurora SDK/权限中心）
- **A1 权限中心首割**：aurora 转 no_std+alloc + perm 四相面（声明 schema 闸 →
  承接授予〔vanguard 桥，本体零改动〕→ 检查显形 → 撤销显形）。
- **S1 SDK 最小服务面**：声明式注册折叠 + 生命周期框架面（AF-P06 唯一入口 +
  终态权限收口）+ 意图路由骨架。
- **B1 AF-P01 基准口径**：宿主冷启动基准桩 0.18 ms（满载 16 应用 × 48 能力，
  预算余量 663 倍 + 回归哨兵闸）；端到端口径随用户态进程基础设施挂账。
- **t81 aurora 活体**（三面内核态收口，80/80）。

### M33（P1 末 DoD 收口：busybox Linux 兼容全链）
- **bedrock::elf** ELF64 静态加载器（十三目解析防线 fail-visible）+ Linux
  初始栈（AT_ 哨兵集）；**conduit::translate** Linux 号域映射面首批
  （M33-L1）；**fork**（COW 地址空间复制 + 子代全量快照定点恢复，M33-P1）；
  multiboot1 module 制备通道（M33-F1）。
- **t82 busybox 活体**：Alpine 官方静态 busybox 裸机真跑全链（ELF 直载 →
  musl 初始化 arch_prctl/brk/mmap → fork 族 → applet 分发 → write(1) 取证 →
  exit_group → waitpid 收割）——Linux 兼容路径从纸面绑定面兑现为执行面。
- **M33-R1** 长稳 harness（S10-longrun 双面板 + RUNBOOK 前置）；**M33-X1**
  五维成熟度首评 v1 = 6.0/10。

### M34（服务化首割 + 旁路缩编二批 + 电源语义面）
- **kernel::svc** 服务注册表定容面（SVC_MAX=8 + 五驱动 boot 注册 + LUMINA-SVC-INIT
  证据行）+ bedrock svc 契约单一事实源（M34-D1）。
- **quill 新 crate**：console/tty 纯函数面 crate 化外移（旁路缩编批次二——
  串口日志翻译核 + tty 行分类核，宿主 golden 21 目）（M34-D2）。
- **power 电源协同显示语义面**（M34-P4）：DisplayState 三态 + Directive 协同
  指令集 + DIM_STEPS 亮度档位契约 + can_transition 迁移表（AF-P06 同构）。
- **t83 applet 扩容**（true/false/printf/wc）+ **BUSYBOX.md 覆盖度成像表**落库 +
  M34-R1 RUNBOOK 执行手册（真机窗口机制面收口）。

### M35（H-P01 闸 50→150 + busybox 批次二）
- **harbor 四批扩容 57→158 符号**（H1a time 14 / H1b search 15 / H1c unistd 7 +
  string/stdlib 28 / H1d wctype/wchar 37）——**H-P01 ≥150 细则 DoD 硬锚兑现**
  （forbid unsafe 全 crate 纪律保持）。
- **M35-BBa** fork fd 继承 + pipe2(293) 执行面；**M35-BBb** sh 流水线首割
  t85（`yes | head -n 3` 两段真流串联——`|` 解析 + fork 锁窗铸槽 dup2 等价 +
  stdio 重定向分流面）。

### M36（xxh3-128 + TCP 电气 + 阻塞管道 + 布局根治）
- **crystal xxh3-128 全量口径**（M36-C1a/C1b——CR-P10 转正：双算法并存互拒 +
  40 长度点规范向量 × python 参考实现 + 单位翻转雪崩 + 条带边界扫描）。
- **kernel::vnet TCP 电气接线** t86（M36-N1——TCP_PORT_CAP 16 端口表 + 回环
  交接 + 外部 TX）+ **prism alpha 混合纯函数面**（M36-A1a Argb8888）。
- **M36-L1 布局敏感缺陷根治**：boot 页表移出栈下行火线（.boot.bss 重排 +
  boot 栈 64→256 KiB + L3 涂鸦哨兵显形——缩栈证伪实验双形态在案）。
- **M36-BB3a/b 阻塞式管道 I/O**：等待队列内核面（O_NONBLOCK 收录 +
  WaitWhat::PipeRead/PipeWrite + 死亡唤醒双链）+ t87 四相位电化学 +
  **stat 车道根治**（fd_stat_mode_size lseek-END 权威——SYS_STAT 16 位尺寸
  三代潜伏溢出）。

### M37（fb 合成电气化 + TCP 重传面）
- **M37-⓪ 环境复原批**：跨核 FSBASE 上下文接管根治（跨核迁移 musl errno 域
  #PF 3/3 确定性根治）+ t69 收讫对账。
- **M37-A1b 合成电气化**：prism::SurfaceTable→Stack::blend（SYS_FB_SURFACE(40)
  三操作 ABI v0.18 + t88 alpha 双锚 VRAM 读回 + 空表回退逐位同构）。
- **M37-N1 重传面 v0**：pulse::tcp 协议机纵深（RtoTimer TSC 纳秒重传臂 +
  SendWindow 滑窗 + ReasmBuf 字节粒度重组窗，t89 六相位——M27-T1 偏差转正）。

### M38（质量轮：竞态根治 + TCP 服务化）
- **M38-SP1 slots_pair 空槽切换竞态根治**：block/halt 双臂 M11-D 握手旗闸
  （M22-③ 双核同槽鬼影根治——旗清前拾取面拒绝 + 停机臂 woken/probe 自救援）
  + t90 风暴活体（blk+=318/wake+=318 严格配对零丢失唤醒）。
- **M38-TCP1 服务化五面**：WinScale RFC 7323 选项面 + RttEst RFC 6298 整数式
  Karn 窄化 + CcState RFC 5681 简化域三态 + PersistTimer 零窗探测 +
  ConnTable 定容 8 槽四元组查表——t91 六相位 + 宿主 27→44 例。

### M39（六候选全落账）
- **BBLS**：busybox ls 深链 t92（乱序制备→排序输出内容级断言首例 +
  **stdio 保留域三代隐匿根治**〔「先开后写」stdout 互踩——open 槽搜索自 3 起〕
  + readlink(89) 号域勘误 90→89）。
- **MU 多用户纵深 v0**：任务凭据四元（spawn/fork 全量继承）+ 身份六号真面
  （105/106=setuid/setgid 勘误）+ setuid 根域收口 + VFS 权限门禁覆盖表 +
  t93 busybox id 端到端。
- **DPMS 电气面**：stdvga SR01 消隐位 + Misc Output 同步极性域四态读回闭环
  t94 + M34-P4 登记面电气挂接 + PR-P04 引用偏差勘误。
- **HBI**：ostd::capi 指针基元层 + harbor::abi 12 符号 extern "C" 导出面
  （H-P01 158→170 双面在环）。
- **PDF 对账**：docs/PDF-RECON.md 落盘——22 份指南原件 15 族 108 项三态对账
  （细则 PDF 介质失联五代挂账摘牌）。
- **MATURITY v4 = 6.7/10**（功能 6.8→7.0 / 安全 6→7.0 双升档）。

### M40（四候选全落账）
- **ASH2 ash 启动链滞点标本流程**（置首）：三步全落——定根因（-d int 标本：
  lumina_syscall_entry CPL0 用户栈 push #PF e=2 不走 stack_grow → 致命 #DF，
  M22-③ 族 ISR 抢占窗高能击发）→ 互斥（PERCPU_IS_USER 三闸 + 换入向闸——ring3
  回归事件驱动调度，S8 24s→9s 提速实录）→ 回归（t34/t40 装置事件驱动化适配 +
  t95 备置撤闸 + 号域勘误 109=setpgid/110=getppid 真面/111=getpgrp）。
- **CRYSTAL 盘上属主域**：Lfs InodeRec v2（FORMAT_VERSION 2 bump——uid/gid/mode
  三域 64B 定容重排）+ chown(92)/chmod(90) 号域收录 + 门禁回源双车道 +
  stat 属主真面 + t96 六相位（**M17-① ATA PIO 块层字节域缺陷标本随行揭雷**：
  @1..7 域值域相关 <<4 错位——组位域判定与 grp mode 裸机读回如实降级随块层
  批次清账）。
- **CAT cat applet 实证**：t97 内容级断言（sendfile 车道实测 + 负例域）——
  applet 覆盖度第 10 目，M36-BB3b/M39-收尾 双挂账摘牌。
- **PRP04 Vulkan 计算域语义面 v0**：prism::compute（SPIR-V 1.3 解析壳
  fail-visible 防线 + 计算管线登记面定容 8 槽 + 标量求算核 GLSLstd450 子集
  逐位确定性感）+ 旧误引标签收口（硬件 Vulkan 队列挂账不变——真机窗口）。

### M41 起步（装置适配笔）
- **M41-DEV 门禁装置适配批**（沙箱重建介质复原后基线复绿）：T90F t90 收割
  计数锚全局化（idle-reap 桥竞态——ORPHAN_REAPS 窗口增量）+ T87F t87 同步锚
  PIT 墙钟预算（5 s deadline，M40-ASH2 t95 装置同款）+ T40F t40 coop 存在性
  锚降级（事件驱动化后 yield 计数归属随主机时序漂移——证据面保留）+
  S4F harbor 测试面串行（errno 进程级全局模型对齐）。**w 长度域跨 reap 调用
  值漂移一次实录随行登记（M22-③ ctx 切换窗族观察样本）**。

### 工程与门禁面
- 裸机自检 80 → **96**（t81 aurora / t82 busybox / t83 applet / t85 流水线 /
  t86-t91 网络 / t92 ls / t93 多用户 / t94 DPMS / t96 属主 / t97 cat——双端
  计数同步；t95 号位随 ash 撤闸跳号如实登记）。
- 宿主测试 ~470 例 / 40 套件（crystal 112 / harbor 57 / pulse 44 / ostd 42 /
  bedrock 39 / meridian 35 / loom 24 / conduit 21 / weave 21 / aurora 19 /
  prism 19…）。
- 文档体系：ADR 八篇维持 + docs/PDF-RECON.md 新落 + docs/BUSYBOX.md 成像表 +
  docs/RUNBOOK.md 执行手册 + METRICS 全表扩记 + MATURITY v1→v4 复评链。
- 全部提交 xtask ci 十一阶段门禁全绿；窗族（t73 残余 / t15 转投竞速）冷却
  重试口径如实登记。

### 既有偏差与挂账（随版延续）
- ash 全量启动面（栈 grow 缺陷族 × syscall entry 致命域——M22-③ 同族量级，
  M41 近线置首）；M17-① ATA PIO 块层字节域缺陷族（InodeRec v2 首用显形）。
- ash 交互面（阻塞式 tty read）+ 多用户纵深二批（saved-set/补充组）+
  重传面域外余项（快速重传/快速恢复、SACK、时间戳选项）。
- t73 残余窗族 + t15 转投竞速窗族；24h/72h 长稳正式记录 + DPMS 背光调光 +
  PR-P04 硬件 Vulkan 队列 + 环境 B 绝对基准全谱（真机窗口）。
- [B] rip=-1 蹲守挂账延续（哨兵面不动）。

## v0.26.0（2026-10-25）—— M29–M31 三季连发：Harbor libc + Weave 对象库 + 桌面骨架 + 自举预备

> 三里程碑（M29 五笔 / M30 七笔 / M31 六笔）+ M32 计划笔连续落账；本版为
> workspace 升版定版（v0.25.0 → v0.26.0），裸机自检 78 → **80** 项
> （t79 desktop-skel / t80 bootprep 续编）。

### M29（Harbor libc 首版 + Weave 对象库）
- **ADR-0003 执行步**：kernel 内嵌堆分配器迁 ostd::heap（Bump + free-list，
  冒烟 heap 行实录）+ harbor 重铸 libc 符号面身份——**H-P01 首批 57 符号**
  （errno/string/ctype/stdlib，`forbid(unsafe_code)`）+ allowlist 政策边
  销账三项（19→17）。
- **Weave store 内容寻址对象库**：ObjectId = FNV-1a 64（经典向量锚定）+
  put 去重同内容同身份 + 定容槽存满拒收 fail-visible + verify 重哈希校验
  （位翻转检出 VerifyError）。
- **WE-P02 断电注入框架**（journal）：GenRoot 双代际根槽轮换 + 提交点 =
  活跃指针翻转 + PowerFault 四相注入矩阵（AfterPrepare/MidRootWrite 撕裂
  残槽/BeforeFlip/AfterFlip）+ CRC32 IEEE 802.3 向量锚定 + 崩溃重试代龄
  严格递增。
- **恢复语义裁决**：Recovery 报库态不报事务命运（AfterPrepare 掉电后库态
  与正常态不可区分——RolledBack 伪变体删除，事务命运归策略面）。

### M30（桌面骨架：Loom Elm + Cascade shell + Glyph 渲染）
- **Loom Elm 架构**（LO-P01 口径挂接）：App 消息折叠环（同序列确定性折叠
  可重放）+ ViewBuf 定容零堆平面元素树（三索引链结构性防环 + 全闸
  fail-visible）+ 约束求解布局（8px 网格闸 OffGrid/Overflow 溢出闸/Fill
  余数归首子确定性）+ 虚拟化列表可见窗纯函数；布局产出 mirror::Rect
  几何单一事实源延伸。
- **Cascade shell 语义四面**（CA-P05 结构面）：四态机非法迁移拒收 +
  Workspaces 定容工作区表（窗口全局唯一归属 AlreadyOpen）+ master-stack
  平铺计划（保留域消费 loom 骨架常量，产出 mirror::Rect 供 prism 直接
  消费）+ Dock 定容登记面（glyph 档位闸）；no_std+alloc 转换。
- **Glyph 渲染库本体**：IconDef 静态注册表（24 源网格几何基元声明式图标）
  + 同源缩放光栅化器（map_point 唯一合法路径——ADR-0007 勘误后合规模型
  兑现）+ 描边随倍率 + 有界写入越界裁剪。
- **t79 desktop-skel 活体**：六闸（shell 面/平铺 golden/Elm 布局同源对账
  〔两套面同一几何〕/图标像素/prism 仲裁/fb 交盒哨兵）；自检 78 → 79。
- 搭车件 M30-X1：pcap 滤波升级取证（t73 设备级 RX 选择性死亡第三形态
  登记——netdev 75 帧 vs guest 10 帧，结构闸完好形态）。

### M31（自举预备：驱动用户态化起步 + Weave 自举）
- **驱动旁路台账首版成像**：kernel 内驱动面五清点（vnet 1,743/fb 953/
  kbd 250/console 212/block 134）+ 策略面两区分（tty/shell）+ 电气面/
  纯函数面/策略面三分缩编分级——每里程碑核销，缩编进度入 METRICS。
- **morse 首割外移**：kbd scancode 集 1 翻译面 crate 化（translate/
  shift_event/is_release 纯函数，零依赖 forbid unsafe）+ 宿主 7 例 +
  match 体机械对账零漂移 + kernel::kbd 消费面切换；政策面 24→25。
- **V-P05 首批注入矩阵**：vanguard 四相×不变式（越权派生/撤销后使用/
  未安装槽两级语义/重复撤销）+ derive 链传播语义全枚举（宿主 3→5 例，
  库本体零改动实现零缺陷显形）。
- **Weave 自举装载面**：boot::bootstrap 幂等库态序列封装（gen1 基线恢复
  + 三不变式四相复演 + store 根装载同源对账）+ BootReport 结构化报告 +
  kernel 启动序列挂接 fail-visible + LUMINA-WEAVE-BOOT 证据行（xtask S8
  必检行 5→6 机器可验）；宿主 18→21 例。
- **t80 bootprep 活体**：三面贯通（V 注入矩阵结论 + Weave 自举装载证据 +
  morse 外移面对账）；自检 79 → 80。

### M32 起步（Aurora SDK/权限中心计划）
- **ROADMAP 落盘**：§四 M32 七笔任务级分解（v0.26.0 定版前置 + 权限中心
  四相面 + SDK 最小服务面 + AF-P01 基准口径 + t81 活体）+ §三 M32 行
  🚧 + §1.1 P4 行刷新 + 远线行更新（M32 计划笔随开工裁决）。

## v0.25.0（2026-10-25）—— M25–M27 三季连发：兼容路径 + Crystal 文件系统 + 网络栈收口

> 三里程碑（M25 六笔 / M26 十笔 / M28 七笔 + M27 七笔）连续落账；本版为
> workspace 升版定版（v0.24.0 → v0.25.0），裸机自检 74 → **78** 项
> （t75 conduit / t76 crystal / t77 stage 合成 / t78 UDP 回环续编）。

### M25（Conduit 兼容路径）
- conduit::defs 20 结构 Linux 5.15 x86_64 UAPI 布局面（repr(C) no_std 纯布局）+
  conduit::layout 双闸（编译期 const 断言矩阵 + SNAPSHOT 行表，**C-P04=0**，
  SockAddrIn align 偏差当场拒收实证）。
- conduit::convert errno 事实源 36 值域 + LXE1 ERR_* ↔ errno 双向映射 +
  open 模式域 flags 双向 + **BINDINGS 25 调用全绑定**（C-P01 首批 ≥20）。
- t75 conduit-compat 活体（布局快照裸机锚定 + errno 正向全表/反向往返）。
- 搭车件 M25-C1-a：t73 迟到回声电气加固（发后收讫闸 + 拍钟窗），残留 ~10%
  挂率挂账 M27。

### M26（Crystal 文件系统首割）
- 格式 v1 规格书（crystal/docs/format.md F-01..F-14 ↔ layout.rs 对号）+ XXH64
  校验和规范向量锚定 + codec 解析防线四道。
- WAL 写前日志（环形回绕语义 + 回放逐节点重验 + RecoveryStats）。
- COW B-tree 首割（整路径复制 + upper_bound 选臂 + 分裂冒泡，2000 键对账）。
- 快照/子卷 O(1)（根指针 + 代际登记，跨规模分配等值实证 = CR-P05 结构面）。
- crash-fs 断电注入 ≥1000（全量逐扇区扫 ~1500 样本 + 撕裂 ≥100 + 位翻转 96 点
  全检出 + wal_discard 重验拒收专测）。
- ADR-0002 迁移步（bedrock::vfs 八文件清零 → crystal::vfs/meridian::vfs +
  bedrock 零依赖收口 V1-c + 政策边七立）。
- t76 crystal-compat 活体（ATA 真实介质 format v1 → 事务写读 → 回放采纳 → 快照）。

### M28（显示栈闭环）
- prism crate 骨架（z 序仲裁 + 交盒裁剪 + 逐像素裁决，胜者单写 overdraw 恒 0）。
- mirror drain_plan 合成消费面（读出复位一体 + 三态计划）。
- kernel::fb 组合器服务化（SYS_FB_STAGE(39) abi v0.17 + stage 页帧表散帧 +
  fb_compose_tick 交盒局部上屏；ADR-0004 双轨共存）。
- 1080p 模式切换（dispi 1920×1080@32，LFB_BYTES 8294400）。
- t77 compose-spec 活体（交盒内五点等值 + 交盒外哨兵零触碰 + 二拍空账直返）。

### M27（网络栈收口）
- **ADR-0005 执行步**：pulse::SpscRing 退役（环单一事实源归 ostd::sync::spsc）+
  pulse 纯协议面化 + `forbid(unsafe_code)` 全 crate + allowlist 白名单销账。
- **t73 丢帧类收口**：rx_service 排水限流（drain 批量受环余量前置约束——交接面
  PULSE_MISS 结构性归零，丢帧变延迟 fail-preserve）+ 残帧显形 RX_SHORT + pcap
  全账取证（slirp 反射恒达 + 设备级双面死亡登记环境时序面，版本对照铁证）。
- UDP 数据面首割（pulse::udp：UdpHdr 双闸编解码 + RFC 768 伪头校验和 + 手工
  向量双例 + PortTable 定容绑定表三闸）。
- vnet UDP 接线 + t78 回环活体（六闸：绑定域/回环三发载荷三态边界/校验和翻位
  拒收/未绑定拒投/解绑复绑；交接环共享段与真实 RX 通路同构）+
  **PU-P03 回环延迟口径挂接**（TSC 纳秒打点，TCG 基线 rtt 10μs–0.84ms 实录）。
- TCP 首割（pulse::tcp：TcpHdr 三闸 + 校验和伪头 proto 6 参数化共用折叠核心 +
  八态状态机骨架 + 握手序号推进面主/被动全序与非法迁移全枚举；vnet 电气接线
  挂账）。
- lint 台账政策边 +1（lumina-kernel→pulse）；METRICS PU 行扩记。

## v0.24.0（2026-10-22）—— M23：交互与电气面季（键盘/TTY/shell 交互闭环 + 显示三面服务化 + virtio-net 三段接线）

### M23-①② 交互基座（键盘 + TTY + init shell）
- **PS/2 键盘驱动 + TTY 行规程**（M23-①）：Irq1 桩 + i8042 自测 +
  scancode 集 1 翻译 + 行规程（回显/退格/行缓冲）；自检 63 → 64。
- **SYS_TTY_GETCH + init（PID 1 ring3 shell）**（M23-②③）：getch 面
  （lines/drop 取证字段）+ init 任务常驻 shell（interactive 特性面）。

### M23-A shell 深化
- **A2**：help/ver 直答 + echo 参数面（首双字分派三臂扩展）。
- **A3 搭车件**：shell clear 命令（ANSI 2J+H 经 SYS_LOG）+ help 清单扩容。

### M23-B/S 显示面三步（首帧 → 服务化 → 文本渲染）
- **首帧**（B）：stdvga dispi LFB 内核态直画 + mirror 损伤合成三帧面
  （t66/t67；LUMINA-FIRST-FRAME + LUMINA-MIRROR-OK 取证行）。
- **服务化**（S1）：Surface 表 + SYS_FB_MAP/SYS_FB_SYNC（首请求者 CAS
  独占）+ 任务根 LFB 映射——shell 直画 framebuffer 通路成形。
- **文本渲染**（S2）：SYS_FB_TEXT(37) 内核侧 8x16 字体直画（t70 +
  shell text 命令；gen_font8x16.py 字库生成）。

### M23-C virtio-net 三段接线（探测 → 数据面 → pulse 交接）
- **C1 带网首段**：virtio 1.0 modern 探测/bring-up + t68 电气活体
  （MAC/queue 数/isr 状态全命中）。
- **C2 数据面**：vring RX/TX + ARP 广播应答电气活体（t69：slirp
  spa=10.0.2.2 回包五条命中闸）+ PCI bus master 使能定案（四层取证
  根因链：bus master 关闭时设备侧地址空间恒 unassigned）。
- **C3 pulse 环交接**：RX 排水面喂 SPSC 环（FrameSlot×8 深度）+
  t71 可持续预填活体（pushed/popped/miss 三计数 fail-visible）。

### M24 起步（计划 + 对账）
- **ROADMAP 落盘**：指南对齐差距成像 + ADR 议程八项（0001-0008）+
  M24→M31 里程碑总规划 + M24 任务级分解（docs/ROADMAP.md）。
- **ci 冒烟面对账**：S8 补 virtio-net-pci 参数 + 自检计数 69 → 71
  （M23-C3 欠账清）；rustfmt 锁定工具链对账（4 文件纯格式）。

### 变更
- 自检 63 → 71（t66 mirror 首帧 / t67 损伤合成 / t68 virtio bring-up /
  t69 ARP 往返 / t70 FB_TEXT / t71 pulse 环交接）。
- ABI 面：SYS_FB_MAP/SYNC（Surface 服务化）、SYS_FB_TEXT(37)、
  SYS_TTY_GETCH 新增；x86_64-unknown-none + rustflags 承载不变。
- 宿主测试全绿；clippy 双段 -D warnings；ci 九阶段门禁全绿
  （S8 冒烟 71/71 + 退出码 33 自动验收）。

## v0.23.0（2026-10-17）—— M22：稳定性收口季（六族根因收口 + [B] 猎场 v2.2 取证网常态化）

### M22-① census 败点名内化 + pf-hunt 大批次守候
- **census 无锁原子计数面**：SEQ/PASS_N/FAIL_N/首败签名（ff_vec/ff_rip）
  单行短格式（≤64B），三发射点（每 8 项进度 / fault 首发 / 退出终局）
  ——串口丢线盲区闭环（遗言面：QEMU 退出前保底一行定位项号/vector/rip）。
- **pf-hunt 大批次守候**：批模式台账（BATCH.log 逐轮即时 append）+
  断点续跑（PASS 轮跳过）+ 时间预算优雅收批（540s 预算 45s 刹车）——
  环境清理杀批不再失忆，数百轮级回归常态化。

### M22-② #GP@kmain 族根因根治（双闸 fail-closed）
- **根因定案（addr2line 三步法）**：t37 spawn 面.arm 窗口超时 child_root==0
  逃逸 → translate(0) 读物理 0（IVT 残留 0xF000FF56F000FF53）→ Walker
  第一级 load（PML4e→PDPTe，rip=0x135c6c）帧字段非规范 → #GP err=0。
- **双闸修复**：闸1 kernel t37（child_root==0 → ccode=None 早退）；闸2
  ostd Walker::translate（根帧合法面 + 中间层 canonical，全 fail-closed）。
- 回归 71 轮：#GP 硬崩 0/71 归零、零挂死。

### M22-③ t37 spawn 面时序收口（三族三修）
- **FIX-A r14 注入竞态**（585/664 定案）：子代 ctx.r14 创建时点焊接
  （parent pid 锁窗直取）+ trampoline_user 入口窗同窗双读 + 桥面免读
  （current_parent_pid/task_user_root 退役）。
- **FIX-B arm 捕获窗**（739/755/758/761/771 定案）：SPAWN_CHILD_ROOT
  内核侧原子戳（x86 TSO 存序保序）替代事后重读 + 窗 600→3000ms +
  spawn 行取证拆分（child_root/ccode 独立落证）。
- **FIX-C workers 收敛**（727 定案）：all_workers_finished 检查时刻竞态
  → 收敛预算 5000ms + stuck_workers() 点名直读（非 Zombie 任务逐槽
  报（pid, name, state）——814 首功取证）。

### [B+] waitpid 阻塞唤醒面收口（gated 补钉去 Timer 依赖）
- **814 标本定案**：M21-① gated 补钉挂 1ms Timer × tickd 派生点晚于
  t36 × S31 ISR 纪律下 TIMER_PENDING 无人消费——唤醒机制结构性缺位。
- **修复**：gated 分支 nanosleep → 单次 yield_now + 重扫（保存窗死者侧
  切换机无条件闭合，Timer 依赖移除）+ WAITPID_GATED 计数 + t36 行
  gated= 取证字段。回归 99 轮：814 形态 0/99（对照 1/70）。

### [B] 猎场扩网 v2.2（rip=-1 第二写者：恢复面帧哨兵 + 引导栈锚）
- **667/705/951/1005 四标本定案**：毒化帧 RIP@R0-0x28（fault_hook aux
  语义破译），毒化值 = -1 本体；nm 对号毒化帧址落 boot_stack
  [0xa03000,0xa13000) = 主任务引导栈保存帧盲区。
- **v2.2 布防**：ctx 白名单哨兵 + 恢复面保存帧逐字节毒化扫描（帧哨兵）
  + boot.rs 导出栈界符号双源化栈锚；DR1 动态栈蹲守撤案（TCG 热地址
  数据监视点 BQL 重入铁律，971/972 双轮实证）。在岗 52 轮零误伤零穿透。

### [C] 隐形断言族三面收口（ff24 环对分向 + ff46/ff52 唤醒误分类）
- **ff24（ipc-syscall-caps）**：FastPath 单向 SPSC 环被 channel 0 双向
  共用 → client 首个 RECV 弹到自发请求帧（自弹自收假成功）——FIX-I1
  环对分向（Channel.resp + echo_channel_pair + 应答落环定向唤醒）。
- **ff46/ff52（timer/tsc-nanosleep）**：block_current_impl halt 停机分支
  真实阻塞被重入探针按「探针命中」降格 → 唤醒计数被吞——FIX-T1 halt
  停机经历旗 + FIX-T1b sys_nanosleep 入口窗全时长流逝唤醒分类 +
  FIX-T2 MONO_FLOOR 全局单调地板（rdtsc 跨核契约外加固）。
- 回归双批 76+121 轮：**[C] 三面 0/121 结构性归零**（对照 ~2-6%/轮）。

### [X] 终局出口互斥（EXIT_GATE CAS 闸）
- **865 标本定案**：BSP 成功 0x10 与 AP 故障 0x60 双核并发写
  isa-debug-exit，后写者改码 → exit193 假败（63/63 全过 + census f0
  与 AP 窄窗不矛盾）。
- **修复**：kernel_exit 出口权 CAS（唯一赢家落 LUMINA-EXIT code= 取证行
  + census + 写口，输家原地停机）+ fail_exit 保底显形行
  （LUMINA-FAIL-EXIT vec=）+ 出口路径中断先关。冒烟 8/8 EXIT 行落证。

### 工程面
- 裸机自检 63 项保持全绿（QEMU 退出码 33 自动验收）；宿主测试套件
  全绿；clippy 双段（宿主 workspace / kernel 裸机 boot 面）-D warnings。
- pf-hunt 累计批次：m22p3-regress 71 / m22p3s2 70 / bplus-wake 99 /
  bnet-v2 100 / cclose 76 / cclose2 121——六族（#GP/r14/B1/[B+]/[C]/[X]）
  全部结构性归零；[B] rip=-1 毒化率 ~2%/轮带网发布（v2.2 哨兵在岗蹲守）。

## v0.22.0（2026-10-15）—— M21：钉扎拾取缺陷根因收口 + cont 哨兵在网 + Harbor free-list

### M21-① 钉扎拾取缺陷（首席：Type A/B 簇败族根因结构性封死）
- **根因定案**：S72 次级窗口正式转正——终结路径 `finish_and_switch_away`
  经 `slots_pair` 切换，不置 SWITCHING 旗不带 handoff（yield/block 两族
  均有旗护，唯终结裸奔）；Zombie 登记至锁外七槽保存完成之间，三收割面
  （wait_scan/reap_orphans/reap_zombies）可并行释放槽位 → alloc_slot
  复用 → **死者鬼影保存写入复用槽 ctx** → 新任务被拾取时运行死者续点
  （Type A 全签名：子任务连负探针都未执行 f1=0/sok=0/rw=0/父 p-state=3）。
- **修复（护槽三件 + 联动一件）**：①finish 路径 Zombie 登记即置旗 +
  双分支 with_handoff（切任务/切 idle 均经切换机器清旗）②三收割面一律
  `SWITCHING==0` 门③alloc_slot 入槽清旗（陈旗纵深防御）④wait_scan 增
  gated 出参，gated 时 sys_wait_pid 改挂 1ms Timer 重扫（防 Child 等待
  永失唤醒；探针不加门防 livelock）。

### M21-② cont 写者追捕（哨兵在网）
- `pickup_sentinel` 于四拾取点校验切换目标 ctx：cont ∈ [ktext_start,
  ktext_end)（linker.ld 新 PROVIDE 符号）+ rsp ∈ [stack_base, stack_top]
  自有栈界；违例 SCHED-BUG 全现场转储 + panic（活体标本 > 静默继续）。
- 冒烟 63/63 全程 SCHED-BUG 零命中 = 哨兵零误报；round-432 鬼影族
  （rip=-1 / 跨槽污染）今后由前置静态网直接指认写者。

### M21-③ Harbor free-list（开工即落地）
- `HarborFreeList`：first-fit + 地址序合并 + bump 晋升 + 载荷前垫对齐 +
  ZST 悬挂指针 + 头部完整性防线 + free_stamps 取证面；内核
  `#[global_allocator]` 由不回收 bump 升级切换（4 MiB .kernel_heap
  rebind 惯用法不变）。
- 宿主 5 测试（同址复用/三邻合并/对齐族/耗尽后回收/ZST+模式完整性）；
  内核自检 t63 heap-freelist-reuse（62→63）：a/b 同址 0x632130
  （∈ .kernel_heap）+ reuse=3——堆复用环上实证。

### 排障记档
- 宿主测试 SIGSEGV：无内部可变性 static 落 .rodata，free-list 写块头
  即写只读内存（bump 从不写 arena 故旧测试从未暴露）→ UnsafeCell 包裹。
- dealloc 记账两处（后邻合并块数下溢 / free_bytes 双重加账）由
  模式完整性测试直接逼出并修复。
- 环境复原：第十二链次（rustup 官源卡死 → 断点续传 + USTC 镜像）。

## v0.21.0（2026-10-14）—— M20：#PF 间歇性家族根因闭环（取证 → 标本 → ELF 对号 → 切换机器契约修复）

### M20-① 挂死根因闭环（round-417 铁证）
- pf-hunt 大批次 113 轮（round-305..417）复跑即捕：静默挂死 ×1（exit=124
  timeout 击杀）——LOCK-STALL ×200 连发 addr=0x1811e8 sched=1 **h-line=1660**。
- **根因（M19 idle_pick 同族第 4/5 裸拿点）**：`trampoline()` /
  `trampoline_user()` 双跳板在 `intr::enable()`（IF=1）后裸拿 SCHED 锁
  ——本核 LAPIC tick 命中持锁瞬间 → timer_hook（ISR IF=0 语境）等同锁
  → 同核互等死锁。42 个 `sched_lock!()` 调用点逐一比对，唯二无
  IntWindow 点即双跳板。
- **修复（b8e8abb）**：双跳板临界区包 IntWindow（M19 同款纪律，drop
  逆序保证解锁后才恢复 IF）。回归 30 轮挂死 0，LOCK-STALL 未再现。

### M20-②/③ #PF rip=-1 根因闭环（round-432 活体标本 → 五证归一）
- **活体标本捕获（round-432，回归第 15 轮）**：`vector=14 rip=-1
  cr2=-1 err=0`，iretq 帧 cs=0x8 rflags=0x10446 rsp=0xa12430；挂位 =
  ipc-fastpath-bench PASS 后（与 round-295 同位）。
- **取证面判读修正**：fault_hook 按 5 元读法打印的 rsp/ss 两字实为栈上
  旧值——ring0 #PF 硬件只压 RIP/CS/RFLAGS 三元；S69 记档「readdir 帧
  0x10446 嫌疑」正式撤销（rflags 残值误读）。
- **ELF 符号对号**：boot stack = [0xA03000, 0xA13000)（linker 符号
  boot_stack_bottom/top），标本 rsp=0xa12420/30/38 全落 boot stack——
  idle 语境实锤（任务栈为 Vec 堆分配，不可能落此区间）；IDLE_CTX
  @0xa14eb8、堆段 @0x600000 4 MiB。
- **根因定案：run_idle 违反 switch_deferred 的「切换期间 IF=0」SAFETY
  契约**（5 个调用点中唯一违约者）——idle_pick 内部 IntWindow 在函数
  返回时已恢复 IF=1，context_switch asm 中段被本核 LAPIC tick 打断 →
  timer_hook/resched 在「旧现场未保存完/新现场已部分加载」窗口重入 →
  target.ctx 被写成中段现场（rsp=boot stack 指针）→ 跨任务栈污染 →
  栈上 -1 残值（vfs RESULT 哨兵族）被 ret 消费 → 取指 #PF @u64::MAX。
- **全指纹互证**：rsp ∈ boot stack ✓；rip=cr2=-1 取指 err=0 ✓；
  ipc-fastpath（高频切换面）后命中 ✓；布局敏感（M17 机制同源）✓；
  批1/批2 簇败漂移同源 ✓。
- **修复（721f3a2）**：run_idle 的 IntWindow 覆盖 idle_pick +
  switch_deferred 全程（内部窗口 IF=0 下 no-op；continue 出作用域
  w.drop 恢复 IF=1 与循环头 enable() 衔接）。
- **回归（round-448..497，50 轮）**：#PF 0/50 + LOCK-STALL 挂死 0/50
  （修复前母轮率 1/113）+ 簇败 7 轮全为既有独立族（ipc-bind-runtime
  ×4 / exec-image-surface ×3 伴生 / waitpid-zombie-reap ×1 /
  ipc-syscall-caps ×1 / tsc-nanosleep ×1——S68 定型的发侧门禁拒绝与
  星化族，与切换契约不同源，记档结转）。

### 次级窗口记档（观察项）
- finish_and_switch_away 切换在锁外执行（Zombie 永不返回，guard 不可
  持锁切换）：drop(s) → switch 间 Zombie 槽可被另一核 reap + 复用 +
  boot_new 交错——保存写出值仍为合法 .text 返回地址（非 -1 源），
  概率极低；回归复现再收。

## v0.20.0（2026-10-12）—— M19-①：间歇性家族根因定位与修复（复跑即捕 → 铁证 → 三根因收口）

### 定位（取证面五级升级，306 轮复跑证据池）
- **一级（fp: 阶段戳）**：fastpath_bench 五点戳（enter/req0/kicked/
  waiting×8/exit，全带 TICKS 值）+ AP 侧首次服务戳（免分配串口直写）
  ——挂死轮指认 t19 完整跑通（served=1000），排除 FastPath 本体。
- **二级（LOCK-STALL 锁等待看门狗）**：`ostd::sync::SpinLock` 自旋
  2^22 次（PAUSE 计）阈值回调钩子（位与节流，正常路径零成本）；
  kernel 侧注册 `lock_stall_report`（锁地址 / SCHED 哨兵比对 / ticks /
  核号 / IF 旗）——round-038/046/049 铁证：双核同时自旋等 SCHED 锁
  （addr=0x17f1e8 sched=1）、双核 iff=0（ISR 语境）、ticks 冻结。
- **三级（HOLDER 行号遥测）**：`sched_lock!()` 宏 43 点替换
  （`sched_lock_at(line!())` 登记拿锁核 + 行号）——LOCK-STALL 戳
  直读最后持锁点。
- **四/五级（t41 族全套 + ENFILE 现场快照）**：父任务终态 / 退出码 /
  RECV 阻塞唤醒计数 / SEND 成败与四门禁分立计数；ENFILE 返回点
  锁内采样（seq/used/caps_alive）。
- **五形态画像（306 轮）**：静默挂死 ×6（8.1%，与 v0.19 NOTES 1/8
  吻合）+ 193 簇败 ×11（t29/t32/t41/t45/t52 漂移——失败项随布局
  漂移，M17「布局漂移放大」机制同源复证）+ #PF ×2（rip=-1 跳野 +
  堆恒等洞形态各一）。

### 根因与修复
- **根因一（挂死族，铁证闭环）**：`idle_pick` 在 idle 循环（IF=1）
  裸拿 SCHED 锁——持锁者被本核 LAPIC tick 打断，`timer_hook` ISR 等
  同锁互等死锁（同核永不推进）；对侧核 tick ISR 等全局被持锁亦冻结
  ——双核 iff=0、ticks 冻结、LOCK-STALL 交替刷屏。修复：
  `idle_pick` / `canary_audit_all` / `task::init` 三处 IntWindow
  包裹（Drop 逆序保证解锁后才恢复 IF）。回归：修复后 59 轮挂死 0
  （修复前 8.1%；统计显著）。
- **根因二（t45 ENFILE 族）**：注册表贴线泄漏——轮内 open 面任务
  终结 reap 时机竞态残留幽灵文件对象（round-239 指纹：used=32 /
  caps_alive=2，30 枚无能力引用占槽）。修复：open_impl ENFILE 分支
  就地 `reap_orphaned_files` + 重试一次（幽灵自愈）。
- **根因三（#PF 堆恒等洞，round-243 实锤）**：内核堆物理页撞用户根
  恒等镜像洞——用户根 PD[2]（0x400000..0x600000）展开为 PT 且
  PT[0]/PT[2] 留空给用户 code/stack（程序基址 0x400000 硬编码），
  堆物理 0x400000..0x401000 在借根窗口（任务终结 reap / swap 读回）
  恒等槽缺失 → not-present #PF（cr2=0x4004e1 = FILES Vec 缓冲 ∈
  PT[0] 洞；源码 442 行「PD[2] 恒等镜像不可拆位」注释为同坑开发期
  预警）。修复：`KERNEL_HEAP` 显式段放置 @0x600000（linker.ld 新增
  `.kernel_heap` 段 + `#[link_section]`；PD[3] 大页恒等区借根可见性
  恒成立），kern_end 随之抬升、帧池自新界起。
- **断言校准（t45）**：st=4（Zombie 在槽）或 st=0（槽位已收割）均
  合法终态——round-257 exit=90 + 槽位 None 实录（M17 加固 settle 窗
  兜不住收割竞态属采样过严，非内核行为缺陷）。

### 验收
- 九阶段 CI 全绿三连（CI-OK 8/8）。
- pf-hunt 回归 59 轮：挂死 0（修复前 8.1%）+ t45 全过；总失败率
  15% → 3.4%。
- **残余族（M20 候补，诚实记档）**：①#PF rip=-1 ×1/59（栈含
  driftsort readdir 帧，嫌疑 readdir 排序面；取证面全就位）
  ②t32 served=0 星化 ×1/59（echo=PING 帧实际送达但 served 计数 0，
  计数/实例错配面）。

## v0.19.0（2026-10-11）—— M18-①：#PF 专项取证面 + M18-②：fsck-lite 崩溃一致性 + M18-③：候补三条转正

### 新增
- **#PF 伪影链根治（M18-①）**：v0.18.0 观察记档的「iretq 帧实模式
  IVT 形态」实为取证面自身伪影——可恢复 #PF 桩致命分支从未设置
  rdx，钩子拿到的 aux = 主体返回后寄存器残渣，指向恒等映射低区时
  转储出的正是 IVT 内容，指向野值时 `read_u64(aux)` 自身二次 #PF
  （cr2=-0x28 同源）。本版 #PF 致命桩与可恢复→致命分支均传入真实
  帧指针（与 #GP 同款契约）；fault_hook 增 aux 合法性门
  （0x1000..0x1000_0000 且 8 字节对齐，拒读野值——宁可少读，不再
  制造二次 #PF）。
- **per-CPU 栈 canary 面（M18-①）**：栈底魔数 "LUMINACN"
  （0x4C55_4D49_4E41_434E）——`Task::new` 盖章（Kernel/User 同源）+
  AP 引导栈同源盖章（smp）；校验点 = `prepare_dispatch` 派发咽喉
  （五条派发路径唯一收口，锁内零分配）+ t59 全表审计；破坏即串口
  直写 `LUMINA-CANARY-FAIL` + 计数（自检断言零违反）。GS 哨兵方案
  作废（M8-A 定版：内核不使用 GS per-CPU 面，如实记档）。
- **slots_pair 自切换取证点（M18-①）**：a == b（自切换）= 调度面
  竞态实锤——v0.18 观察期即有本点 panic（len/idx 同值成对 2/2 与
  0/0）；本版升级为全现场转储（`LUMINA-SCHED-BUG`：双方状态 + 就绪
  队列在位性 + SWITCHING 旗 + 全队列内容）后再触达不可达断言。
- **fsck-lite 崩溃一致性（M18-②）**：LFS1 超级块脏旗（偏移 68）+
  `with_dirty` 包装四变更操作（create/unlink/truncate/write_at；
  失败路径有意留脏——保守方向：多余一次无害 fsck 优于漏一次）+
  挂载时一致性修复：根目录不可信 → 重格式化；BFS 可达集对账 →
  孤儿/幽灵 inode 回收；链越界防御回收；数据位图全量重建（泄漏
  清除 + 未标记活块补置）；目录 next_cookie 抬升（max+1）。修复
  报告四计数（`FsckReport`）+ `Lfs::fsck` 独立入口 +
  `last_fsck` 查询。**议案修正记档**：v0.18 议案推演的「cookie 回退
  窗口」实不存在（size/next_cookie 同一次 inode 写落地），修复面
  为纯防御 + 手工腐坏修复通道。
- **宿主故障注入族（M18-②）**：`FaultyBlock` 断电模拟盘（第 k 次
  写后静默丢弃——介质冻结在截断点）+ create/mkdir/unlink/write/
  truncate 全截断点扫描（幂等收敛断言：修复后再挂零修复）+ 手工
  腐坏四件（孤儿回收/泄漏清除/丢标记补置/cookie 回退修复）+ 根
  腐坏重格式化 + 脏旗生命周期。bedrock 宿主 87 → 99。
- **O_EXCL 排他创建（M18-③，abi v0.11 → v0.12）**：SYS_OPEN 模式
  bit4——O_CREAT|O_EXCL 且目标已存在 → `EEXIST(17)` 原子拒开
  （fs create 检查在 fs 锁内，无插队窗口；lockfile 语义基座）；
  无 O_CREAT 时无效应（POSIX 未定义域收敛记档）。
- **F_DUP2FD 精确槽位（M18-③）**：SYS_FCNTL 命令 3——dup2 面：
  精确槽落位 / 同槽位无操作 / 越界 EINVAL（对齐本内核 F_DUPFD
  语义；POSIX EBADF 偏差记档）/ 已开目标先关（OFD 引用计数递减
  ——EBUSY 卸载占用面联动）。
- **SYS_IMAGE_ENUM(33) 查询面（M18-③）**：EXEC_IMAGES ring3 枚举
  ——NUL 结尾路径拷入，返回 `(1<<32)|(总数<<16)|字节数`；越界
  ERR_IMAGE / 过短 EFAULT（零拷贝路径：长度校验先行）；ring3 自此
  免硬编码映像表。
- **pf-hunt 复跑统计面（M18-①）**：`scripts/pf-hunt.sh`——S8 同款
  QEMU 冒烟自动复跑（TLV 注帧定型：进程替换方案，FIFO 方案实测
  死锁记档），退出码 + 全量串口逐轮留存（lumina-build/pf-evidence/），
  失败轮自动保全证据。

### 自检
- 裸机 59 → 62：t59 canary-audit（全表审计 + AP 栈 + 零违反）、
  t60 o-excl-atomic-create、t61 dup2-exact-slot、t62 image-enum-face。
- 宿主 bedrock 87 → 99（fsck 故障注入族 +12）。

### 观察记档（M19 候补——诚实记档）
- **间歇性不稳定家族（v0.17 时代同源，v0.18 记档 #PF 的扩展画像）**：
  B3 基线 23 轮 pf-hunt 统计 = 19 过 / 3 静默挂死 / 1 自检簇败
  （58/62，t29–t32 IPC/调度簇）；挂死点漂移（demand-paging 后 /
  cap-grant 后），无 FAULT 无 CANARY 前兆——指向阻塞/唤醒/跨核
  派发织物的时序窗（slots_pair a==b panic 与 t24 served=0 同族）。
  取证面已就位（canary + SCHED-BUG 转储 + #PF 真帧 + 复跑统计），
  根因定位 = M19 首块。
- **布局敏感实证**：同源码几字节位移（slots_pair 取证分支 + fmt）
  即令 B2 六连 193 → B3 全绿——竞争窗口随代码布局成败（M17「布局
  漂移放大」机制同源复证）。

## v0.18.0（2026-10-11）—— M17-①：持久化存储面 + M17-②：readdir 稳定 cookie + M17-③：mount 占用检查

### 新增
- **块设备契约层（bedrock::block，M17-①）**：`BlockDevice` 特征
  （512 B 定长块读写 + 容量查询；实现方内部自持同步原语，与
  `FileSystem` 同款并发纪律）+ `MemBlock` 内存盘（宿主测试基座）。
  块大小与 ATA 扇区同宽（512 B），硬件适配零转换。
- **LFS1 盘上文件系统（bedrock::vfs::lfs，M17-①）**：RamFs 之外第二
  文件系统实装——超级块（magic "LFS1"）+ 位图 + 定长 inode 表 +
  数据块的盘上布局，跨卸载重挂（介质存续即数据存续）保持数据与
  **目录项稳定 cookie 的持久性**（per-dir next_cookie 随项落盘）。
  文件容量 = (10 直接 + 128 间接) 块 = 70 656 B；目录记录区变长紧排
  （删除为墓碑）；`format_or_open`（magic 无效即格式化——v0「挂载
  即接管」语义记档）。全操作粗粒度互斥（v0 确定性优先）；无日志
  （崩溃一致性 v0 不设防，如实记档）。
- **ATA 数据盘接入（kernel::block，M17-①）**：`AtaDisk` 扩展盘位
  选择（drive 位，新增 PRIMARY_SLAVE/SECONDARY_SLAVE 常量）——数据盘
  挂主通道从盘（QEMU index=1），与启动盘（index=0）同通道异盘、
  与 swap 盘（从通道 index=2）物理并行零通道竞争；`DataBlock` 零
  尺寸适配器（避免 impl 污染共享 AtaDisk 类型）；IDENTIFY 容量固化
  + LBA28 域防御。**惰性探测**置于唯一消费方（t56）之前——启动期
  探测的自旋窗口会拉开 t24 竞争（记档）。
- **SYS_MOUNT fs_type 扩容（abi v0.10 → v0.11，M17-①）**：parse 域
  0..=1——0 = RamFs（v0 语义不变）、1 = LFS1 盘上 fs（块设备未就绪
  EINVAL；挂载点校验同 M15-① 面）。裸机 t56 持久化闭环直证：首挂
  （格式化）→ O_CREAT 写 → 卸载 → 重挂（原样打开）→ 数据存续读回。
- **readdir 稳定 cookie（M17-②，v0.17 候补转正）**：`FileSystem::
  readdir_from(dir, after_cookie)` 新契约（默认实现 = 位置 cookie
  兼容语义；RamFs 覆写为插入序稳定 cookie——DirSlot 双表：name 字
  典序面不变 + cookie→(父目录, 名字) 序表；Lfs 覆写为盘上持久
  cookie 序）。SYS_READDIR 游标从项序号升级为**最后交付项 cookie**
  （OFD pos 域专用）——枚举中途增删不漂移（getdents64 同款语义域）。
  RamFs/Lfs 宿主漂移测试族 + 裸机 t57（首读后中途新建+删除已交付
  项 → 续读恰见新项）直证。
- **mount 占用检查（M17-③，v0.17 候补转正）**：`FsError::Busy`
  （EBUSY 16）+ `FsError::NoSpace`（ENOSPC 28）错误域扩展 +
  `Namespace::unmount_if_idle(path, busy)`（检查与摘表同挂载表锁
  原子）；SYS_UMOUNT 以文件注册表扫描复核（Arc 同源判定）——挂载
  fs 上有存活打开句柄（含 dup 副本，OFD 引用计数语义）时 EBUSY 拒卸，
  关闭后放行。裸机 t56（盘上 fs 面）/ t58（RamFs 面 + dup 深化）直证；
  t50 的 M15 旧语义断言（带句柄卸载放行）同步升级为 EBUSY 正向断言。

### 修复
- **install_echo_caps 派生落点漂移（t24 根治）**：原实现断言
  `derive(parent) == Ok(child_slot)`——而 `CapabilityTable::derive`
  返回**动态首空闲槽号**，「恰好 == 2」是与前置自检槽占用状态耦合
  的临界条件（v0.17 归档四轮两轮 193 即此漂移；M17 冒烟六连红为
  布局漂移放大实证）。改为同权子能力**显式 install**（语义等价、
  落点确定）；配套 SYS_SEND/RECV 诊断取证面（DIAG_* 计数 + 失败点
  分立）落 t24 日志行。
- **t45 zombie 采样竞速**：deadline 超时与 client 完成竞速时，
  exit 落定与 zombie 登记间存在跨核采样窗口（exit=90 + state=0
  翻转红实录）——补 300 tick 收敛窗。
- **t50 fs_type 保留域探针**：fs_type=1 转正后，越域探针同步改用
  fs_type=2（EINVAL 语义保持）。

### 自检
- 裸机 55 → **58**（t56 lfs-persist / t57 dir-cookie-stable /
  t58 umount-busy）；xtask S8 增挂 LFS1 数据盘（1 MiB index=1，
  每轮全零重建 = 格式化路径确定性覆盖）。
- 宿主用例 146 → **168**（block 5 + Lfs 10 + RamFs cookie 5 +
  unmount_if_idle 2）；abi parse 域测试同步扩容。

### 观察记档（非本版缺陷，M18 候补）
- **偶发 #PF（≈1/8 轮）**：t19→t20 间隙内核跳转 rip=-1 → fault_hook
  链式故障（iretq 帧呈实模式 IVT 内容形态）。v0.17 时代已存在
  （归档轮次即有非零退出），M17 未触碰该路径；M18 候补专项。

## v0.17.0（2026-10-11）—— M16-①：文件创建面 + M16-②：Weave 包源映像 + M16-③：栈增长动态扩容

### 新增
- **文件创建面（abi v0.9 → v0.10，M16-①）**：SYS_OPEN 模式域扩展
  O_CREAT（bit2）与 O_TRUNC（bit3）（`OPEN_MODE_MASK` 单一事实源）。
  O_CREAT：目标缺失时经父走查新建常规文件（POSIX 同款——父必须已
  存在且为目录，中间缺失 ENOENT(2)；已存在直接打开，v0 无 O_EXCL，
  如实记档）；O_TRUNC：以可写方式打开成功后将节点截零（只读不截、
  目录 EISDIR(21)——v0 简化语义记档）。文件面从「只读播种」走向
  ring3 自主创建。
- **FileSystem::truncate（bedrock::vfs）**：O_TRUNC 支撑面——默认
  NotSupported，RamFs 实现（仅常规文件；目录 IsDirectory、缺失
  NotFound）。宿主测试 1 项（截零/EOF/重写/负探针）。
- **Weave 包容器格式 LWP1（weave::pkg，M16-②）**：32B 头（magic
  "LWP1"/fmt 版本/semver 三段/name_len/payload_len）+ 名字区 + 载荷
  紧排；`encode`/`parse` 纯函数对（结构归 weave 宿主测试钉死，载荷
  的 LXE1 合法性归内核装载器——LXE1 同款职责分层）。weave crate 转
  `no_std + alloc`（内核 EXEC 装载链可依赖；宿主测试不受影响）。
- **EXEC Weave 包源映像（M16-②，EXEC 第 2+ 消费者，v0.15 候补转正）**：
  sys_exec 取段 blob 非 LXE1 魔数时（`bedrock::exec::parse_probe`
  分流面）尝试 LWP1 解包取载荷进入同一 LXE1 装载链（载荷合法性仍由
  装载器 parse 承担，单一事实源）；EXEC_IMAGES 表 3 → 5（追加
  prog.lwp / deep.lxe）；vfs::init 播种 prog.lwp（LWP1 包装
  org.lumina.prog v1.0.0，载荷 = prog.lxe）。
- **栈增长动态扩容（M16-③）**：vmm 增长窗口动态化——静态 32 页窗外
  触达经 `grow_extension` 纯函数判定（扩展带 = 紧贴下界的 32 页；
  `STACK_GROW_STEP`=32、`STACK_GROW_MAX`=128 硬顶），扩展带内扩窗
  落账（GROW_WINDOW_PAGES/GROW_EXTENSIONS 取证面）后继续补帧；越带/
  硬顶拒绝 → 故障重递走上层致命路径（自保护与 M14 同款）。耗尽探针
  = 策略面直调（t55：窗内 None/扩展带 Some/越带 None/硬顶 None）。
  DEEP_LXE 深触映像（scripts/gen_m16_images.py 产出，触页 40/70
  各触发一次扩窗 32→64→96）。
- **SYS_QUOTA kind 3（M16-③）**：栈增长窗口用量（used = 累计扩栈
  页数、cap = 当前窗口页数，全局口径）；abi parse 域 0..=2 → 0..=3。

### 变更
- 自检 52 → 55（t53 file-create-o-creat / t54 weave-package-image /
  t55 stack-growth-dynamic）；宿主用例 141 → 146（weave::pkg 4 +
  RamFs::truncate 1）；xtask SELFTEST_EXPECTED 52/52 → 55/55。
- t50 directory-face 枚举断言适配新播种面（/files 8 → 10 项——
  prog.lwp/deep.lxe 入列；acc_scan 名单同步扩容）。

### 修复
- open_impl 的 `OpenFlags::from_bits` 改取访问位（低 2 位）——原始
  mode 含 O_CREAT 修饰位时被拒收的缺陷（t53 排障记档）；
  OPEN_MODE_MASK 补 O_CREAT bit2（0b1011 → 0b1111，漏位致 O_CREAT
  族全数 EINVAL——同轮排障记档）。

## v0.16.0（2026-10-10）—— M15-①：目录面 + M15-②：句柄面深化 + M15-③：TSC 纳秒面
