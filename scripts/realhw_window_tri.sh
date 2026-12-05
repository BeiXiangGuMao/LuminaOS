#!/usr/bin/env bash
# realhw_window_tri.sh —— 真机窗口四实测 harness（M48-笔66 脚手架 v1.0 → M60-笔122 v1.1 补 R1′ 执行段 + R4 ICD 执行单）
# 四实测串行：R1 窗口 bit24 回填 / R2 DPMS 背光 / R3 24h-72h 长稳
#            + R1′ PCI level+low 口径复评（M52-PCIQLR81 t170 车道）
#            + R4 GPU ICD 实装执行单（M52-HWVULK80 t169 清单扫描真机执行域）
# 数值零虚构：全部槽位留真机回填（docs/REALHW-WINDOW-M48.md）
set -uo pipefail
T0=$(date +%s)
echo "=== REALHW-WINDOW-TRI v1.1 @ ${T0}（真机执行域——QEMU 无关） ==="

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

T1=$(date +%s)
echo "=== TRI 完成 @ $((T1-T0))s（数值回填后协议档升版 v1.2 实测在环——零虚构纪律随行） ==="
