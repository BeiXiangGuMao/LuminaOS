# 真机窗口实测开工模板（M48-笔66 v1.0 → M60-笔122 v1.1 补 R1′/R4 → M61 v1.2 补 GUI/USB/磁盘/网络真车道执行单——本环境模板先行，数值留真机填）

- 版本：v1.2（M48 v1.0 → M60-笔122 v1.1 补 R1′/R4 → M61 开工批 v1.2 补 R5 GUI 布局政策 + R6 USB HID mouse 真件 + R7 AHCI 双盘并行 + R8 网络大载荷/重传面执行单——数值仍零虚构，实测值由真机会话回填）｜性质：**执行模板**——本环境零虚构，实测值由真机会话回填
- 承接：M47-收尾笔62 翻账（真机三项挂账远线维持）→ M48 正式开工

## 三实测执行单（真机会话逐项回填）

| 项 | 协议 | 判据 | 实测（真机填） | 状态 |
| --- | --- | --- | --- | --- |
| R1 窗口 bit24=1 实测回填 | t146 ReconWindow 二态判定核四段打点（MSR 0x6E0 路由复证随行） | bit24=1 逐位判读 + RECON_SEGMENTS 四段全谱装载计划 | 【真机填：bit24=____ 四段=____】 | 【真机填：PASS/FAIL】 |
| R2 DPMS 背光实测 | SYS_DPMS 四态（ON/STANDBY/SUSPEND/OFF）+ SR01 t94 口径 | 四态逐一切换 + 背光亮度读回 | 【真机填：四态=____ 亮度=____】 | 【真机填：PASS/FAIL】 |
| R3 24h/72h 1080p@60 长稳 | scripts/longrun-run.sh（t73 粘滞窗 + 磁盘余量核对单随行） | 零 #PF 死亡 + 帧率稳定 ±1 帧 | 【真机填：24h=____ 72h=____ 帧漂=____】 | 【真机填：PASS/FAIL】 |
| R1′ 真机 PCI level+low 口径复评（M52-PCIQLR81 笔93 随行） | t170 RouteProfile 口径参数化车道（LevelLow bit15|bit13=0xa000 装载 → IMC 屏蔽解除窗 → ICR/IRQ 计数窗 → spur 计数 → 风暴判定 → EdgeHigh 复位回环） | level+low 真机电域零风暴〔PCI INTx 空闲线 deasserted 域——真机 vs QEMU 布尔电平模型差异点：QEMU 空闲线视作 asserted + EOI 重评估窗——真机预期电平触发官方语义〕；翻账/固化裁决随实测回填 | 【真机填：LevelLow 装载读回=____ IRQ 窗=____ spur=____ 风暴=____ 裁决=____】 | 【真机填：PASS/FAIL】 |
| R4 GPU ICD 实装（M52-HWVULK80 笔92 执行域） | t169 ICD 清单扫描车道（loader vkEnumerate 同构语义面——QEMU TCG 无 ICD Absent fail-visible 显形）+ HwQueue 族旗闸（COMPUTE\|GRAPHICS）+ Ready 放行 fence 单调 + Backend 软硬分流 | 真机 ICD 清单扫描非空 + 族旗闸过 + fence 单调 + 真机后端分流兑现（M52 QEMU Absent 域的真机收口） | 【真机填：ICD 清单=____ 族旗=____ fence=____ 分流=____】 | 【真机填：PASS/FAIL】 |
| R5 GUI 布局政策真车道（M61-LAYOUT 笔132 执行域） | t206 layout_plan Cascade/Tiled 金值 + apply_layout 真会话注入（宿主 layout_policy_chain 语义面——QEMU 金值域） | 真机真窗几何应用（真屏域 1080p/1440p 全谱 + 真件显示器时序对账——真机窗口排布活体） | 【真机填：屏域=____ 政策=____ 几何=____】 | 【真机填：PASS/FAIL】 |
| R6 USB HID mouse 真件车道（M61-USBMOUSE 笔130 执行域——真件前提：usb-mouse 拓扑挂载裁决随真机批；**M61 收尾批 笔134 沙箱拓扑裁决已过**——xtask S8 拓扑 usb-mouse 挂 xhci0 根口 2，真件在场零干扰实录〔USB 域全谱 T178-T193/T204 恒绿 + T179 recv=2 + T184 irq=1〕——真机侧数值仍零虚构留真机） | t204 morse::hid 语义核内核侧消费（gold/neg 矩阵——QEMU 合成报告域）+ EP1 4 B 管线参数域预埋 | 真件 usb-mouse EP1 4 B 报告真字节流（QMP input-send-event 注入 → 真件报告 → HidState 消费金值——t179 同谱 mouse 域） | 【真机填：报告=____ 消费=____ 金值=____】 | 【真机填：PASS/FAIL】 |
| R7 AHCI 双盘并行真车道（M61-AHCI2P 笔131 执行域） | t205 端口 1 独立 DMA 车道（IDENTIFY 金值 + LBA 5000 读写回环——QEMU 双盘金值域）+ 空口探针 NEG | 真机双盘并行域（真盘型号/扇区数/热区 LBA 扫描 + 端口并行 DMA 双命令在飞） | 【真机填：盘1=____ 盘2=____ 并行=____】 | 【真机填：PASS/FAIL】 |
| R8 网络大载荷/重传面真会话（M61-ECHOBIG/ECHORTX 笔128/129 执行域） | t202 大载荷承接（600 B 整段 + 分段交错——QEMU slirp 本地零损域）+ t203 RTO 重传臂（合成时刻确定性——QEMU 丢失域车道） | 真机真损域（真实丢包率注入 → 大载荷分段重传真击发 + RTO 真电拍——零合成时刻） | 【真机填：丢包=____ 重传=____ 载荷=____】 | 【真机填：PASS/FAIL】 |

## 回填纪律（零虚构）

1. 本环境模板/脚手架先行——执行面在环 ≠ 数据在环（M47-收尾翻账口径既录）
2. 真机会话逐项跑 `scripts/realhw_window_tri.sh` → 串口/串口日志取证 → 本表回填
3. 回填后本文件升版 v1.1（实测在环）+ METRICS MI-P01/P02/PR-P01/P02/CA-P02 五行随行注翻账
4. 任一项 FAIL → 该项挂账续滚（零虚报）——三项全 PASS → 真机三项挂账清账

## 脚手架

`scripts/realhw_window_tri.sh` —— 实测串行 harness（真机执行，QEMU 无关；v1.1 补 R1′ t170 车道段 + R4 ICD 执行单段；v1.2 补 R5-R8 执行单段——GUI/USB/磁盘/网络真车道随 M61 车道在环）：
R1 → R2 → R3 → R1′ → R4 → R5 → R6 → R7 → R8 逐项跑 + 串口日志取证 + 本表槽位回显。真机跑法：
`sh scripts/realhw_window_tri.sh 2>&1 | tee realhw-tri-$(date +%s).log`
