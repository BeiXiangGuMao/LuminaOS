//! 启动汇编：multiboot1 32 位入口 → 低 1 GiB 恒等映射 → x86_64 长模式。
//!
//! **挂账⑦ 布局根治（M36）**：`.boot.bss` 内序为〔哨兵区 4 KiB → boot 栈
//! 256 KiB → 页表三张〕——栈向下生长，越界下行先蚀哨兵区（wall_hook
//! 逐拍核对显形），再往下是堆尾；三张 boot 页表物理隔离在栈上方，任何
//! 栈越界深度都不可达。缺陷史：v0.26.0 及之前页表紧贴栈下方（pml4/
//! pdpt/pd_low 在 boot_stack_bottom 之下），自检深链溢出 64 KiB 栈后
//! 静默蚀表 → 恒等映射无声瓦解 → #PF 风暴 → #DF 三重故障（qemu-int
//! 取证：SP 穿越三表、isrf_pf_rec 取指自噬 CR2=自身 pc；M36-BB3a
//! 挂账⑦ 体量阈值实验五连定界 +0~5 KiB，根治批 32 KiB 缩栈复现同链）。
//!
//! unsafe 白名单说明（SPEC 第十七章）：本模块是「框架内核白名单模块」，
//! 机器状态初始化（页表、CR/MSR、GDT、远跳）无法以 safe Rust 表达，
//! 因此整段以 `global_asm!` 固化并保持最小化；一旦进入 64 位 `kmain`，
//! 后续内核代码全部为 safe Rust。
//!
//! 交接约定：`_start` 由 multiboot1 引导程序以 eax=魔数、ebx=信息块地址
//! 调入；汇编把两者存入 `MB_MAGIC`/`MB_INFO` 静态槽后，经 `rdi`/`rsi`
//! 传入 `kmain`（SysV ABI 前两个整型参数寄存器）。

use core::arch::global_asm;

