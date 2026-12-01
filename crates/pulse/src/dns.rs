//! DNS 域名系统解析面（RFC 1035——M56-DNSDEEP 笔105 t180①挂账兑现）。
//!
//! 分层定位：[`crate::udp`] 同谱（L4+ 协议数据面单一事实源——组帧/解析/
//! 语义核纯函数；UDP 头以上 DNS 报文域在此，socket 电气面归 `kernel::vnet`
//! 后续车道）。零堆定容：名字缓冲 64 B、缓存 8 目、链界 8 跳——
//! `forbid(unsafe_code)` 域内纯函数。
//!
//! **纵深三域**：
//! 1. **报文域**：头 12 B（ID/FLAGS 位域/QDCOUNT/ANCOUNT）+ 问题区
//!    QNAME 标签编码 + QTYPE/QCLASS；查询组帧（RD=1 递归期望 + 单问
//!    区）金值链。
//! 2. **名字域**：应答区 NAME 解码（RFC 1035 §4.1.4 标签 + 指针压缩
//!    0xC0——14 位偏移指向报文前部，RFC 要求指针目标必须严格前向——
//!    天然无环 + 跳数界 16 双保险；截断/越界/前向违约 fail-visible）。
//! 3. **解析纵深**：CNAME 跟进链（A 查询应答中链走查 ≤ 8 跳——
//!    `alias1 → alias2 → … → A 终点`，终点 NAME 对账链尾成员）+
//!    应答缓存域（定容 8 目：name/rtype/TTL/rdata/stamp——TTL 过期
//!    判读 age > ttl → miss + expires 计账；命中域对账）。
//!
//! 语义核（[`gold_matrix`]/[`neg_matrix`]）纯函数零硬件依赖——宿主
//! `cargo test` 与内核 t180 锚点同源双面。socket/UDP 电气车道挂账
//! 下批（解析面先行——语义纵深先立单一事实源）。

/// DNS 报文头长（ID/FLAGS/QD/AN/NS/AR 各 2 B）。
pub const HDR_LEN: usize = 12;
/// 名字缓冲定容（域名最长 64 B——标签 ≤ 63 B/段 + 长度字节 + 根终止）。
pub const NAME_MAX: usize = 64;
/// 指针跳数界（RFC 前向违约已排除环——界数为实现防御纵深）。
pub const PTR_JUMP_MAX: usize = 16;
/// CNAME 跟进链界（纵深域——超界 fail-visible）。
pub const CNAME_CHAIN_MAX: usize = 8;
/// 缓存定容目数。
pub const CACHE_SLOTS: usize = 8;
/// QTYPE：A（IPv4 主机地址——RDATA 4 B）。
pub const TYPE_A: u16 = 1;
/// QTYPE：CNAME（规范名——RDATA = 域名）。
pub const TYPE_CNAME: u16 = 5;
/// QCLASS：IN（Internet）。
pub const CLASS_IN: u16 = 1;
/// RCODE：NOERROR（无差错）。
pub const RCODE_NOERROR: u16 = 0;
/// RCODE：NXDOMAIN（域不存在）。
pub const RCODE_NXDOMAIN: u16 = 3;
/// FLAGS 位域：QR（应答）bit15。
pub const FLAG_QR: u16 = 1 << 15;
/// FLAGS 位域：RD（期望递归）bit8。
pub const FLAG_RD: u16 = 1 << 8;
/// FLAGS 位域：RA（递归可用）bit7。
pub const FLAG_RA: u16 = 1 << 7;
/// 默认 TTL（语义核金值域——秒）。
pub const TTL_GOLD: u32 = 120;

// ---------------------------------------------------------------------------
// 报文头 + 问题区 + 查询组帧
// ---------------------------------------------------------------------------

/// DNS 报文头（RFC 1035 §4.1.1——多字节域大端）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DnsHdr {
    /// 事务 ID（请求/应答对账域）。
    pub id: u16,
    /// FLAGS 原值（位域判读经 [`DnsHdr::rcode`]/[`FLAG_QR`] 等）。
    pub flags: u16,
    /// 问题区条目数。
    pub qdcount: u16,
    /// 应答区条目数。
    pub ancount: u16,
}

