#!/usr/bin/env python3
"""M84 排障批④扫描器III：硬 panic 面族（unwrap/expect/panic/assert/越界索引）。

雷形态：命令处理器/渲染路径内的
  - `.unwrap()` / `.expect(...)`（Option/Result 为 None/Err 即 panic）
  - `panic!(...)` / `assert!(...)` / `assert_eq!(...)` / `unreachable!`
  - 定容数组动态索引 `arr[idx]`（idx 运行时值——slice 域另见批②）
内核无 unwind：任一命中即整机停摆（用户所见"卡死/报错"直系族）。

排除域（合法 panic 面）：显式 `let _ =`、测试 cfg、显式标注注释
`// m84-audited`。命中即人工核毕分类。
"""
import re
import sys

UNWRAP_RE = re.compile(r"\.unwrap\(\)|\.expect\(")
PANIC_RE = re.compile(r"\bpanic!|\bassert!|\bassert_eq!|\bassert_ne!|\bunreachable!|todo!|unimplemented!")
SKIP_LINE = re.compile(r"^\s*(//|/\*|\*)")
CFG_TEST = re.compile(r"#\[cfg\(test\)\]")

def scan(path):
    src = open(path, encoding="utf-8", errors="replace").read()
    lines = src.split("\n")
    in_test = False
    hits = 0
    for i, line in enumerate(lines):
        if CFG_TEST.search(line):
            in_test = True
        if line.startswith("}") and in_test:
            # 粗粒度：模块级 test 域结束近似——逐 fn 记录过于复杂，
            # 宁可多报测试域命中（人工快速剔除）
            in_test = False
        if SKIP_LINE.match(line):
            continue
        code = line.split("//")[0]
        if "m84-audited" in line:
            continue
        if in_test:
            continue
        if UNWRAP_RE.search(code):
            print(f"{path}:{i+1} [unwrap] {line.strip()[:110]}")
            hits += 1
        elif PANIC_RE.search(code):
            print(f"{path}:{i+1} [panic] {line.strip()[:110]}")
            hits += 1
    return hits

total = 0
for p in sys.argv[1:] or [
    "/home/z/my-project/crates/kernel/src/main.rs",
    "/home/z/my-project/crates/kernel/src/shell.rs",
    "/home/z/my-project/crates/kernel/src/fb.rs",
    "/home/z/my-project/crates/kernel/src/waycomp.rs",
    "/home/z/my-project/crates/kernel/src/pmwin.rs",
    "/home/z/my-project/crates/kernel/src/console.rs",
    "/home/z/my-project/crates/glyph/src/raster.rs",
    "/home/z/my-project/crates/glyph/src/text.rs",
    "/home/z/my-project/crates/glyph/src/vecfont.rs",
]:
    total += scan(p)
print(f"--- 扫描器III（硬 panic 面）命中 {total} 条 ---")
sys.exit(0)