global_asm! {
    // ---- multiboot1 头：必须位于映像前 8 KiB（linker.ld 将 .multiboot 置于最前）----
    ".section .multiboot, \"a\", @progbits",
    ".balign 4",
    ".long 0x1BADB002",               // 魔数
    // flags：bit1 MEM_INFO | bit16 AOUT_KLUDGE（QEMU 只认 32 位
    // 可装载映像，故经 objcopy -O binary 产出裸映像并由本头声明装载布局）。
    // 揭雷翻账（M66 ISO 引导实测）：旧值 0x00010042 混入 bit6（0x40）——
    // multiboot1 头 flags 合法域仅 {bit0 PAGE_ALIGN, bit1 MEM_INFO,
    // bit2 VIDEO_MODE, bit16 AOUT_KLUDGE}，bit6（mmap）系 boot 信息结构
    // 位域非头标志位——QEMU 自有 loader 宽容纵容多年潜伏，ISOLINUX
    // mboot.c32 严格判读拒收（Unsupported Multiboot flags set: 0x40）
    // → ISO 引导链断。翻账 0x00010042 → 0x00010002（S8 -kernel 路径
    // 零行为变化——QEMU 对 bit6 零消费；mmap 信息由引导程序依
    // boot-info bit6 提供域不变）。
    ".long 0x00010002",
    ".long -(0x1BADB002 + 0x00010002)", // 校验和 = -(魔数 + flags)
    ".long 0x00100000",               // header_addr：头所在物理地址（链接基址）
    ".long 0x00100000",               // load_addr：映像装载物理基址
    ".long 0",                        // load_end_addr：0 = 装载整个文件
    ".long 0",                        // bss_end_addr：0 = 加载器无需清零（M69b：内核 _start
                                       // 自清 .bss 单一事实源——温复位 RAM 残留域防御）
    ".long _start",                   // entry_addr：32 位入口（.multiboot 紧随其后）

    // ---- multiboot2 头（M67 UEFI x64 域——GRUB EFI multiboot2 命令承载）----
    // 揭雷翻账（M67 boot-test EFI 域首割）：GRUB EFI 的 multiboot1 命令
    // 在 UEFI 域静默断链（-d int 取证：零异常、零 0x100000 域执行——
    // GRUB 从未跳转入内核入口）。multiboot2 的 EFI 交接路径（ExitBootServices
    // 由引导器收口 + 32 位保护模式入口）系 Xen/Linux 系验证过的标准通道。
    // 双头共存域：MB2 头须在映像前 32 KiB（linker.ld .multiboot 之后紧随）；
    // mboot.c32/QEMU -kernel 扫描域只取 MB1 头，零互扰。最小头 = 魔数
    // 0xE85250D6 + arch i386 + 长度 + 校验和 + end tag（v0 无信息请求 tag
    // ——mmap/cmdline/module 均由引导器默认集提供）。
    //
    // M70 framebuffer 请求 tag（type 5）：**UEFI 黑屏病灶的第二半收口**
    // ——M67–M69b 谱 GRUB 恒交 type=1 文本 fb tag（grub.cfg 文本控制台
    // 域 GRUB 从未设图形模式 → 内核旧谱无车道消费 = 真机 UEFI 全黑屏）
    // ——MB2 规范谱系：内核头携带 framebuffer tag 即触发引导器设定图形
    // 模式（GRUB multiboot_mbi2 域：grub_video_set_mode(auto) → GOP
    // 线性 LFB → 交接 tag type=2 RGB + 几何/pitch 全谱）。width/height/
    // depth 三零 = any——GRUB auto 取 GOP 优选模式（OVMF 实测谱在
    // m70_uefi_gop_verify.py 证据域）。
    ".section .multiboot2, \"a\", @progbits",
    ".balign 8",
    "mb2_header_start:",
    ".long 0xE85250D6",               // 魔数
    ".long 0",                        // arch：i386 保护模式
    ".long mb2_header_end - mb2_header_start", // 头总长（含 end tag）
    ".long -(0xE85250D6 + 0 + (mb2_header_end - mb2_header_start))", // 校验和 = -(魔数+arch+头长)
    ".short 5, 0",                    // M70 framebuffer 请求 tag：type=5，flags=0（可选）
    ".long 20",                       // tag 长 = 8 头 + 12 域
    ".long 0",                        // width = 0（any——GRUB auto 取 GOP 优选）
    ".long 0",                        // height = 0
    ".long 0",                        // depth = 0
    ".balign 8",                      // spec 补齐：tag 尾（16+20=36）非 8 倍数——next tag 须 8 字节界（首割实录：缺补齐 = GRUB 头解析崩 → 零引导）
    ".short 0", ".short 0", ".long 8", // end tag：type=0 flags=0 size=8
    "mb2_header_end:",

    // ---- 栈底哨兵区 + 启动栈 + 页表：并入主 .bss（NOLOAD）----
    // 挂账⑦ 布局根治：序 = 哨兵区〔栈下行火线第一站〕→ boot 栈 256 KiB
    // （64→256：自检深链 + t87 级批次阈值余量 ×4）→ 页表三张（栈上方
    // ——越界下行不可达域；缺陷史：v0.26.0 及之前页表紧贴栈下方，深链
    // 溢出静默蚀表 → 恒等映射无声瓦解 → #PF 风暴 → #DF）。哨兵区整页
    // 涂鸦 BOOT_STACK_GUARD_MAGIC（kmain 早期），wall_hook 逐拍核对
    // sentinel qword（guard_top-8 = 越界下行首个被蚀位）。
    ".section .boot.bss, \"aw\", @nobits",
    ".balign 4096",
    "boot_stack_guard_bottom:",
    ".skip 4096",
    "boot_stack_guard_top:",
    ".balign 4096",
    "boot_stack_bottom:",
    ".skip 262144",
    "boot_stack_top:",
    ".balign 4096",
    "pml4_table:",
    ".skip 4096",
    "pdpt_table:",
    ".skip 4096",
    "pd_low_table:",
    ".skip 4096",
    // M22-③ [B] 猎场 v2.2：引导栈界符号全局导出（帧哨兵主任务锚——
    // 667/705/951/1005 四标本毒化目标 = 引导栈上主任务保存帧 RIP 槽，
    // Rust 侧读取栈界作哨兵界桩）。
    // 挂账⑦：哨兵区界符号同款导出（wall_hook 核对面 + kmain 涂鸦面）。
    ".globl boot_stack_guard_bottom",
    ".globl boot_stack_guard_top",
    ".globl boot_stack_bottom",
    ".globl boot_stack_top",

    // ---- 32 位入口 ----
    ".section .boot.text, \"ax\", @progbits",
    ".code32",
    ".globl _start",
    "_start:",
    "    cli",
    "    cld",
    // ---- M69b 温复位防御：_start 自清 .bss ----
    // 根因（实机报障「kernel heap rebind failed」QEMU system_reset
    // 复现实锤）：内核 = objcopy 裸映像 + MB1 kludge 头
    // bss_end_addr=0——加载器（mboot.c32 / QEMU -kernel）不清 .bss。
    // 温复位（三重故障/手按 reset——软复位 RAM 保留）后二次引导：
    // 文件域被重新拷贝而 .bss（NOLOAD）残留前次值 → 全局分配器
    // cursor != 0 → rebind 拒绝 → main.rs:281 panic。QEMU 冷启
    // 恒零 RAM 故从未显形。修法 = 内核自清单一事实源：
    // [__bss_start, kern_end) rep stosl 清零（约 0.6 MiB——m68 实测
    // 0x1600000..0x1698c20）。魔数/信息块（eax/ebx）经 edx/esi
    // 中转保真跨清零窗（rep stosl 借道 eax 清零源）；MB_MAGIC/
    // MB_INFO 本体在 .rodata 文件域（重装载即复位），不受本窗影响。
    "    movl %eax, %edx",            // 中转 multiboot 魔数
    "    movl %ebx, %esi",            // 中转信息块物理地址
    "    movl $__bss_start, %edi",
    "    movl $kern_end, %ecx",
    "    subl %edi, %ecx",            // 字节跨度（向上下界对齐）
    "    addl $3, %ecx",
    "    andl $-4, %ecx",
    "    shrl $2, %ecx",              // dword 计数
    "    xorl %eax, %eax",           // 清零源
    "    rep stosl",                 // cld 已正——正向清零
    "    movl %edx, %eax",           // 回装 multiboot 魔数
    "    movl %esi, %ebx",           // 回装信息块物理地址
    "    movl $boot_stack_top, %esp",
    "    xorl %ebp, %ebp",
    "    movl %eax, MB_MAGIC",        // 保存 multiboot 魔数
    "    movl %ebx, MB_INFO",         // 保存信息块物理地址
    // 构建恒等映射：PML4[0]=PDPT、PDPT[0]=PD、PD[i]=i×2MiB|P|W|PS —— 覆盖低 1 GiB
    "    movl $pml4_table, %edi",
    "    movl $((pd_low_table - pml4_table + 4096) / 4), %ecx",
    "    xorl %eax, %eax",
        "    rep stosl",                  // 清零三张表（同段连续，含末表整页）
    "    movl $pdpt_table, %eax",
    "    orl $0x03, %eax",
    "    movl %eax, pml4_table",
    "    movl $pd_low_table, %eax",
    "    orl $0x03, %eax",
    "    movl %eax, pdpt_table",
    "    movl $pd_low_table, %edi",
    "    movl $512, %ecx",
    "    movl $0x83, %eax",           // P | W | PS（2 MiB 大页）
    "1:",
    "    movl %eax, (%edi)",
    "    addl $0x200000, %eax",
    "    addl $8, %edi",
    "    loop 1b",
    // PAE → CR3 → EFER.LME → CR0.PG
    "    movl %cr4, %eax",
    // PAE(bit5) | OSFXSR(bit9) | OSXMMEXCPT(bit10)——M33-T1：ring3 SSE
    // 使能面（OSFXSR=0 时 SSE SIMD 指令 #UD，busybox musl memcpy 链
    // movq/punpcklqdq 实录；OSXMMEXCPT=1 保 #XF 走正规路径）。内核态
    // 本体编译期禁 SIMD（no_std 裸机），XMM 用户态独占——上下文切换
    // 不保 XMM 的单用户口径与 FS base per-task 同批挂账。
    "    orl $0x00000620, %eax",
    "    movl %eax, %cr4",
    "    movl $pml4_table, %eax",
    "    movl %eax, %cr3",
    "    movl $0xC0000080, %ecx",     // IA32_EFER
    "    rdmsr",
    "    orl $0x00000100, %eax",      // LME
    "    wrmsr",
    "    movl %cr0, %eax",
    "    orl $0x80000000, %eax",      // PG（PE 已由引导程序置位）
    "    movl %eax, %cr0",
    // 加载 64 位 GDT 并远跳进入长模式
    "    lgdt gdt64_desc",
    "    ljmp $0x08, $long_mode_entry",

    // ---- 64 位长模式：进入 Rust ----
    ".code64",
    "long_mode_entry:",
    "    mov $boot_stack_top, %rsp",
    "    xorl %ebp, %ebp",
    "    movl MB_MAGIC, %edi",        // rdi = 魔数（movl 清零高 32 位）
    "    movl MB_INFO, %esi",         // rsi = 信息块物理地址
    "    call kmain",
    "2:",
    "    hlt",
    "    jmp 2b",

    // ---- 64 位 GDT（空描述符 / 代码 L=1 / 数据）----
    ".section .boot.rodata, \"a\", @progbits",
    ".balign 8",
    "gdt64:",
    "    .quad 0x0000000000000000",
    "    .quad 0x00209A0000000000",   // 64 位代码段：L=1, P=1, S=1, type=1010
    "    .quad 0x0000920000000000",   // 数据段
    "gdt64_end:",
    "gdt64_desc:",
    "    .word gdt64_end - gdt64 - 1",
    "    .quad gdt64",

    options(att_syntax)  // rustc 1.99 起 global_asm! 默认 Intel 语法；本模块按 AT&T 书写
}