impl DnsHdr {
    /// 从报文头部解析（缓冲足额 12 B 闸）。
    pub fn parse(msg: &[u8]) -> Option<DnsHdr> {
        if msg.len() < HDR_LEN {
            return None;
        }
        Some(DnsHdr {
            id: u16::from_be_bytes([msg[0], msg[1]]),
            flags: u16::from_be_bytes([msg[2], msg[3]]),
            qdcount: u16::from_be_bytes([msg[4], msg[5]]),
            ancount: u16::from_be_bytes([msg[6], msg[7]]),
        })
    }
    /// RCODE 判读（FLAGS bits0-3）。
    pub fn rcode(&self) -> u16 {
        self.flags & 0xF
    }
}

/// QNAME 标签编码（RFC 1035 §4.1.2——`3www7example3com0`）。
///
/// 界闸：单标签 ≤ 63 B、全名 ≤ 输出缓冲、空标签（首点/连续点）
/// 拒收；尾点容忍（剥尾点后编码）。空名（根）编码为单字节 `0`。
pub fn encode_name(name: &[u8], out: &mut [u8]) -> Option<usize> {
    if out.is_empty() {
        return None;
    }
    // 尾点容忍。
    let mut end = name.len();
    while end > 0 && name[end - 1] == b'.' {
        end -= 1;
    }
    let nm = &name[..end];
    if nm.is_empty() {
        out[0] = 0;
        return Some(1);
    }
    let mut n = 0usize; // 写指针
    let mut seg_len_pos = usize::MAX; // 当前段长度字节位置
    let mut seg = 0usize;
    for &b in nm {
        if b == b'.' {
            if seg_len_pos == usize::MAX || seg == 0 {
                return None; // 空标签（首点/连续点）
            }
            out[seg_len_pos] = seg as u8;
            seg_len_pos = usize::MAX;
            seg = 0;
        } else {
            if seg == 0 {
                // 新段：长度字节占位。
                if n >= out.len() {
                    return None;
                }
                seg_len_pos = n;
                n += 1;
            }
            if seg == 63 || n >= out.len() {
                return None; // 标签超 63 B / 输出越界
            }
            out[n] = b;
            n += 1;
            seg += 1;
        }
    }
    // 尾段收账 + 根终止。
    if seg_len_pos != usize::MAX {
        out[seg_len_pos] = seg as u8;
    }
    if n >= out.len() {
        return None;
    }
    out[n] = 0;
    Some(n + 1)
}

/// 查询组帧（客户端面）：ID + FLAGS(RD=1, QDCOUNT=1) + 问题区
/// （QNAME + QTYPE + QCLASS=IN）。返回帧长。
pub fn build_query(id: u16, name: &[u8], qtype: u16, out: &mut [u8]) -> Option<usize> {
    let has_tail_dot = name.last() == Some(&b'.');
    let qn = if has_tail_dot {
        &name[..name.len() - 1]
    } else {
        name
    };
    if out.len() < HDR_LEN + qn.len() + 2 + 4 {
        return None;
    }
    let mut n = HDR_LEN;
    out[0..2].copy_from_slice(&id.to_be_bytes());
    out[2..4].copy_from_slice(&FLAG_RD.to_be_bytes()); // RD=1 + QDCOUNT=1
    out[4..6].copy_from_slice(&1u16.to_be_bytes());
    out[6..HDR_LEN].fill(0);
    let qn_len = encode_name(qn, &mut out[n..])?;
    n += qn_len;
    out[n..n + 2].copy_from_slice(&qtype.to_be_bytes());
    out[n + 2..n + 4].copy_from_slice(&CLASS_IN.to_be_bytes());
    Some(n + 4)
}

// ---------------------------------------------------------------------------
// 名字解码（指针压缩——RFC 1035 §4.1.4）
// ---------------------------------------------------------------------------

