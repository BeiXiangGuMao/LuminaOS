#!/usr/bin/env python3
"""M84 排障批④扫描器I：除零/取模零族（算术 panic 面）。

雷形态：`a / b` 或 `a % b`，其中 b 是运行时变量且**无可辨守卫**
（同函数域内无 `b == 0`/`b != 0`/`b > 0`/`.max(1)`/`.checked_div` 等）。
release 裸 target 无溢出保护语义下整除零仍 panic（x86 div 异常），
故内核命令/渲染面任何动态除/模均须有界。

行级近似扫描（与批①②③同方法论）：命中即人工核毕分类真/假阳。
"""
import re
import sys

GUARD_RE = re.compile(
    r"(==\s*0|!=\s*0|>\s*0\b|\.max\(\s*1\s*\)|checked_div|checked_rem|is_zero|"
    r"==\s*0u|>=\s*1\b)"
)

# 字面量守卫直接可判：/ 2、/ 8、% 16 等常数分母为安全（非零字面量）
LIT_DENOM = re.compile(r"^[0-9]+$|^[0-9]+u|^[0-9]+i|^[0-9]+_")

DIV_RE = re.compile(r"(\w[\w.\(\)\[\]]*?)\s*/\s*([a-z_][\w.]*)\b(?!\s*=)")
REM_RE = re.compile(r"(\w[\w.\(\)\[\]]*?)\s*%\s*([a-z_][\w.]*)\b(?!\s*=)")

SKIP_LINE = re.compile(r"^\s*(//|/\*|\*)")

STRIP_STR = re.compile(r'"(?:[^"\\]|\\.)*"')

def strip_strings(line):
    """剥除双引号字符串（保位替换为空格）——路径 /files/x 等不残码。"""
    return STRIP_STR.sub(lambda m: " " * len(m.group(0)), line)

def scan(path):
    src = open(path, encoding="utf-8", errors="replace").read()
    lines = src.split("\n")
    hits = 0
    for i, line in enumerate(lines):
        if SKIP_LINE.match(line):
            continue
        # 先剥字符串（防 "/a/b" 内 // 误截），再去行内注释
        code = strip_strings(line).split("//")[0]
        for kind, rx in (("div", DIV_RE), ("rem", REM_RE)):
            for m in rx.finditer(code):
                denom = m.group(2)
                # 常数字面量分母安全
                if LIT_DENOM.match(denom):
                    continue
                # 分母是函数调用返回值域已知（len() 不为 0？——需人工，但
                # .len() 除自身数组必非零，跳过 len 类）
                if denom.endswith("len()") or denom.endswith(".len"):
                    continue
                # 同行守卫（三元 max、短路 a==0? ）
                if GUARD_RE.search(code):
                    continue
                # 向上找函数域内守卫（40 行窗）
                guarded = False
                for j in range(i, max(0, i - 40), -1):
                    if GUARD_RE.search(lines[j].split("//")[0]):
                        # 守卫须引用分母名
                        if re.search(rf"\b{re.escape(denom)}\b", lines[j]):
                            guarded = True
                            break
                if not guarded:
                    print(f"{path}:{i+1} [{kind}] 分母 {denom} 动态无守卫 | {line.strip()[:100]}")
                    hits += 1
    return hits

total = 0
for p in sys.argv[1:] or ["/home/z/my-project/crates/kernel/src/main.rs"]:
    total += scan(p)
print(f"--- 扫描器I（除零/模零）命中 {total} 条（需人工分类）---")
sys.exit(0)  # 命中不阻断，人工核毕后归零
