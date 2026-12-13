//! multiboot2 信息块解析（M67 UEFI x64 域——GRUB EFI `multiboot2` 命令承载）。
//!
//! 信息块布局：`u32 total_size` + `u32 reserved` + tag 序列（8 字节对齐）；
//! tag = `u32 type` + `u32 size` + payload（size 含头 8 字节，payload 后
//! 补齐至 8 字节界）。双协议分派域：MB1（QEMU `-kernel` / mboot.c32 BIOS
//! 域）路径零接触，MB2 仅 GRUB EFI 域激活（boot.rs 双头共存，EAX 魔数
//! 分派——0x2BADB002 = MB1、0x36D76211 = MB2 boot-image loader）。
//!
//! 揭雷翻账（M67 boot-test EFI 域首割）：GRUB EFI `multiboot1` 命令在
//! UEFI 域静默断链（-d int 取证：零异常、零内核域执行——GRUB 从未跳转
//! 入内核入口）；`multiboot2` 命令的 EFI 交接路径（ExitBootServices 由
//! 引导器收口 + 32 位保护模式入口）系 Xen/Linux 系验证过的标准通道。
//!
//! 全部读取经由 [`ostd::hw::phys`] 的 volatile 包装，零 unsafe；防御式
//! 解析（越界/异常 tag 即终止，不 panic）。API 与 [`crate::multiboot1`]
//! 同谱（同签名同类型——main.rs 魔数分派零下游漂移）。

use alloc::vec::Vec;

use crate::multiboot1::{MemSummary, Region, MODULE_MAX_BYTES};
use ostd::hw::phys;

/// multiboot2 boot-image loader 交接魔数（规范约定值，EAX 携带）。
pub const MB2_BOOTLOADER_MAGIC: u32 = 0x36D76211;
/// GRUB 实现变体魔数（M67 boot-test EFI 域实测：GRUB 交接 EAX =
/// 0x36D76289——规范值低位域变体，首割揭雷随批收编；两值皆判 MB2）。
pub const MB2_BOOTLOADER_MAGIC_GRUB: u32 = 0x36D76289;

/// MB2 交接魔数判读（规范值 + GRUB 变体双收——EAX 魔数分派单事实源）。
pub fn is_boot_magic(magic: u32) -> bool {
    magic == MB2_BOOTLOADER_MAGIC || magic == MB2_BOOTLOADER_MAGIC_GRUB
}

/// tag 类型：end。
const TAG_END: u32 = 0;
/// tag 类型：boot cmdline（NUL 终结字符串）。
const TAG_CMDLINE: u32 = 1;
/// tag 类型：module（mod_start/mod_end/cmdline）。
const TAG_MODULE: u32 = 3;
/// tag 类型：basic meminfo（mem_lower/mem_upper，KiB）。
const TAG_BASIC_MEMINFO: u32 = 4;
/// tag 类型：memory map（entry_version + 24 B 条目序列）。
const TAG_MMAP: u32 = 6;
/// 信息块头长（total_size + reserved 双 u32）。
const INFO_HDR: u64 = 8;
/// tag 头长（type + size 双 u32）。
const TAG_HDR: u64 = 8;
/// mmap 条目长（base_addr u64 + length u64 + type u32 + reserved u32）。
const MMAP_ENT: u64 = 24;
/// mmap 条目类型：可用内存（与 MB1 同值域）。
const TYPE_USABLE: u32 = 1;
/// tag 走查防御环（GRUB 默认集 ≤ 12 tag，防御环值翻倍再余）。
const TAG_MAX: u64 = 64;
/// cmdline 读取上界（与 MB1 同谱）。
const CMDLINE_MAX: u64 = 256;

/// tag 走查闭包形态：`f(tag_type, tag_payload_base, tag_size)`，返回
/// false 即终止（防御域）。payload_base = tag 头之后首个字节物理地址。
fn walk_tags(info: u32, mut f: impl FnMut(u32, u64, u64) -> bool) {
    let base = info as u64;
    let total = phys::read_u32(base) as u64;
    if total < INFO_HDR + TAG_HDR {
        return;
    }
    let mut off = INFO_HDR;
    let mut seen = 0u64;
    while off + TAG_HDR <= total && seen < TAG_MAX {
        seen += 1;
        let typ = phys::read_u32(base + off);
        let size = phys::read_u32(base + off + 4) as u64;
        if size < TAG_HDR {
            break; // 防御：tag 长度异常，终止解析
        }
        let payload = base + off + TAG_HDR;
        if !f(typ, payload, size - TAG_HDR) {
            break;
        }
        if typ == TAG_END {
            break;
        }
        off += (size + 7) & !7u64;
    }
}