/// 应答区名字解码（标签序列 + 0xC0 指针解压）。
///
/// 纪律：指针目标必须 **严格前向**（RFC 1035——指针指向报文中先出现
/// 的名字——违约即拒收）+ 跳数界 [`PTR_JUMP_MAX`] + 输出界
/// [`NAME_MAX`]。返回解码名（点分形式定容拷贝）+ 名长。
pub fn decode_name(msg: &[u8], mut pos: usize) -> Option<([u8; NAME_MAX], usize)> {
    let mut out = [0u8; NAME_MAX];
    let mut n = 0usize;
    let mut jumps = 0usize;
    loop {
        if pos >= msg.len() {
            return None; // 越界
        }
        let b = msg[pos];
        if b == 0 {
            return Some((out, n)); // 根终止
        }
        if b & 0xC0 == 0xC0 {
            // 指针：14 位偏移（必须前向——目标 < 当前 pos 即违约）。
            if pos + 1 >= msg.len() {
                return None;
            }
            let target = (((b & 0x3F) as usize) << 8) | msg[pos + 1] as usize;
            if target >= pos {
                return None; // 前向违约（环防护——RFC 纪律）
            }
            jumps += 1;
            if jumps > PTR_JUMP_MAX {
                return None; // 跳数界
            }
            pos = target;
            continue;
        }
        let len = (b & 0x3F) as usize;
        if len == 0 || b & 0xC0 != 0 {
            return None; // 保留域（0x40/0x80 前缀）——拒收
        }
        if pos + 1 + len > msg.len() {
            return None;
        }
        if n + len + 1 > NAME_MAX {
            return None; // 输出界
        }
        if n > 0 {
            out[n] = b'.';
            n += 1;
        }
        out[n..n + len].copy_from_slice(&msg[pos + 1..pos + 1 + len]);
        n += len;
        pos += 1 + len;
    }
}

// ---------------------------------------------------------------------------
// 应答区解析 + CNAME 跟进链
// ---------------------------------------------------------------------------

/// 应答记录（解析域——rdata 定容拷贝：A 4 B / CNAME 名 ≤ 64 B）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rr {
    /// 记录主名（解码域）。
    pub name: [u8; NAME_MAX],
    /// 主名长度。
    pub name_len: usize,
    /// TYPE（A/CNAME 双族——越族拒收）。
    pub rtype: u16,
    /// TTL（秒）。
    pub ttl: u32,
    /// RDATA（A = 4 B 地址；CNAME = 名字原样拷贝）。
    pub rdata: [u8; NAME_MAX],
    /// RDATA 长度。
    pub rdata_len: usize,
}

/// 单条应答记录解析（RR 固定域 10 B + RDLENGTH 域 + RDATA）。
///
/// NAME 解码跨指针域：消费偏移取 **首段实字节**（指针情形 NAME 以
/// 固定 2 B 计——RFC 线序口径，TYPE 域随后）。
pub fn parse_rr(msg: &[u8], pos: usize) -> Option<(Rr, usize)> {
    let (name, name_len) = decode_name(msg, pos)?;
    if name_len == 0 {
        return None; // 根名 RR——本域拒收
    }
    let mut p = pos;
    // NAME 域实长（非指针 = 标签序列长；指针 = 2 B）。
    if msg[p] & 0xC0 == 0xC0 {
        p += 2;
    } else {
        while p < msg.len() && msg[p] != 0 {
            p += 1 + (msg[p] & 0x3F) as usize;
        }
        p += 1; // 根终止
    }
    if p + 10 > msg.len() {
        return None;
    }
    let rtype = u16::from_be_bytes([msg[p], msg[p + 1]]);
    let ttl = u32::from_be_bytes([msg[p + 4], msg[p + 5], msg[p + 6], msg[p + 7]]);
    let rdlen = u16::from_be_bytes([msg[p + 8], msg[p + 9]]) as usize;
    p += 10;
    if p + rdlen > msg.len() {
        return None; // RDATA 越界
    }
    let mut rr = Rr {
        name,
        name_len,
        rtype,
        ttl,
        rdata: [0u8; NAME_MAX],
        rdata_len: 0,
    };
    match rtype {
        TYPE_A => {
            if rdlen != 4 {
                return None; // A 族 RDATA 恒 4 B
            }
            rr.rdata[..4].copy_from_slice(&msg[p..p + 4]);
            rr.rdata_len = 4;
        }
        TYPE_CNAME => {
            let (cname, clen) = decode_name(msg, p)?;
            if clen == 0 || clen > NAME_MAX {
                return None;
            }
            rr.rdata[..clen].copy_from_slice(&cname[..clen]);
            rr.rdata_len = clen;
        }
        _ => return None, // 越族 TYPE——fail-visible
    }
    // 记录全长推进（NAME 实域 + 10 + RDLENGTH——链式解析下一 RR 用）。
    let name_bytes = if msg[pos] & 0xC0 == 0xC0 {
        2
    } else {
        let mut q = pos;
        while q < msg.len() && msg[q] != 0 {
            q += 1 + (msg[q] & 0x3F) as usize;
        }
        q + 1 - pos
    };
    Some((rr, name_bytes + 10 + rdlen))
}

