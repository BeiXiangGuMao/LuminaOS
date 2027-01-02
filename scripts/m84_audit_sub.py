#!/usr/bin/env python3
"""M84 排障批④扫描器II：减法下溢→巨索引族（渲染域重点）。

雷形态：`w - x`、`end - start`、`right - left` 等无符号减法，
其中减数/被减数均运行时值且**无 saturating/checked/回退 max(0) 守卫**。
release 裸 target 下 u 减法回绕（wrap）得巨值 → 用作切片长度/索引
即越界 panic，或用作绘制宽高得整屏乱象（用户所见"渲染报错"直系族）。

典型域：fb.rs 裁剪算术 / glyph 光栅 x0-x1 / waycomp 窗口边界 / 
main.rs 桌面绘制（win.x + w - x 相对位换算）。
"""
import re
import sys

SAFE_RE = re.compile(
    r"saturating_sub|checked_sub|\.max\(|wrapping_sub|clamp\(|"
    r"if\s+\w+\s*[<>]=?\s*\w+|\.min\("
)

# 命名启发：左值含 width/height/right/bottom/end/x1/y1/last/max 等
# 语义为"上界"时，其减法天然可能下溢。
BOUND_RE = re.compile(
    r"\b(width|height|right|bottom|end|x1|y1|last|limit|cap|size|"
    r"pitch|stride|w|h|b)\s*-\s*(\w+)", re.IGNORECASE
)

SUB_RE = re.compile(r"(\w+)\s*-\s*(\w+)")

SKIP_LINE = re.compile(r"^\s*(//|/\*|\*)")

STRIP_STR = re.compile(r'"(?:[^"\\]|\\.)*"')

def strip_strings(line):
    return STRIP_STR.sub(lambda m: " " * len(m.group(0)), line)

def scan(path):
    src = open(path, encoding="utf-8", errors="replace").read()
    lines = src.split("\n")
    hits = 0
    for i, line in enumerate(lines):
        if SKIP_LINE.match(line):
            continue
        code = strip_strings(line).split("//")[0]
        if code.count("-") == 0:
            continue
        # 只看：变量 - 变量（两标识符相减），排除字面量差（常量折叠安全）
        # 与一元负号/指针偏移（ptr - ptr 不入此族）
        for m in SUB_RE.finditer(code):
            lhs, rhs = m.group(1), m.group(2)
            if lhs[-1].isdigit() or rhs[0].isdigit():
                continue
            # 语义过滤：至少一侧为界域名（宽高右下等）或两标识符均为变量
            if not BOUND_RE.search(code):
                # 非界域减法——跳过（数量过大，界域启发收窄）
                continue
            if SAFE_RE.search(code):
                continue
            print(f"{path}:{i+1} [sub] {line.strip()[:110]}")
            hits += 1
    return hits

total = 0
DEFAULT = [
    "/home/z/my-project/crates/kernel/src/main.rs",
    "/home/z/my-project/crates/kernel/src/fb.rs",
    "/home/z/my-project/crates/kernel/src/waycomp.rs",
    "/home/z/my-project/crates/kernel/src/pmwin.rs",
    "/home/z/my-project/crates/kernel/src/vgpu.rs",
    "/home/z/my-project/crates/glyph/src/raster.rs",
    "/home/z/my-project/crates/glyph/src/text.rs",
    "/home/z/my-project/crates/glyph/src/vecfont.rs",
]
for p in sys.argv[1:] or DEFAULT:
    total += scan(p)
print(f"--- 扫描器II（减法下溢）命中 {total} 条（需人工分类）---")
sys.exit(0)
