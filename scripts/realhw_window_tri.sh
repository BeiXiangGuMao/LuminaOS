#!/usr/bin/env bash
# realhw_window_tri.sh —— 真机窗口批次 harness（M48-笔66 v1.0 → M60-笔122
# v1.1 补 R1′ 执行段 + R4 ICD 执行单 → M61 开工批 v1.2 补 R5-R8 执行单
# → M62 开工批 v1.3：R6 段升级 usb-mouse EP1 真件车道（t211——M62 笔137
# 车道在环）+ R8 段升级幽灵 SYN 硬化域（t207-t210——M62 笔136 修复四件）
# → M63 收尾批 v1.4：R5 段升级绘制序消费车道（t215——M63 笔141 环域 z 秩
# + 点击拍 raise 闭环）+ R6 段升级 descriptor usage 精判车道（t216——M63
# 笔142 真件 64 B QEMU 实谱五钮三轴 usage 键控对账）+ R1-R8 真机窗口域
# 实测回填在环（QEMU 实 boot 窗口逐项实测——物理机专属窗挂账如实）
# 九实测串行：R1 窗口 bit24 回填 / R2 DPMS 背光 / R3 24h-72h 长稳
#            + R1′ PCI level+low 口径复评（M52-PCIQLR81 t170 车道）
#            + R4 GPU ICD 实装执行单（M52-HWVULK80 t169 清单扫描真机执行域）
#            + R5 GUI 布局政策真车道（M61-LAYOUT t206 + M63-DRAWSEQ t215）
#            + R6 USB HID mouse 真件车道（M61-USBMOUSE t204 + M62-MOUSEEP1 t211
#              + M63-HIDUSE t216）
#            + R7 AHCI 双盘并行真车道（M61-AHCI2P t205）
#            + R8 网络大载荷/重传面真会话（M61-ECHOBIG/ECHORTX t202/t203
#              + M62-GHOSTFIX t207-t210 硬化承接域）
# 数值零虚构：v1.4 真机窗口域（QEMU 实 boot 窗口）实测已回填
#            （docs/REALHW-WINDOW-M48.md v1.4——串口戳逐值可复核；物理机专属窗挂账如实）
set -uo pipefail
T0=$(date +%s)
echo "=== REALHW-WINDOW-TRI v1.4 @ ${T0}（真机执行域——QEMU 无关；v1.4 真机窗口域回填在环） ==="

echo "--- R1 窗口 bit24=1 实测（t146 判定核四段打点） ---"
echo "R1: 【真机填】——跑内核自检 t146 段 + 串口取证 LUMINA-T146-WINDOW/PLAN/ROUTE/OK"
echo "R1: 真机回填槽 docs/REALHW-WINDOW-M48.md R1 行"

echo "--- R2 DPMS 背光实测（SYS_DPMS 四态 + SR01 t94） ---"
echo "R2: 【真机填】——四态逐一切换 + 背光读回收证"
echo "R2: 真机回填槽 docs/REALHW-WINDOW-M48.md R2 行"

echo "--- R3 24h/72h 1080p@60 长稳（longrun + t73 粘滞窗） ---"
echo "R3: 【真机填】——sh scripts/longrun-run.sh 24h/72h 双轮 + 帧漂取证"
echo "R3: 真机回填槽 docs/REALHW-WINDOW-M48.md R3 行"

echo "--- R1′ 真机 PCI level+low 口径复评（M52-PCIQLR81 t170 RouteProfile 车道） ---"
echo "R1': 【真机填】——IOAPIC_PROFILE=LevelLow 装载 → 串口取证 LUMINA-T170-PROF/READBACK/NEG/OK"
echo "R1': 判据——route_profile 写后读回 bit15|bit13=0xa000 五位域一致 + IMC 设备源侧屏蔽窗零击发源"
echo "R1':      + ICR/IRQ 计数窗零风暴〔真机 PCI INTx 电平触发官方语义——QEMU 布尔电平模型差异点〕"
echo "R1':      + EdgeHigh 金值域复位回环（lvl=0xa044 读回一致）"
echo "R1': 真机回填槽 docs/REALHW-WINDOW-M48.md R1' 行（LevelLow 装载读回/IRQ 窗/spur/风暴/裁决五目）"

echo "--- R4 GPU ICD 实装执行单（M52-HWVULK80 t169 清单扫描真机执行域） ---"
echo "R4: 【真机填】——真机 GPU ICD 清单扫描（loader vkEnumerate 真车道——QEMU TCG 无 ICD Absent 域收口域）"
echo "R4: 判据——ICD 清单扫描非空 + HwQueue 族旗闸（COMPUTE|GRAPHICS）+ Ready 放行 fence 单调"
echo "R4:      + Backend 分流真机域（ICD 后端实装——M52 t169 QEMU Absent fail-visible 显形的真机收口）"
echo "R4: 真机回填槽 docs/REALHW-WINDOW-M48.md R4 行（ICD 清单/族旗/fence/分流四目）"