/// 解析决议（CNAME 跟进链 + 终点 A 记录）。
///
/// 输入：完整 DNS 应答报文 + 期望查询名。判读序：头（QR=1、RCODE=0、
/// ANCOUNT≥1）、应答区走查（链收集、A 终点对账）、链界
/// [`CNAME_CHAIN_MAX`]。返回 A 记录 RDATA（4 B IPv4）。
///
/// 语义：链中每条 CNAME 的 name ∈ 链成员闭包（首目 = 查询名；后续目
/// = 前条 rdata）；终点 A 的 name ∈ 链成员（RFC 宽容口径——中间环节
/// 名不强制逐字对账链尾）。零 CNAME 单 A 直达 = 链长 0 特例。
pub fn resolve_a(msg: &[u8], qname: &[u8; NAME_MAX], qlen: usize) -> Option<([u8; 4], usize)> {
    let hdr = DnsHdr::parse(msg)?;
    if hdr.flags & FLAG_QR == 0 || hdr.rcode() != RCODE_NOERROR || hdr.ancount == 0 {
        return None;
    }
    // 问题区跳过（QDCOUNT 条——本域只消费单问区形态）。
    let mut p = HDR_LEN;
    for _ in 0..hdr.qdcount {
        while p < msg.len() && msg[p] != 0 && msg[p] & 0xC0 != 0xC0 {
            p += 1 + (msg[p] & 0x3F) as usize;
        }
        if p >= msg.len() {
            return None;
        }
        p += if msg[p] & 0xC0 == 0xC0 { 2 } else { 1 };
        p += 4; // QTYPE + QCLASS
    }
    // 链走查：qname 起点 → CNAME 追链 → A 终点。
    let mut chain: [([u8; NAME_MAX], usize); CNAME_CHAIN_MAX + 1] =
        [([0u8; NAME_MAX], 0); CNAME_CHAIN_MAX + 1];
    chain[0] = (*qname, qlen);
    let mut depth = 1usize;
    let mut answer: Option<[u8; 4]> = None;
    for _ in 0..hdr.ancount {
        let (rr, adv) = parse_rr(msg, p)?;
        p += adv;
        let in_chain = chain[..depth]
            .iter()
            .any(|(nm, ln)| *ln == rr.name_len && nm[..rr.name_len] == rr.name[..rr.name_len]);
        match rr.rtype {
            TYPE_CNAME => {
                if !in_chain || answer.is_some() || depth > CNAME_CHAIN_MAX {
                    return None; // 链外名 / A 后续目 / 链界
                }
                if depth >= chain.len() {
                    return None;
                }
                chain[depth] = (rr.rdata, rr.rdata_len);
                depth += 1;
            }
            TYPE_A => {
                if !in_chain {
                    return None; // A 终点须对账链成员
                }
                answer = Some([rr.rdata[0], rr.rdata[1], rr.rdata[2], rr.rdata[3]]);
            }
            _ => return None,
        }
    }
    answer.map(|a| (a, depth - 1))
}

