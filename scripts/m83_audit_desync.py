#!/usr/bin/env python3
"""M83 排障批③扫描器II：拷贝/增量不同步族。

雷形态：`sb[n..n + X.len()].copy_from_slice(X)` 已按 .len() 拷贝，
但随后 `n += <硬编码K>`（K≠X.len()）——渲染丢字节/覆盖。
Browser 窗 `b" bytes "` 实录（copy kb.len()=7 / 增量 6）。
"""
import re

def scan(path):
    src = open(path, encoding="utf-8", errors="replace").read()
    lines = src.split("\n")
    hits = 0
    # 形态1：copy_from_slice(b"...") 后紧跟 n += K（K 为纯数字）
    for i in range(len(lines) - 1):
        m1 = re.search(r"(\w+)\[[^\]]*\]\.copy_from_slice\((\w+)\.len\(\)\)", lines[i])
        m1b = re.search(r"\[[^\]]*\]\.copy_from_slice\((\w+)\)", lines[i])
        if not m1b:
            continue
        var = m1b.group(1)
        # 找字面量定义（同函数域内向上找 let X = b"..."）
        lit = None
        for j in range(i, max(0, i - 40), -1):
            lm = re.search(rf"let\s+{re.escape(var)}\s*=\s*b\"([^\"]*)\"", lines[j])
            if lm:
                lit = lm.group(1)
                break
        if lit is None:
            continue
        reallen = len(lit.encode()) if not re.search(r"\\x", lit) else None
        if reallen is None:
            continue
        # 紧邻行内找 n += K（拷贝行的直接下一行——越窗即属别字段）
        if i + 1 < len(lines):
            m2 = re.search(r"(\w+)\s*\+=\s*(\d+)\s*;", lines[i + 1])
            if m2:
                cnt, k2 = m2.group(1), int(m2.group(2))
                if k2 != reallen:
                    print(f"{path}:{i+2} copy@{i+1}: 字面量 b\"{lit}\" 实长 {reallen} 但增量 {cnt} += {k2} —— 不同步！")
                    hits += 1
    # 形态2：copy_from_slice(b"lit") 恒定 K 与字面量等长但增量写 K+δ
    print(f"--- 扫描器II 命中 {hits} 条（含主.rs 全库）---")
    return hits

import sys
total = 0
for p in sys.argv[1:] or ["/home/z/my-project/crates/kernel/src/main.rs"]:
    total += scan(p)
sys.exit(1 if total else 0)