/// 解析信息块内存面（basic meminfo + mmap 最大可用区——MB1
/// [`crate::multiboot1::summarize`] 同谱同型）。
pub fn summarize(info: u32) -> MemSummary {
    let mut out = MemSummary::default();
    walk_tags(info, |typ, p, sz| {
        match typ {
            TAG_BASIC_MEMINFO => {
                if sz >= 8 {
                    out.lower_kib = phys::read_u32(p);
                    out.upper_kib = phys::read_u32(p + 4);
                }
            }
            TAG_MMAP if sz >= 8 => {
                // payload：entry_size u32（+0）+ entry_version u32（+4），
                // 条目自 +8 起 entry_size 步进（首割揭雷：+4 起步把
                // entry_version 读作 base_addr 低双字——mmap 全空帧分配器
                // NoFramesAvailable 实录随批翻账）。
                let ent_size = phys::read_u32(p) as u64;
                let stride = if ent_size >= MMAP_ENT {
                    ent_size
                } else {
                    MMAP_ENT
                };
                let mut e = 8u64;
                while e + MMAP_ENT <= sz {
                    let addr = phys::read_u64(p + e);
                    let len = phys::read_u64(p + e + 8);
                    let t = phys::read_u32(p + e + 16);
                    if t == TYPE_USABLE && out.largest_usable.is_none_or(|r| len > r.len) {
                        out.largest_usable = Some(Region { start: addr, len });
                    }
                    e += stride;
                }
            }
            _ => {}
        }
        true
    });
    out
}

/// 提取全部可用内存区域（帧分配器输入——MB1
/// [`crate::multiboot1::usable_regions`] 同谱同型，容量上限 32 条）。
pub fn usable_regions(info: u32, out: &mut Vec<Region>) {
    out.clear();
    walk_tags(info, |typ, p, sz| {
        if typ == TAG_MMAP && sz >= 8 {
            let ent_size = phys::read_u32(p) as u64;
            let stride = if ent_size >= MMAP_ENT {
                ent_size
            } else {
                MMAP_ENT
            };
            let mut e = 8u64;
            while e + MMAP_ENT <= sz && out.len() < 32 {
                let addr = phys::read_u64(p + e);
                let len = phys::read_u64(p + e + 8);
                let t = phys::read_u32(p + e + 16);
                if t == TYPE_USABLE && len > 0 {
                    out.push(Region { start: addr, len });
                }
                e += stride;
            }
        }
        true
    });
}

/// 内核引导命令行读出（boot cmdline tag——MB1
/// [`crate::multiboot1::cmdline_bytes`] 同谱同型；NUL 终结逐字节拷入，
/// 返回拷入字节数）。
pub fn cmdline_bytes(info: u32, out: &mut [u8]) -> usize {
    let mut n = 0usize;
    let mut cmd_addr: u64 = 0;
    walk_tags(info, |typ, p, _sz| {
        if typ == TAG_CMDLINE {
            cmd_addr = p;
            return false; // 命中即止
        }
        true
    });
    if cmd_addr == 0 {
        return 0;
    }
    while n < out.len() && (n as u64) < CMDLINE_MAX {
        let b = phys::read_u8(cmd_addr + n as u64);
        if b == 0 {
            break;
        }
        out[n] = b;
        n += 1;
    }
    n
}

/// 第 `index` 个 module 的物理区间 `(start, end)`（module tag 序列第
/// index 项——MB1 [`crate::multiboot1::module_span`] 同谱同型；越界/
/// 零长/超 [`MODULE_MAX_BYTES`] 防御环值 → None）。
pub fn module_span(info: u32, index: u32) -> Option<(u64, u64)> {
    let mut hit: u32 = 0;
    let mut span: Option<(u64, u64)> = None;
    walk_tags(info, |typ, p, sz| {
        if typ == TAG_MODULE && sz >= 8 {
            let start = phys::read_u32(p) as u64;
            let end = phys::read_u32(p + 4) as u64;
            if hit == index {
                if end > start && end - start <= MODULE_MAX_BYTES {
                    span = Some((start, end));
                }
                return false; // 命中即止（越界防御 → None）
            }
            hit += 1;
        }
        true
    });
    span
}

/// 信息块诊断旗（MB2 无 MB1 flags 位域语义——恒 0，日志行如实显形）。
pub fn info_flags(_info: u32) -> u32 {
    0
}