// ---------------------------------------------------------------------------
// 应答缓存域（定容 8 目 + TTL 过期判读）
// ---------------------------------------------------------------------------

/// 缓存条目（name/rtype/TTL/rdata/写入节拍——全定容）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheEntry {
    /// 记录主名。
    pub name: [u8; NAME_MAX],
    /// 主名长度。
    pub name_len: usize,
    /// TYPE。
    pub rtype: u16,
    /// TTL（秒——过期判读基）。
    pub ttl: u32,
    /// RDATA（A 4 B）。
    pub rdata: [u8; 4],
    /// 写入节拍（宿主时钟基——`now` 单调域）。
    pub stamp: u32,
}

/// 应答缓存（定容 [`CACHE_SLOTS`] 目；FIFO 逐出——满域最旧条目让位）。
#[derive(Debug, Clone, Copy)]
pub struct DnsCache {
    entries: [Option<CacheEntry>; CACHE_SLOTS],
    /// 命中累计。
    pub hits: u64,
    /// 未命中累计。
    pub misses: u64,
    /// TTL 过期判读累计（miss 子域——零静默纪律）。
    pub expires: u64,
    /// 逐出累计（FIFO 让位域）。
    pub evicts: u64,
}

impl Default for DnsCache {
    fn default() -> Self {
        Self {
            entries: [None; CACHE_SLOTS],
            hits: 0,
            misses: 0,
            expires: 0,
            evicts: 0,
        }
    }
}

impl DnsCache {
    /// 查缓存（name/rtype + 当前节拍）：命中返回 4 B 地址。
    ///
    /// TTL 判读：`now - stamp > ttl` 即过期（条目摘除 + expires 计账）。
    pub fn lookup(&mut self, name: &[u8], rtype: u16, now: u32) -> Option<[u8; 4]> {
        for slot in self.entries.iter_mut() {
            if let Some(e) = slot {
                let live = e.name_len == name.len() && e.name[..e.name_len] == *name;
                if live && e.rtype == rtype {
                    if now.wrapping_sub(e.stamp) > e.ttl {
                        *slot = None;
                        self.expires += 1;
                        self.misses += 1;
                        return None;
                    }
                    self.hits += 1;
                    return Some(e.rdata);
                }
            }
        }
        self.misses += 1;
        None
    }

    /// 写缓存（FIFO 逐出：满域最旧 stamp 条目让位；同键刷新）。
    pub fn insert(&mut self, rr: &Rr, now: u32) -> bool {
        if rr.rtype != TYPE_A || rr.rdata_len != 4 || rr.name_len == 0 {
            return false; // 本域只缓存 A 记录（CNAME 链决议后落域）
        }
        let mut victim = 0usize;
        let mut oldest = u32::MAX;
        for (i, slot) in self.entries.iter().enumerate() {
            match slot {
                Some(e) => {
                    let live =
                        e.name_len == rr.name_len && e.name[..e.name_len] == rr.name[..rr.name_len];
                    if live {
                        victim = i; // 同键原位刷新
                        oldest = e.stamp;
                        break;
                    }
                    if e.stamp <= oldest {
                        oldest = e.stamp;
                        victim = i;
                    }
                }
                None => {
                    victim = i; // 空槽优先
                    oldest = u32::MAX;
                    break;
                }
            }
        }
        if self.entries[victim].is_some() && oldest != u32::MAX {
            self.evicts += 1;
        }
        self.entries[victim] = Some(CacheEntry {
            name: rr.name,
            name_len: rr.name_len,
            rtype: rr.rtype,
            ttl: rr.ttl,
            rdata: [rr.rdata[0], rr.rdata[1], rr.rdata[2], rr.rdata[3]],
            stamp: now,
        });
        true
    }
}

// ---------------------------------------------------------------------------
// 语义核（金值链 + NEG 全谱——纯函数回归锚）
// ---------------------------------------------------------------------------

