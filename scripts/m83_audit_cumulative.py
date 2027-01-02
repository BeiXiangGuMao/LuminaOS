#!/usr/bin/env python3
"""M83 排障批③：全量命令面 + 渲染面累计越界审计器。

三族雷：
  A. 定容 buf + copy_from_slice(b"lit") 固定 K ≠ 字面量实长（批①已扫归零）
  B. 定容 buf + 动态累计（put_dec/动态名长/循环 append）最坏和 > 容量
     （批② System 窗 vb[64] 65B 雷即此族——手工扩面，本器程序化）
  C. put_dec 目标切片余量 < 20 位（u64 最坏 20 位十进制）
"""
import re, sys

SRC = "/home/z/my-project/crates/kernel/src/main.rs"
LIMIT_FUNC = [
    # 命令处理器族（deskcon_op_* 全 22 员）
    r"^fn deskcon_op_\w+",
    r"^fn deskcon_\w+",
    # 渲染族（七窗内容 + dock + 桌面）
    r"^fn deskwin_content_\w+",
    r"^fn deskwin_\w+",
    r"^fn desktop_\w+",
    r"^fn fluid_\w+",
    r"^fn desked_\w+",
    r"^fn deskfs_\w+",
    r"^fn deskbrs_\w+",
]
LIMIT_RE = re.compile("|".join("(?:" + p + ")" for p in LIMIT_FUNC))

BUF_DECL = re.compile(r"let\s+mut\s+(\w+)\s*(?::\s*\[u8;\s*\d+\])?\s*=\s*\[0?u?8?;?\s*(\d+)\s*\]|let\s+mut\s+(\w+)\s*:\s*\[u8;\s*(\d+)\]\s*=")
SIMPLE_DECL = re.compile(r"let\s+mut\s+(\w+)\s*=\s*\[0u8;\s*(\d+)\s*\]")
TYPED_DECL = re.compile(r"let\s+mut\s+(\w+)\s*:\s*\[u8;\s*(\d+)\]\s*=")
CPY_K = re.compile(r"(\w+)\[([^\]]*)\]\.copy_from_slice\(b\"([^\"]*)\"\)")
CPY_DYN = re.compile(r"(\w+)\[([^\]]*)\]\.copy_from_slice\(([^)]*)\)")
PUT_DEC = re.compile(r"put_dec\(&mut\s+(\w+)\[([^\]]*)\]\s*,")
PUT_DEC_RET = re.compile(r"(\w+)\s*\+=\s*put_dec\(")
FIXED_OFF = re.compile(r"^(\d+)(?:\s*\+\s*(\d+))?$")

def functions(src):
    """按顶层 fn 切函数（近似：行首 fn 开头到下一行首 fn/}// 顶层）。"""
    lines = src.split("\n")
    starts = []
    for i, ln in enumerate(lines):
        if re.match(r"^(pub )?(unsafe )?fn \w+", ln):
            starts.append(i)
    for j, s in enumerate(starts):
        e = starts[j + 1] if j + 1 < len(starts) else len(lines)
        name = re.match(r"^(?:pub )?(?:unsafe )?fn (\w+)", lines[s]).group(1)
        yield name, s, e, "\n".join(lines[s:e])

def lit_len(s):
    """字节字面量实长（转义感知——仅 \\xNN \\n \\t \\\\ \\\" 谱）。"""
    out, i = 0, 0
    while i < len(s):
        if s[i] == "\\":
            m = re.match(r"\\x([0-9a-fA-F]{2})", s[i:])
            if m:
                i += 4
            else:
                i += 2
        else:
            i += 1
        out += 1
    return out

def audit():
    src = open(SRC, encoding="utf-8", errors="replace").read()
    findings = []
    for fname, s, e, body in functions(src):
        if not LIMIT_RE.match("fn " + fname):
            continue
        # 收集本函数内定容 buf
        bufs = {}
        for m in SIMPLE_DECL.finditer(body):
            bufs[m.group(1)] = int(m.group(2))
        for m in TYPED_DECL.finditer(body):
            bufs[m.group(1)] = int(m.group(2))
        if not bufs:
            continue
        # 族 A：固定 K vs 字面量
        for m in CPY_K.finditer(body):
            buf, idx, lit = m.group(1), m.group(2).strip(), m.group(3)
            if buf not in bufs:
                continue
            fm = re.match(r"^n\s*\+\s*(\d+)$", idx) or FIXED_OFF.match(idx)
            if not fm:
                continue
            k = int(fm.group(1))
            real = lit_len(lit)
            if k != real:
                findings.append((s, fname, buf, f"族A: [{idx}].copy_from_slice(b\"{lit}\") K={k} 实长={real}"))
        # 族 B：动态累计——put_dec 返回加 + 固定偏移拷贝同槽累计
        # 取每个 buf 的所有固定拷贝常量与 put_dec 次数，最坏和
        for buf, cap in bufs.items():
            consts = []
            for m in CPY_K.finditer(body):
                if m.group(1) != buf:
                    continue
                idx = m.group(2).strip()
                fm = re.match(r"^n\s*\+\s*(\d+)$", idx) or re.match(r"^\d+$", idx)
                if fm:
                    g = re.search(r"(\d+)", idx)
                    if g:
                        consts.append(int(g.group(1)))
            ndec = len(PUT_DEC.findall(body.replace(f"&mut {buf}[", f"&mut {buf}[")))
            ndec = sum(1 for m in PUT_DEC.finditer(body) if m.group(1) == buf)
            ndec_ret = sum(1 for m in PUT_DEC_RET.finditer(body) if m.group(1) == buf or True)
            # put_dec(&mut buf..) 直填族
            direct = len(re.findall(rf"put_dec\(&mut\s+{buf}\b", body))
            sliced = len(re.findall(rf"put_dec\(&mut\s+{buf}\[", body))
            if consts or direct or sliced:
                worst = sum(consts) + 20 * (direct + sliced)
                if worst > cap:
                    findings.append((s, fname, buf,
                        f"族B候选: 固定拷贝和={sum(consts)}({len(consts)}处) + put_dec×{direct+sliced}×20位 = 最坏{worst} > 容量{cap}（需人工核对 n 轨迹）"))
    for f in findings:
        print(f"main.rs:{f[0]+1} fn {f[1]} buf {f[2]} :: {f[3]}")
    print(f"--- 命中 {len(findings)} 条 ---")

if __name__ == "__main__":
    audit()