// M22-③ [B] 猎场 v2.2：引导栈界读取（帧哨兵主任务锚）。
// SAFETY: 前置条件 —— 四符号由本文件 global_asm .globl 导出（.boot.bss
//          NOLOAD 段，链接期定址，nm 可对账；挂账⑦ 根治后量级：
//          guard=[0x1600000,0x1601000) stack=[0x1601000,0x1641000)
//          tables=[0x1641000,0x1644000)，随链接布局浮动）。
//          不变式 —— 仅取地址不读本体（零尺寸符号约定）。并发 ——
//          链接期常量，只读无竞争。
// 违反后果 —— 符号缺失即链接期报错（无运行期风险）。
extern "C" {
    static boot_stack_guard_bottom: u8;
    static boot_stack_guard_top: u8;
    static boot_stack_bottom: u8;
    static boot_stack_top: u8;
}

/// 引导栈界 `(bottom, top)`（frame 哨兵主任务/启动语境的栈锚）。
pub fn boot_stack_bounds() -> (usize, usize) {
    (
        core::ptr::addr_of!(boot_stack_bottom) as usize,
        core::ptr::addr_of!(boot_stack_top) as usize,
    )
}

/// boot 栈底哨兵区魔数（整页涂鸦基线；wall_hook 逐拍核对 sentinel
/// qword，失配即 LUMINA-BOOTSTACK-EROSION 一次性取证行）。
/// 取值 = "LUMINAGU" ASCII 小端——取证行 saw/want 同源可读。
pub const BOOT_STACK_GUARD_MAGIC: u64 = 0x4C55_4D49_4E41_4755;

/// 栈底哨兵区界 `(bottom, top)`（4 KiB，紧贴 [`boot_stack_bounds`] 的
/// bottom 下方——挂账⑦ 根治布局，栈下行越界第一站；页表已物理隔离在
/// 栈上方，越界下行不可达）。
pub fn boot_stack_guard_bounds() -> (usize, usize) {
    (
        core::ptr::addr_of!(boot_stack_guard_bottom) as usize,
        core::ptr::addr_of!(boot_stack_guard_top) as usize,
    )
}

/// 哨兵核对地址（guard_top - 8：栈下行越界的**首个被蚀 qword**——
/// 越界第一推即落此位，最早显形）。
pub fn boot_stack_guard_sentinel_addr() -> u64 {
    (core::ptr::addr_of!(boot_stack_guard_top) as usize - 8) as u64
}
