#!/usr/bin/env python3
"""M76 Chunk B 拼接：以干净版 DESKFS 段替换 main.rs 中的草稿插入段。

段落界：起点 = "// ---- M76-DESKFS：LFS1 桌面文件域" 行首；
终点 = "// ---- M75-DESKCON：桌面交互控制台" 行首（不含）。
"""
import io, sys

MAIN = "/home/z/my-project/crates/kernel/src/main.rs"
SEC = "/home/z/my-project/scripts/m76_deskfs_section.rs"

START = "// ---- M76-DESKFS：LFS1 桌面文件域"
END = "// ---- M75-DESKCON：桌面交互控制台"

src = io.open(MAIN, encoding="utf-8").read()
sec = io.open(SEC, encoding="utf-8").read()

i = src.find(START)
j = src.find(END)
assert i != -1 and j != -1 and i < j, (i, j)

new = src[:i] + sec + src[j:]
io.open(MAIN, "w", encoding="utf-8").write(new)
print(f"spliced: [{i}, {j}) -> {len(sec)} bytes; new total {len(new)} chars")