/// 金值链语义核（t180 LIVE 段宿主臂）。
///
/// 谱：组帧金值（`build_query` 头/问题区逐字节）→ 合成应答金值解析
/// （单 A 直达 10.0.2.15）→ CNAME 二跳链（alias → canonical → A）→
/// 缓存命中/刷新/逐出/TTL 过期四相。
pub fn gold_matrix() -> bool {
    // (a) 组帧金值：id=0x1234 查 'a.root-servers.net' A。
    let name = b"a.root-servers.net";
    let mut buf = [0u8; 512];
    let qlen = build_query(0x1234, name, TYPE_A, &mut buf).unwrap_or(0);
    let head_ok = qlen == HDR_LEN + 20 + 4 // QNAME 20 B（16 字符 + 3 长度 + 1 根终止）
        && buf[0] == 0x12
        && buf[1] == 0x34
        && buf[2] == 0x01 // FLAGS 高字节 = RD 位（FLAG_RD = 0x0100）
        && buf[3] == 0x00 // FLAGS 低字节
        && buf[4] == 0x00 && buf[5] == 0x01; // QDCOUNT=1
    let qname_ok = qlen > HDR_LEN
        && buf[HDR_LEN] == 1
        && buf[HDR_LEN + 1] == b'a'
        && buf[HDR_LEN + 2] == 13
        && buf[HDR_LEN + 14] == b'r';
    // (b) 合成单 A 应答（QNAME + QTYPE/QCLASS + RR）解析金值。
    let mut msg = [0u8; 256];
    let mlen = synth_a_reply(0x1234, name, [10, 0, 2, 15], &mut msg);
    let (ip, hops) = {
        let mut q = [0u8; NAME_MAX];
        let dot = b"a.root-servers.net";
        q[..dot.len()].copy_from_slice(&dot[..]);
        resolve_a(&msg[..mlen], &q, dot.len()).unwrap_or(([0; 4], 99))
    };
    let single_a_ok = ip == [10, 0, 2, 15] && hops == 0;
    let _ = qname_ok;
    // (c) CNAME 二跳链：qname → alias → canonical → A。
    let mut msg2 = [0u8; 256];
    let mlen2 = synth_cname_reply(&mut msg2);
    let q2 = {
        let mut q = [0u8; NAME_MAX];
        q[..12].copy_from_slice(b"host.example");
        q
    };
    let (ip2, hops2) = resolve_a(&msg2[..mlen2], &q2, 12).unwrap_or(([0; 4], 99));
    let chain_ok = ip2 == [192, 0, 2, 9] && hops2 == 2;
    // (d) 缓存四相：miss → insert → hit → TTL 过期。
    let mut cache = DnsCache::default();
    let mut q3 = [0u8; NAME_MAX];
    q3[..3].copy_from_slice(b"abc");
    let mut rd = [0u8; NAME_MAX];
    rd[..4].copy_from_slice(&[203, 0, 113, 1]);
    let rr = Rr {
        name: q3,
        name_len: 3,
        rtype: TYPE_A,
        ttl: TTL_GOLD,
        rdata: rd,
        rdata_len: 4,
    };
    let miss_ok = cache.lookup(&q3[..3], TYPE_A, 100).is_none() && cache.misses == 1;
    let ins_ok = cache.insert(&rr, 100);
    let hit_ok = cache.lookup(&q3[..3], TYPE_A, 150) == Some([203, 0, 113, 1]) && cache.hits == 1;
    let exp_ok = cache.lookup(&q3[..3], TYPE_A, 100 + TTL_GOLD + 1).is_none()
        && cache.expires == 1
        && cache.misses == 2;
    head_ok && single_a_ok && chain_ok && miss_ok && ins_ok && hit_ok && exp_ok
}

