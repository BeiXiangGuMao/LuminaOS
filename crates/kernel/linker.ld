/* Lumina OS 内核链接脚本（x86_64-lumina，multiboot1 / QEMU -kernel）。
 *
 * 布局约定（SPEC 第 2 章 / DEV-002 第四章）：
 *   - 内核物理基址 1 MiB，恒等映射（M2 启动路径建低 1 GiB 恒等页表）；
 *   - .multiboot 头必须位于映像前 8 KiB，故置于最前；
 *   - .boot.bss（页表 + 启动栈）并入主 .bss，NOLOAD，不占映像体积。
 */

ENTRY(_start)

SECTIONS {
    . = 1M;

    .boot : ALIGN(4096) {
        KEEP(*(.multiboot))
        /* M67 双协议头：multiboot2 头随行（GRUB EFI multiboot2 命令承载
         * ——UEFI x64 域；MB2 头须在映像前 32 KiB 内，.multiboot 之后
         * 紧随即达）。BIOS 域 mboot.c32/QEMU -kernel 仍取 MB1 头。 */
        KEEP(*(.multiboot2))
        KEEP(*(.boot.text))
        *(.boot.rodata)
    }

    .text : ALIGN(4096) {
        /* M21-② 拾取哨兵：.text 界符号（cont 合法域校验用） */
        PROVIDE(ktext_start = .);
        *(.text .text.*)
        PROVIDE(ktext_end = .);
    }

    .rodata : ALIGN(4096) {
        *(.rodata .rodata.*)
    }

    .data : ALIGN(4096) {
        *(.data .data.* .gnu.linkonce.d.*)
    }

    /* M19-① 内核堆显式放置 @0x600000：用户根恒等镜像在 PD[2]
     * （0x400000..0x600000）展开为 PT，PT[0]/PT[2] 留空给用户
     * code/stack（程序基址 0x400000 硬编码）——内核堆物理页若落在
     * 该 2 MiB 区间，借根窗口（任务终结 reap / swap 读回）访问堆即
     * 恒等槽缺失 not-present #PF（round-243 实锤：FILES Vec 缓冲
     * 0x4004b8 ∈ PT[0] 洞）。0x600000 起为 PD[3] 2 MiB 大页恒等区，
     * 借根窗口可见性恒成立。 */
    .kernel_heap 0x600000 (NOLOAD) : ALIGN(4096) {
        *(.kernel_heap)
    }

    .bss (NOLOAD) : ALIGN(4096) {
        /* M69b 温复位防御界：_start 自清 .bss 的起点符号（裸映像 +
         * MB1 kludge 头 bss_end_addr=0——加载器不清 .bss，内核自清
         * 单一事实源；QEMU 冷启恒零域自清幂等零扰）。 */
        __bss_start = .;
        *(.boot.bss)
        *(COMMON)
        *(.bss .bss.*)
    }

    /* 内核映像末端符号：kmain 用 kern_end - 0x100000 计算映像大小 */
    PROVIDE(kern_end = .);

    /DISCARD/ : {
        *(.eh_frame)
        *(.eh_frame_hdr)
        *(.comment)
    }
}