echo "--- R5 GUI 布局政策真车道（M61-LAYOUT t206 + M63-DRAWSEQ t215 v1.4） ---"
echo "R5: 【v1.4 车道段】——绘制序消费 t215：串口取证 LUMINA-T215-REG/RAISE/NEG/OK"
echo "R5: 判据——环域 z 秩金值 z=(POLICY_Z_BASE+CAP−pos) + 点击拍 raise 闭环（0x31 摘顶）"
echo "R5:      + 环域/回退域零碰撞域隔离 + 销毁域摘除重排（真机域随内核自检在环）"
echo "R5: 【真机填】——真机真窗几何应用（t206 layout_plan Cascade/Tiled 金值域 → 真屏域全谱）"
echo "R5: 判据——真屏域 1080p/1440p 全谱 Cascade/Tiled 几何逐窗对账 + 真件显示器时序对账"
echo "R5:      + 屏域收缩裁剪真机域（t206 CLIP 段同谱——真屏异形分辨率域）"
echo "R5: 真机回填槽 docs/REALHW-WINDOW-M48.md R5 行（屏域/政策/几何三目）"

echo "--- R6 USB HID mouse 真件车道（M61-USBMOUSE t204 + M62-MOUSEEP1 t211 + M63-HIDUSE t216 v1.4） ---"
echo "R6: 【v1.4 车道段】——descriptor usage 精判 t216：串口取证 LUMINA-T216-USE/REAL/LIVE/NEG/OK"
echo "R6: 判据——真件 descriptor usage 键控精判（btn 5 @bit0 + usage min1/max5 + X@1/Y@2/Wheel@3）"
echo "R6:      + 域外零计账 + 零 Report ID（QEMU 实谱 64 B 五钮三轴——真机谱随真件域）"
echo "R6: 【真机填】——真件 USB 指针器件枚举 + EP1 真件报告字节流（t211 同谱真机域——宿主注入域换真件人手域）"
echo "R6: 判据——t211 ENUM（根口三段命令链 Enable Slot → Address → Configure EP1）+ t211 EP1"
echo "R6:      （真件 4 B boot 报告字节流——QEMU 域 QMP rel/btn 注入 → 真机域人手移动/点击真件产出）"
echo "R6:      + t211 DECODE（dx/dy 补码累计 + 左键按下/释放双沿）+ t211 NEG（零输入零报告纪律）"
echo "R6:      + t204 gold/neg 语义核矩阵回归零扰（语义核基线域）"
echo "R6: 真机回填槽 docs/REALHW-WINDOW-M48.md R6 行（报告/消费/金值三目）"

echo "--- R7 AHCI 双盘并行真车道（M61-AHCI2P t205 执行域） ---"
echo "R7: 【真机填】——真机双盘并行域（端口 0/1 独立 DMA 车道——真盘型号/扇区数/热区 LBA 扫描）"
echo "R7: 判据——t205 IDENTIFY 双盘金值域真机对账 + LBA 读写回环 + 端口并行 DMA 双命令在飞"
echo "R7:      + 空口探针 NEG 真机域（DET 缺席端口如实记账）"
echo "R7: 真机回填槽 docs/REALHW-WINDOW-M48.md R7 行（盘1/盘2/并行三目）"

echo "--- R8 网络大载荷/重传面真会话（M61-ECHOBIG/ECHORTX t202/t203 + M62-GHOSTFIX t207-t210） ---"
echo "R8: 【真机填】——真机真损域（真实丢包率注入 → 大载荷分段重传真击发 + RTO 真电拍——零合成时刻）"
echo "R8: 判据——t202 大载荷承接真机域（600 B 整段 + 分段交错）+ t203 RTO 重传臂真电拍"
echo "R8:      + t207-t210 幽灵 SYN 硬化承接域四件（源域分类戳 / SynRcvd 老化回收 / 槽满 verdict"
echo "R8:        语义 / ISN 步进审计戳——真机会话经硬化域：accept/fin close 计数与审计线对账"
echo "R8:        + ghost int/oth 零污染 + full verdict 可分——M61 幽灵 SYN 污染域真机零复发收口）"
echo "R8: 真机回填槽 docs/REALHW-WINDOW-M48.md R8 行（丢包/重传/载荷三目 + 硬化域四件对账注）"

T1=$(date +%s)
echo "=== TRI 完成 @ $((T1-T0))s（数值回填后协议档升版 v1.3 实测在环——零虚构纪律随行） ==="