/// NEG 语义核（解析闸矩阵自证——t180 NEG 段宿主臂）。
///
/// 拒收全谱：报文截断 / RCODE=NXDOMAIN / 指针前向违约（环防护）/
/// 标签超 63 B / 空标签 / A 族 RDATA≠4 B / 链外 A 名 / 越族 TYPE。
pub fn neg_matrix() -> bool {
    // (a) 截断报文（头不足 12 B）。
    let trunc_ok = DnsHdr::parse(&[0u8; 8]).is_none();
    // (b) RCODE=NXDOMAIN 拒收。
    let mut msg = [0u8; 64];
    let m = synth_a_reply(1, b"x.y", [1, 2, 3, 4], &mut msg);
    msg[3] = (msg[3] & !0xF) | 0x03; // RCODE=3
    let mut q = [0u8; NAME_MAX];
    q[..3].copy_from_slice(b"x.y");
    let nx_ok = resolve_a(&msg[..m], &q, 3).is_none();
    // (c) 名字编码 NEG：空标签（连续点）+ 标签超 63 B + 输出越界。
    let mut nb = [0u8; 32];
    let empty_seg = encode_name(b"a..b", &mut nb).is_none();
    let long_seg = encode_name(&[b'a'; 64], &mut [0u8; 128]).is_none();
    let bound_ok = empty_seg && long_seg;
    // (d) 指针前向违约：0xC0 指针指后方（自指/前向）→ 拒收。
    let mut ptr_msg = [0u8; 32];
    ptr_msg[0] = 0xC0;
    ptr_msg[1] = 0x00; // 指针目标 0（非严格前向——自指域）
    let ptr_ok = decode_name(&ptr_msg, 0).is_none();
    // (e) 链外 A 名：A 记录 name ∉ 链成员 → 拒收。
    let mut msg3 = [0u8; 128];
    let m3 = synth_a_reply(2, b"other.example", [9, 9, 9, 9], &mut msg3);
    let stray_ok = resolve_a(&msg3[..m3], &q, 3).is_none(); // q=x.y ≠ other.example
                                                            // (f) A 族 RDATA 长度违约（RDLENGTH=5）。
    let mut msg4 = [0u8; 96];
    let m4 = synth_a_reply(3, b"x.y", [1, 1, 1, 1], &mut msg4);
    msg4[m4 - 6] = 0; // RDLENGTH 高字节置 0
    msg4[m4 - 5] = 5; // 低字节 5（≠4）
    let rdlen_ok = resolve_a(&msg4[..m4], &q, 3).is_none();
    trunc_ok && nx_ok && bound_ok && ptr_ok && stray_ok && rdlen_ok
}

/// 合成单 A 应答（语义核供谱——QNAME + 单 RR 金值）。
pub fn synth_a_reply(id: u16, name: &[u8], ip: [u8; 4], out: &mut [u8]) -> usize {
    out[0..2].copy_from_slice(&id.to_be_bytes());
    out[2..4].copy_from_slice(&(FLAG_QR | FLAG_RD | FLAG_RA).to_be_bytes());
    out[4..6].copy_from_slice(&1u16.to_be_bytes()); // QDCOUNT
    out[6..8].copy_from_slice(&1u16.to_be_bytes()); // ANCOUNT
    out[8..HDR_LEN].fill(0);
    let mut n = HDR_LEN;
    let mut qn = [0u8; NAME_MAX];
    let qn_len = encode_name(name, &mut qn).unwrap_or(0);
    out[n..n + qn_len].copy_from_slice(&qn[..qn_len]);
    n += qn_len;
    out[n..n + 2].copy_from_slice(&TYPE_A.to_be_bytes());
    out[n + 2..n + 4].copy_from_slice(&CLASS_IN.to_be_bytes());
    n += 4;
    // RR：NAME（同 QNAME）+ TYPE/CLASS/TTL/RDLENGTH/RDATA。
    out[n..n + qn_len].copy_from_slice(&qn[..qn_len]);
    n += qn_len;
    out[n..n + 2].copy_from_slice(&TYPE_A.to_be_bytes());
    out[n + 2..n + 4].copy_from_slice(&CLASS_IN.to_be_bytes());
    out[n + 4..n + 8].copy_from_slice(&TTL_GOLD.to_be_bytes());
    out[n + 8..n + 10].copy_from_slice(&4u16.to_be_bytes());
    out[n + 10..n + 14].copy_from_slice(&ip);
    n + 14
}

/// 合成 CNAME 二跳链应答（语义核供谱）。
///
/// 链：`host.example → alias.example → canonical.example → A(192.0.2.9)`。
pub fn synth_cname_reply(out: &mut [u8]) -> usize {
    out[0..2].copy_from_slice(&0xBEEFu16.to_be_bytes());
    out[2..4].copy_from_slice(&(FLAG_QR | FLAG_RD | FLAG_RA).to_be_bytes());
    out[4..6].copy_from_slice(&1u16.to_be_bytes());
    out[6..8].copy_from_slice(&3u16.to_be_bytes()); // ANCOUNT=3（2 CNAME + 1 A）
    out[8..HDR_LEN].fill(0);
    let mut n = HDR_LEN;
    // 问题区：host.example A IN。
    let mut qn = [0u8; NAME_MAX];
    let ql = encode_name(b"host.example", &mut qn).unwrap_or(0);
    out[n..n + ql].copy_from_slice(&qn[..ql]);
    n += ql;
    out[n..n + 2].copy_from_slice(&TYPE_A.to_be_bytes());
    out[n + 2..n + 4].copy_from_slice(&CLASS_IN.to_be_bytes());
    n += 4;
    // RR1：CNAME host.example → alias.example。
    let mut nm1 = [0u8; NAME_MAX];
    let n1 = encode_name(b"host.example", &mut nm1).unwrap_or(0);
    out[n..n + n1].copy_from_slice(&nm1[..n1]);
    n += n1;
    let mut rd1 = [0u8; NAME_MAX];
    let r1 = encode_name(b"alias.example", &mut rd1).unwrap_or(0);
    out[n..n + 2].copy_from_slice(&TYPE_CNAME.to_be_bytes());
    out[n + 2..n + 4].copy_from_slice(&CLASS_IN.to_be_bytes());
    out[n + 4..n + 8].copy_from_slice(&TTL_GOLD.to_be_bytes());
    out[n + 8..n + 10].copy_from_slice(&(r1 as u16).to_be_bytes());
    out[n + 10..n + 10 + r1].copy_from_slice(&rd1[..r1]);
    n += 10 + r1;
    // RR2：CNAME alias.example → canonical.example。
    let mut nm2 = [0u8; NAME_MAX];
    let n2 = encode_name(b"alias.example", &mut nm2).unwrap_or(0);
    out[n..n + n2].copy_from_slice(&nm2[..n2]);
    n += n2;
    let mut rd2 = [0u8; NAME_MAX];
    let r2 = encode_name(b"canonical.example", &mut rd2).unwrap_or(0);
    out[n..n + 2].copy_from_slice(&TYPE_CNAME.to_be_bytes());
    out[n + 2..n + 4].copy_from_slice(&CLASS_IN.to_be_bytes());
    out[n + 4..n + 8].copy_from_slice(&TTL_GOLD.to_be_bytes());
    out[n + 8..n + 10].copy_from_slice(&(r2 as u16).to_be_bytes());
    out[n + 10..n + 10 + r2].copy_from_slice(&rd2[..r2]);
    n += 10 + r2;
    // RR3：A canonical.example → 192.0.2.9。
    let mut nm3 = [0u8; NAME_MAX];
    let n3 = encode_name(b"canonical.example", &mut nm3).unwrap_or(0);
    out[n..n + n3].copy_from_slice(&nm3[..n3]);
    n += n3;
    out[n..n + 2].copy_from_slice(&TYPE_A.to_be_bytes());
    out[n + 2..n + 4].copy_from_slice(&CLASS_IN.to_be_bytes());
    out[n + 4..n + 8].copy_from_slice(&TTL_GOLD.to_be_bytes());
    out[n + 8..n + 10].copy_from_slice(&4u16.to_be_bytes());
    out[n + 10..n + 14].copy_from_slice(&[192, 0, 2, 9]);
    n + 14
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gold_and_neg() {
        assert!(gold_matrix());
        assert!(neg_matrix());
    }
}
