//! M83-RTL8152DP 笔1：RTL8152 USB 网卡**数据面**（承用户令「RTL8152
//! 数据面（rx 聚合与 pulse 接线），要求可正常通过浏览器访问网址」）。
//!
//! 谱系定位：M82-HWFIX 硬件批 c（xhci::rtl8152_attach——识别/端点装配/
//! MAC 读回）为枚举基座；本模块 = 第二层（以太网协议面——r8152.c
//! v1.07.0 数据面同源纪实）：①RX 聚合解析（rx_bottom 1640-1700 实录——
//! 24 B rx_desc + 对齐 8 步进 + CRC 剥除）②TX 聚合构建（r8152_tx_agg
//! 1515-1600 实录——8 B tx_desc FS|LS + 对齐 4）③up 序列（r8152b_exit_
//! oob 2350-2428 + r8153_first_init 2565-2640 + rtl_enable 2038-2051
//! ——OOB 退出/FIFO 阈值/RMS/TCR0/RE|TE 使能/MAC 落盘）④OCP 访问器
//! （ocp_read/write_byte/word 803-880 实录——4 B 对齐 dword + 位移 +
//! 字节使能 0x11/0x33/0xFF）。
//!
//! 帧级接线（pulse/e1k 栈承载——浏览器车道）：[`crate::e1k`] 的
//! tx_frame/rx_frame/mac 三门面经 [`NicPort`] 分流——RTL8152 up 即接管
//! 全栈帧面（ARP/DHCP/ICMP/TCP/pulse/ConnTable/inet_fetch_http_body →
//! 浏览器 browser_fetch 零改动承载）；e1k 缺省域零扰（QEMU e1000 拓扑
//! 维持——S8 T253 浏览器车道字节谱不变）。
//!
//! 传输层：[`crate::xhci`] 的 bulk EP1 IN/EP2 OUT 环 + OCP 控制传输门面
//! （[`crate::xhci::rtl8152_bulk_rx`] / [`crate::xhci::rtl8152_bulk_tx`]
//! / [`crate::xhci::rtl8152_ocp_read`] / [`crate::xhci::rtl8152_ocp_write`]）
//! ——协议面与 USB 传输面职责分层（e1k/vnet 同谱）。
//!
//! QEMU 域判读：QEMU 无 rtl8152 仿真器件——live 域 absent（soft 退让，
//! [`NicPort`] 恒 E1k）；真机域 rtl8152_attach 兑现即 up 序列武装 +
//! 帧级接管。PHY（MDIO 自协商）与 RXDY 门控两域挂账（v0 轮询模型——
//! 中断/门控零消费；PHY 自协商随 PHY 批次）。

use alloc::boxed::Box;

// ---------------------------------------------------------------------------
// r8152.c 数据面常量（v1.07.0 逐值纪实）
// ---------------------------------------------------------------------------

/// rx_desc 定长（opts1..opts6 六 dword——r8152.c struct rx_desc）。
pub const RX_DESC_LEN: usize = 24;
/// tx_desc 定长（opts1/opts2 双 dword——r8152.c struct tx_desc）。
pub const TX_DESC_LEN: usize = 8;
/// rx_desc opts1 长度域掩码（RX_LEN_MASK）。
pub const RX_LEN_MASK: u32 = 0x7FFF;
/// tx_desc opts1 首段旗（TX_FS）。
pub const TX_FS: u32 = 1 << 31;
/// tx_desc opts1 末段旗（TX_LS）。
pub const TX_LS: u32 = 1 << 30;
/// 帧尾 CRC 定长（CRC_SIZE——rx 聚合长度域含 CRC，载荷剥除）。
pub const CRC_SIZE: usize = 4;
/// 最小以太帧长（ETH_ZLEN——聚合解析短包截断判据）。
pub const ETH_ZLEN: usize = 60;
/// RX 聚合步进对齐（RX_ALIGN）。
pub const RX_ALIGN: usize = 8;
/// TX 聚合步进对齐（TX_ALIGN）。
pub const TX_ALIGN: usize = 4;
/// 聚合缓冲定容（agg_buf_sz 16384——RX URB 域；TX v0 单帧 URB）。
pub const AGG_BUF_SZ: usize = 16384;
/// 单帧载荷上限（VLAN_ETH_FRAME_LEN + VLAN_HLEN = RTL8152_RMS 1522）。
pub const RTL8152_RMS: u16 = 1522;
/// rx 队列深度（单 URB 多包域——16 KiB/60 B 最坏 ~273 包理论上界，
/// 实践定容 8 槽 fail-cosmetic 溢出丢帧记账）。
pub const RX_Q_LEN: usize = 8;
/// 队列帧容（RMS + 余量）。
pub const RX_Q_FRAME: usize = 1536;

/// TX 单帧布局编译期锚（tx_desc 8 B 为 TX_ALIGN 4 倍数——单帧 URB 首描述
/// 符即对齐位，多包聚合步进域随数据面纵深批次）。
const _: () = assert!(TX_DESC_LEN.is_multiple_of(TX_ALIGN));

// 寄存器（PLA/USB 域——M82-HWFIX 硬件批 c 识别域常量复用 + 数据面扩展）。
/// PLA 命令寄存器（CR_RST/RE/TE）。
pub const PLA_CR: u16 = 0xE813;
/// PLA 配置寄存器写使能（CRWECR_NORAML=0）。
pub const PLA_CRWECR: u16 = 0xE81C;
/// PLA OOB 控制寄存器（NOW_IS_OOB/LINK_LIST_READY）。
pub const PLA_OOB_CTRL: u16 = 0xE84F;
/// PLA 链路列表状态 7（MCU_BORW_EN/RE_INIT_LL）。
pub const PLA_SFF_STS_7: u16 = 0xE8DE;
/// PLA 接收共享 FIFO 阈值 0/1/2。
pub const PLA_RXFIFO_CTRL0: u16 = 0xC0A0;
pub const PLA_RXFIFO_CTRL1: u16 = 0xC0A4;
pub const PLA_RXFIFO_CTRL2: u16 = 0xC0A8;
/// PLA 发送共享 FIFO 阈值。
pub const PLA_TXFIFO_CTRL: u16 = 0xE618;
/// USB TX 聚合阈值寄存器（USB_TX_AGG）。
pub const USB_TX_AGG: u16 = 0xD40A;
/// USB RX 缓冲阈值（USB_RX_BUF_TH）。
pub const USB_RX_BUF_TH: u16 = 0xD40C;
/// USB TX DMA 配置（USB_TX_DMA）。
pub const USB_TX_DMA: u16 = 0xD434;
/// PLA 接收最大尺寸（PLA_RMS）。
pub const PLA_RMS: u16 = 0xC016;
/// PLA 发送配置 0（TCR0_AUTO_FIFO）。
pub const PLA_TCR0: u16 = 0xE610;
/// USB USB 控制寄存器（RX_AGG_DISABLE——8153 first_init 域）。
pub const USB_USB_CTRL: u16 = 0xD406;

// 位值（r8152.c 宏域）。
/// CR 复位（CR_RST 0x10）。
pub const CR_RST: u8 = 0x10;
/// CR 接收使能（CR_RE 0x08）。
pub const CR_RE: u8 = 0x08;
/// CR 发送使能（CR_TE 0x04）。
pub const CR_TE: u8 = 0x04;
/// OOB 域旗（NOW_IS_OOB 0x80）。
pub const NOW_IS_OOB: u8 = 0x80;
/// 链路列表就绪（LINK_LIST_READY 0x02）。
pub const LINK_LIST_READY: u8 = 0x02;
/// 链路重初始化（RE_INIT_LL 0x8000）。
pub const RE_INIT_LL: u16 = 0x8000;
/// MCU BORW 使能（MCU_BORW_EN 0x4000）。
pub const MCU_BORW_EN: u16 = 0x4000;
/// TX 聚合最大阈值（TX_AGG_MAX_THRESHOLD 3）。
pub const TX_AGG_MAX_THRESHOLD: u8 = 3;
/// RX 缓冲阈值高速谱（RX_THR_HIGH 0x7a120180）。
pub const RX_THR_HIGH: u32 = 0x7A12_0180;
/// 测试模式禁用（TEST_MODE_DISABLE 0x1）。
pub const TEST_MODE_DISABLE: u32 = 0x1;
/// TX 尺寸调整 1（TX_SIZE_ADJUST1 0x100）。
pub const TX_SIZE_ADJUST1: u32 = 0x100;
/// RX FIFO 阈值常态/高速谱。
pub const RXFIFO_THR1_NORMAL: u32 = 0x0008_0002;
pub const RXFIFO_THR2_HIGH: u32 = 0x0000_0038;
pub const RXFIFO_THR3_HIGH: u32 = 0x0000_0048;
/// TX FIFO 阈值常态谱。
pub const TXFIFO_THR_NORMAL: u32 = 0x0040_0008;
/// TCR0 自动 FIFO（TCR0_AUTO_FIFO 0x0080）。
pub const TCR0_AUTO_FIFO: u16 = 0x0080;
/// USB_USB_CTRL RX 聚合禁用位（RX_AGG_DISABLE 0x0010）。
pub const RX_AGG_DISABLE: u16 = 0x0010;
/// PLA_RCR 接受所有位域（RCR_ACPT_ALL = AAP|APM|AM|AB = 0x0F）。
pub const RCR_ACPT_ALL: u32 = 0x0F;
/// 字节使能：单字节（BYTE_EN_BYTE 0x11）。
pub const BYTE_EN_BYTE: u16 = 0x11;
/// 字节使能：双字节（BYTE_EN_WORD 0x33）。
pub const BYTE_EN_WORD: u16 = 0x33;
/// 字节使能：全双字（BYTE_EN_DWORD 0xFF——硬件批 c 同值复用）。
pub const BYTE_EN_DWORD: u16 = 0xFF;

// PHY/MDIO 域（M83-RTL8152DP 笔3——r8152.c ocp_reg_read/write 878-912 +
// mmd_indirect 3008-3013 + set_speed 2700-2795 + rtl8152_get_speed 1960
// + intr_callback 1120-1165 实录；MII 常量 = linux/mii.h 标准值）。
/// PLA GPHY 基址寄存器（ocp_reg 域基址切换——addr & 0xF000 写入）。
pub const PLA_OCP_GPHY_BASE: u16 = 0xE86C;
/// OCP MII 基址（MDIO 寄存器 → OCP 地址 = BASE + reg × 2）。
pub const OCP_BASE_MII: u16 = 0xA400;
/// OCP EEE 地址寄存器（MMD 间接寻址——FUN_ADDR|dev / FUN_DATA|dev）。
pub const OCP_EEE_AR: u16 = 0xA41A;
/// OCP EEE 数据寄存器（MMD 间接数据窗）。
pub const OCP_EEE_DATA: u16 = 0xA41C;
/// MMD 寻址相（FUN_ADDR 0x0000）。
pub const FUN_ADDR: u16 = 0x0000;
/// MMD 数据相（FUN_DATA 0x4000）。
pub const FUN_DATA: u16 = 0x4000;
/// PLA PHY 状态寄存器（rtl8152_get_speed——LINK_STATUS/速度位域）。
pub const PLA_PHYSTATUS: u16 = 0xE908;
/// 中断端点链路变更位（INTR_LINK 0x0004——le16 d[0]）。
pub const INTR_LINK: u16 = 0x0004;
/// PHYSTATUS 链路在位（LINK_STATUS 0x02）。
pub const LINK_STATUS: u8 = 0x02;
/// PHYSTATUS 10 Mbps（_10bps 0x04）。
pub const SPEED_10: u8 = 0x04;
/// PHYSTATUS 100 Mbps（_100bps 0x08）。
pub const SPEED_100: u8 = 0x08;
/// PHYSTATUS 1000 Mbps（_1000bps 0x10）。
pub const SPEED_1000: u8 = 0x10;
/// MII BMCR 寄存器号。
pub const MII_BMCR: u16 = 0;
/// MII 广告寄存器号。
pub const MII_ADVERTISE: u16 = 4;
/// MII 千兆控制寄存器号。
pub const MII_CTRL1000: u16 = 9;
/// BMCR 复位（0x8000）。
pub const BMCR_RESET: u16 = 0x8000;
/// BMCR 100 Mbps（0x2000）。
pub const BMCR_SPEED100: u16 = 0x2000;
/// BMCR 自协商使能（0x1000）。
pub const BMCR_ANENABLE: u16 = 0x1000;
/// BMCR 掉电（0x0800——r8152b_hw_phy_cfg 清位域）。
pub const BMCR_PDOWN: u16 = 0x0800;
/// BMCR 自协商重启（0x0200）。
pub const BMCR_ANRESTART: u16 = 0x0200;
/// 广告 10 半双工（0x0020）。
pub const ADVERTISE_10HALF: u16 = 0x0020;
/// 广告 10 全双工（0x0040）。
pub const ADVERTISE_10FULL: u16 = 0x0040;
/// 广告 100 半双工（0x0080）。
pub const ADVERTISE_100HALF: u16 = 0x0080;
/// 广告 100 全双工（0x0100）。
pub const ADVERTISE_100FULL: u16 = 0x0100;
/// 广告 1000 半双工（0x0100——CTRL1000 域）。
pub const ADVERTISE_1000HALF: u16 = 0x0100;
/// 广告 1000 全双工（0x0200——CTRL1000 域）。
pub const ADVERTISE_1000FULL: u16 = 0x0200;
/// tx_desc opts1 长度域上限（TX_LEN_MAX 0x3FFFF——器件侧解包掩码）。
pub const TX_LEN_MAX: u32 = 0x3FFFF;
/// 10/100 全四相广告掩码（ADVERTISE 10HALF|10FULL|100HALF|100FULL）。
pub const ADVERTISE_10_100_ALL: u16 =
    ADVERTISE_10HALF | ADVERTISE_10FULL | ADVERTISE_100HALF | ADVERTISE_100FULL;
/// TX 聚合队列深度（突发聚合域——定容 8 槽）。
pub const TX_Q_LEN: usize = 8;
/// TX 聚合冲刷字节阈（单 URB 4 KiB 帧界保守阈——bulk 单帧域）。
pub const TX_FLUSH_BYTES: usize = 3072;
/// 中断端点报告定长（INTBUFSIZE 2）。
pub const INTR_LEN: usize = 2;
/// USB RX 缓冲阈值高速谱（r8153_set_rx_agg——1000 Mbps 非 super 域同
/// RX_THR_HIGH；EARLY_AGG_HIGH 0x0e837a12）。
pub const EARLY_AGG_HIGH: u32 = 0x0E83_7A12;
/// USB RX 早期聚合寄存器（USB_RX_EARLY_AGG 0xd42c）。
pub const USB_RX_EARLY_AGG: u16 = 0xD42C;

// 完整 PHY 补丁表常量（**M83-RTL8152DP 笔4**——r8153_hw_phy_cfg 2481-
// 2522 逐行转写）。
/// OCP ADC 配置（OCP_ADC_CFG 0xbc06）。
pub const OCP_ADC_CFG: u16 = 0xBC06;
/// OCP EEE 配置（OCP_EEE_CFG 0xa432——RTL_VER_03 门控域）。
pub const OCP_EEE_CFG: u16 = 0xA432;
/// OCP 电源配置（OCP_POWER_CFG 0xa430）。
pub const OCP_POWER_CFG: u16 = 0xA430;
/// OCP 降速配置（OCP_DOWN_SPEED 0xa442）。
pub const OCP_DOWN_SPEED: u16 = 0xA442;
/// OCP SRAM 地址寄存器（OCP_SRAM_ADDR 0xa436）。
pub const OCP_SRAM_ADDR: u16 = 0xA436;
/// OCP SRAM 数据寄存器（OCP_SRAM_DATA 0xa438）。
pub const OCP_SRAM_DATA: u16 = 0xA438;
/// SRAM 阻抗单元（SRAM_IMPEDANCE 0x8084）。
pub const SRAM_IMPEDANCE: u16 = 0x8084;
/// SRAM LPF 配置单元（SRAM_LPF_CFG 0x8012）。
pub const SRAM_LPF_CFG: u16 = 0x8012;
/// SRAM 10M 幅度 1/2（SRAM_10M_AMP1 0x8080 / AMP2 0x8082）。
pub const SRAM_10M_AMP1: u16 = 0x8080;
pub const SRAM_10M_AMP2: u16 = 0x8082;
/// PLA PHY 电源（PLA_PHY_PWR 0xe84c）。
pub const PLA_PHY_PWR: u16 = 0xE84C;
/// CKADSEL_L（0x0100）。
pub const CKADSEL_L: u16 = 0x0100;
/// ADC_EN（0x0080）。
pub const ADC_EN: u16 = 0x0080;
/// EN_EMI_L（0x0040）。
pub const EN_EMI_L: u16 = 0x0040;
/// EEE_CLKDIV_EN（0x8000）。
pub const EEE_CLKDIV_EN: u16 = 0x8000;
/// EN_10M_PLLOFF（0x0001）。
pub const EN_10M_PLLOFF: u16 = 0x0001;
/// EN_10M_BGOFF（0x0080）。
pub const EN_10M_BGOFF: u16 = 0x0080;
/// CTAP_SHORT_EN（0x0040——RTL_VER_03 清位域）。
pub const CTAP_SHORT_EN: u16 = 0x0040;
/// PFM_PWM_SWITCH（0x0040——PLA_PHY_PWR 置位域）。
pub const PFM_PWM_SWITCH: u16 = 0x0040;

/// PHY 补丁步骤（r8153_hw_phy_cfg 逐行类型化——单一事实源；执行器与
/// 影子寄存器模拟器双消费）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PhyStep {
    /// OCP 寄存器直写（addr, val）。
    RegW(u16, u16),
    /// OCP 寄存器位置（addr, bits——RMW）。
    RegSet(u16, u16),
    /// RTL_VER_03 门控清位（addr, bits——非 V03 跳过）。
    RegClrV03(u16, u16),
    /// SRAM 单元写（addr, val——SRAM_ADDR/SRAM_DATA 两拍）。
    Sram(u16, u16),
    /// PLA 字位置（index, bits——RMW）。
    PlaSet(u16, u16),
    /// BMCR PDOWN 清位（mdio RMW——置位即清位回写）。
    BmcrPdownClr,
    /// PHY_RESET 旗置位（自协商 bmcr_an(true) 消费）。
    PhyResetFlag,
}

/// RTL8153 完整 PHY 补丁表（r8153_hw_phy_cfg 2481-2522 十二拍逐行）。
pub const PHY_PATCH_8153: [PhyStep; 12] = [
    PhyStep::RegW(OCP_ADC_CFG, CKADSEL_L | ADC_EN | EN_EMI_L),
    PhyStep::BmcrPdownClr,
    PhyStep::RegClrV03(OCP_EEE_CFG, CTAP_SHORT_EN),
    PhyStep::RegSet(OCP_POWER_CFG, EEE_CLKDIV_EN),
    PhyStep::RegSet(OCP_DOWN_SPEED, EN_10M_BGOFF),
    PhyStep::RegSet(OCP_POWER_CFG, EN_10M_PLLOFF),
    PhyStep::Sram(SRAM_IMPEDANCE, 0x0B13),
    PhyStep::PlaSet(PLA_PHY_PWR, PFM_PWM_SWITCH),
    PhyStep::Sram(SRAM_LPF_CFG, 0xF70F),
    PhyStep::Sram(SRAM_10M_AMP1, 0x00AF),
    PhyStep::Sram(SRAM_10M_AMP2, 0x0208),
    PhyStep::PhyResetFlag,
];

/// 影子寄存器文件（补丁表模拟器——OCP/PLA 8 目 + SRAM 4 目）。
pub struct PhyShadow {
    /// OCP/PLA 寄存器影子（(addr, val) 表——线性查改）。
    pub regs: [(u16, u16); 8],
    /// SRAM 单元影子。
    pub sram: [(u16, u16); 4],
    /// PDOWN 清位拍计数。
    pub pdown_clr: usize,
    /// PHY_RESET 旗。
    pub reset_flag: bool,
}

impl PhyShadow {
    /// 全零影子（ADC/POWER 初值 0 域——置位语义可观测）。
    pub fn zero() -> Self {
        Self {
            regs: [(0, 0); 8],
            sram: [(0, 0); 4],
            pdown_clr: 0,
            reset_flag: false,
        }
    }
    fn reg_idx(&mut self, addr: u16) -> usize {
        if let Some(i) = self.regs.iter().position(|&(a, _)| a == addr) {
            return i;
        }
        let i = self.regs.iter().position(|&(a, _)| a == 0).unwrap_or(0);
        self.regs[i] = (addr, 0);
        i
    }
    fn sram_idx(&mut self, addr: u16) -> usize {
        if let Some(i) = self.sram.iter().position(|&(a, _)| a == addr) {
            return i;
        }
        let i = self.sram.iter().position(|&(a, _)| a == 0).unwrap_or(0);
        self.sram[i] = (addr, 0);
        i
    }
    /// 单步应用（ver03 = RTL_VER_03 域旗）。
    pub fn apply(&mut self, st: PhyStep, ver03: bool) {
        match st {
            PhyStep::RegW(a, v) => {
                let i = self.reg_idx(a);
                self.regs[i].1 = v;
            }
            PhyStep::RegSet(a, b) => {
                let i = self.reg_idx(a);
                self.regs[i].1 |= b;
            }
            PhyStep::RegClrV03(a, b) => {
                if ver03 {
                    let i = self.reg_idx(a);
                    self.regs[i].1 &= !b;
                }
            }
            PhyStep::Sram(a, v) => {
                let i = self.sram_idx(a);
                self.sram[i].1 = v;
            }
            PhyStep::PlaSet(a, b) => {
                let i = self.reg_idx(a);
                self.regs[i].1 |= b;
            }
            PhyStep::BmcrPdownClr => self.pdown_clr += 1,
            PhyStep::PhyResetFlag => self.reset_flag = true,
        }
    }
    /// 整表应用。
    pub fn apply_all(&mut self, steps: &[PhyStep], ver03: bool) {
        for &st in steps {
            self.apply(st, ver03);
        }
    }
    /// 寄存器影子读（缺席 = 0）。
    pub fn reg(&self, addr: u16) -> u16 {
        self.regs
            .iter()
            .find(|&&(a, _)| a == addr)
            .map(|r| r.1)
            .unwrap_or(0)
    }
    /// SRAM 影子读（缺席 = 0）。
    pub fn sram(&self, addr: u16) -> u16 {
        self.sram
            .iter()
            .find(|&&(a, _)| a == addr)
            .map(|r| r.1)
            .unwrap_or(0)
    }
}

// ---------------------------------------------------------------------------
// 纯函数域（OCP 访问器位移 / 聚合解析构建 / RMW / 路由——t254 判据面）
// ---------------------------------------------------------------------------

/// OCP 字节使能打包（generic_ocp_write 705-712 实录：byteen_start =
/// byteen & 0x0F → byen = start | start<<4——0x11/0x33/0xFF 与位移域
/// 0x22/0x44/0x88/0xCC 同谱）。
pub fn byen_pack(byteen: u16) -> u16 {
    let start = byteen & 0x0F;
    start | (start << 4)
}

/// OCP 非 4 B 对齐访问的位移分解（ocp_read/write_byte/word 803-880 实录）：
/// 返回 `(对齐后 index, shift, byen, data_shift_bits)`——访问器以对齐
/// dword + 字节使能位移承载（PLA_CR 0xE813 → index 0xE810/shift 3/
/// byen 0x88）。
pub fn ocp_unaligned(index: u16, base_byen: u16) -> (u16, u32, u16, u32) {
    let shift = u32::from(index & 3);
    (index & !3, shift, base_byen << shift, shift * 8)
}

/// rx 聚合解析（rx_bottom 1640-1700 实录）：`agg` = 单次 bulk IN 读回
/// 字节域（actual_length 语义）。逐包产出 `(data_offset, payload_len)`
/// 写入 `out`，返回包数。截断判据：actual_length < ETH_ZLEN 零包；opts1
/// 长度 < ETH_ZLEN 终止；越过 actual_length 终止；CRC 剥除；步进 =
/// align8(data_off + 含 CRC 原长)。
pub fn rx_agg_parse(agg: &[u8], out: &mut [(u32, u32); RX_Q_LEN]) -> usize {
    let total = agg.len();
    if total < ETH_ZLEN {
        return 0;
    }
    let mut desc = 0usize;
    let mut used = RX_DESC_LEN;
    let mut n = 0usize;
    while total > used {
        if desc + 4 > total {
            break; // opts1 越界——截断防御
        }
        let opts1 = u32::from_le_bytes([agg[desc], agg[desc + 1], agg[desc + 2], agg[desc + 3]]);
        let pkt_len = (opts1 & RX_LEN_MASK) as usize;
        if pkt_len < ETH_ZLEN {
            break; // 短包终止
        }
        used += pkt_len;
        if total < used {
            break; // 越过聚合尾——截断
        }
        let payload = pkt_len - CRC_SIZE;
        let data_off = desc + RX_DESC_LEN;
        if data_off + payload <= total && n < out.len() {
            out[n] = (data_off as u32, payload as u32);
            n += 1;
        }
        let next = (data_off + pkt_len + (RX_ALIGN - 1)) & !(RX_ALIGN - 1);
        desc = next;
        used = next + RX_DESC_LEN;
        if desc >= total {
            break;
        }
    }
    n
}

/// tx 聚合构建（r8152_tx_agg 1515-1600 实录——v0 单帧 URB）：8 B tx_desc
/// （opts1 = len | TX_FS | TX_LS；opts2 = 0 校验和卸载零声明）+ 帧本体。
/// 返回写入总长；帧界越界（> [`RTL8152_RMS`]）或缓冲不足 = None。
pub fn tx_agg_build(frame: &[u8], out: &mut [u8]) -> Option<usize> {
    if frame.is_empty() || frame.len() > RTL8152_RMS as usize {
        return None;
    }
    let need = TX_DESC_LEN + frame.len();
    if out.len() < need {
        return None;
    }
    let opts1 = (frame.len() as u32) | TX_FS | TX_LS;
    out[..4].copy_from_slice(&opts1.to_le_bytes());
    out[4..8].copy_from_slice(&0u32.to_le_bytes());
    out[TX_DESC_LEN..need].copy_from_slice(frame);
    Some(need)
}

/// PLA_RCR 接受域 RMW（r8152b_exit_oob 首拍——clear ACPT_ALL）。
pub fn rcr_set_accept(rcr: u32, accept_all: bool) -> u32 {
    if accept_all {
        rcr | RCR_ACPT_ALL
    } else {
        rcr & !RCR_ACPT_ALL
    }
}

/// PLA_CR 收发使能 RMW（rtl_enable 2044-2046 实录——RE|TE 置位）。
pub fn cr_enable(cr: u8) -> u8 {
    cr | CR_RE | CR_TE
}

/// PLA_OOB_CTRL NOW_IS_OOB 清位（exit_oob/first_init 同拍）。
pub fn oob_clear_now(oob: u8) -> u8 {
    oob & !NOW_IS_OOB
}

/// 链路列表就绪判读（LINK_LIST_READY 位）。
pub fn link_list_ready(oob: u8) -> bool {
    oob & LINK_LIST_READY != 0
}

/// PLA_SFF_STS_7 BORW 清位 / RE_INIT_LL 置位双拍。
pub fn sff7_clear_borw(s: u16) -> u16 {
    s & !MCU_BORW_EN
}
pub fn sff7_set_re_init_ll(s: u16) -> u16 {
    s | RE_INIT_LL
}

/// USB_USB_CTRL RX 聚合使能 RMW（r8153_first_init 尾拍——清 RX_AGG_
/// DISABLE；8152 谱缺省使能零写）。
pub fn usb_ctrl_rx_agg(ctrl: u16, enable: bool) -> u16 {
    if enable {
        ctrl & !RX_AGG_DISABLE
    } else {
        ctrl | RX_AGG_DISABLE
    }
}

/// PLA_TCR0 自动 FIFO RMW（exit_oob/first_init 同拍）。
pub fn tcr0_auto_fifo(tcr0: u16) -> u16 {
    tcr0 | TCR0_AUTO_FIFO
}

/// MAC 落盘双拍（rtl8152_set_mac_address——BYTE_EN_SIX_BYTES 0x3F 单拍
/// 在 v0 拆为 dword@IDR + word@IDR+4 两拍等价写；返回 `(val_lo,
/// val_hi)`——小端 dword/word 域）。
pub fn mac_write_pair(mac: [u8; 6]) -> (u32, u32) {
    let lo = u32::from_le_bytes([mac[0], mac[1], mac[2], mac[3]]);
    let hi = u16::from_le_bytes([mac[4], mac[5]]) as u32;
    (lo, hi)
}

/// up 序列台账（真机 up 拍——r8152b_exit_oob + r8153_first_init 合谱）：
/// 返回 `(写拍数, 首拍/尾拍寄存器)`——语义核判读面。
pub fn up_plan_steps() -> (usize, u16, u16) {
    // RCR 清 ACPT → CRWECR → CR=0 → OOB NOW 清 → SFF7 BORW 清 →
    // SFF7 RE_INIT_LL → CR=CRST → RXFIFO0/1/2 → TXFIFO → USB_TX_AGG →
    // USB_RX_BUF_TH → USB_TX_DMA → PLA_RMS → PLA_TCR0 → (8153) USB_CTRL
    // → CR RE|TE → MAC 双拍 = 19 拍。
    (19, crate::xhci::PLA_RCR, crate::xhci::PLA_IDR)
}

// ---------------------------------------------------------------------------
// M83-RTL8152DP 笔3 纯函数域：PHY/MDIO 寻址 + 自协商 + TX 多包聚合 +
// EP3 链路判读（r8152.c 同源——t256 判据面）
// ---------------------------------------------------------------------------

/// OCP 寄存器地址分解（ocp_reg_read/write 878-912 实录：base = addr &
/// 0xF000 → PLA_OCP_GPHY_BASE 切换；index = (addr & 0x0FFF) | 0xB000）。
pub fn ocp_reg_split(addr: u16) -> (u16, u16) {
    (addr & 0xF000, (addr & 0x0FFF) | 0xB000)
}

/// MDIO 寄存器 → OCP 地址（r8152_mdio_read/write 907-914：OCP_BASE_MII +
/// reg × 2）。
pub fn mdio_addr(reg: u16) -> u16 {
    OCP_BASE_MII.wrapping_add(reg.wrapping_mul(2))
}

/// MMD 间接寻址三拍（r8152_mmd_indirect 3008-3013：AR=FUN_ADDR|dev →
/// DATA=reg → AR=FUN_DATA|dev）——返回 `[(寄存器, 值); 3]` 有序写表。
pub fn mmd_indirect(dev: u16, reg: u16) -> [(u16, u16); 3] {
    [
        (OCP_EEE_AR, FUN_ADDR | dev),
        (OCP_EEE_DATA, reg),
        (OCP_EEE_AR, FUN_DATA | dev),
    ]
}

/// BMCR 掉电清位（r8152b_hw_phy_cfg 2337-2348：PDOWN 置位即清位回写，
/// 否则零写——Option 语义）。
pub fn phy_pdown_clear(bmcr: u16) -> Option<u16> {
    if bmcr & BMCR_PDOWN != 0 {
        Some(bmcr & !BMCR_PDOWN)
    } else {
        None
    }
}

/// MII_ADVERTISE 10/100 四相广告（rtl8152_set_speed autoneg 域——旧广告
/// 位清零后置位 10HALF|10FULL|100HALF|100FULL）。
pub fn anar_set_100(anar: u16) -> u16 {
    (anar & !ADVERTISE_10_100_ALL) | ADVERTISE_10_100_ALL
}

/// MII_CTRL1000 千兆广告（gmii 域——1000FULL|1000HALF 置位）。
pub fn gbcr_set_1000(gbcr: u16) -> u16 {
    (gbcr & !(ADVERTISE_1000HALF | ADVERTISE_1000FULL)) | ADVERTISE_1000HALF | ADVERTISE_1000FULL
}

/// 自协商重启 BMCR（ANENABLE|ANRESTART；PHY_RESET 旗在位叠加 RESET）。
pub fn bmcr_an(phy_reset: bool) -> u16 {
    let v = BMCR_ANENABLE | BMCR_ANRESTART;
    if phy_reset {
        v | BMCR_RESET
    } else {
        v
    }
}

/// BMCR 复位完成判读（set_speed 尾段 50×20 ms 轮询——RESET 位清零）。
pub fn bmcr_reset_done(bmcr: u16) -> bool {
    bmcr & BMCR_RESET == 0
}

/// 中断端点链路变更判读（intr_callback 1154：INTR_LINK 位）。
pub fn intr_link_change(intr: u16) -> bool {
    intr & INTR_LINK != 0
}

/// PLA_PHYSTATUS 判读（rtl8152_get_speed：LINK_STATUS + 速度位域三元）。
pub fn phy_status(b: u8) -> (bool, u8) {
    (
        b & LINK_STATUS != 0,
        b & (SPEED_10 | SPEED_100 | SPEED_1000),
    )
}

/// 速度域 RX 聚合阈值（r8153_set_rx_agg 2064-2095 实录：1000 Mbps 非
/// super → (RX_THR_HIGH, EARLY_AGG_HIGH)；其余 → (RX_THR_HIGH, 0 零写)）。
pub fn rx_agg_for(speed: u8, super_speed: bool) -> (u32, u32) {
    if speed & SPEED_1000 != 0 && !super_speed {
        (RX_THR_HIGH, EARLY_AGG_HIGH)
    } else {
        (RX_THR_HIGH, 0)
    }
}

/// TX 多包聚合构建（r8152_tx_agg 1515-1600 全谱：逐包 TX_ALIGN 4 对齐 +
/// 8 B tx_desc〔opts1 = len|FS|LS〕+ 帧本体；remain ≥ ETH_ZLEN + desc
/// 界判——装不下的包留队）。返回 `(总字节, 包数)`；空队/首包越界 =
/// None。
pub fn tx_agg_build_multi(frames: &[&[u8]], out: &mut [u8]) -> Option<(usize, usize)> {
    let mut cur = 0usize;
    let mut n = 0usize;
    for &f in frames {
        if f.is_empty() || f.len() > RTL8152_RMS as usize {
            return None; // 帧界违约——整拍拒收（fail-visible）
        }
        cur = (cur + TX_ALIGN - 1) & !(TX_ALIGN - 1);
        let remain = out.len().saturating_sub(cur);
        if remain < ETH_ZLEN + TX_DESC_LEN || TX_DESC_LEN + f.len() > remain {
            break; // 聚合尾界——留队下拍
        }
        let opts1 = (f.len() as u32) | TX_FS | TX_LS;
        out[cur..cur + 4].copy_from_slice(&opts1.to_le_bytes());
        out[cur + 4..cur + 8].copy_from_slice(&0u32.to_le_bytes());
        out[cur + TX_DESC_LEN..cur + TX_DESC_LEN + f.len()].copy_from_slice(f);
        cur += TX_DESC_LEN + f.len();
        n += 1;
    }
    if n == 0 {
        return None;
    }
    Some((cur, n))
}

/// TX 聚合器件侧解包（模拟域线路替身消费面——真机由器件执行：opts1
/// 长度域 TX_LEN_MAX 掩码 + align4 步进）。返回 `(帧偏移, 帧长)` 表与
/// 包数；截断/零长终止。
pub fn tx_agg_unwrap(agg: &[u8], out: &mut [(u32, u32); TX_Q_LEN]) -> usize {
    let mut cur = 0usize;
    let mut n = 0usize;
    while cur + 4 <= agg.len() {
        let opts1 = u32::from_le_bytes([agg[cur], agg[cur + 1], agg[cur + 2], agg[cur + 3]]);
        let plen = (opts1 & TX_LEN_MAX) as usize;
        if plen == 0 || cur + TX_DESC_LEN + plen > agg.len() {
            break; // 零长/越界——截断防御
        }
        if n >= out.len() {
            break;
        }
        out[n] = ((cur + TX_DESC_LEN) as u32, plen as u32);
        n += 1;
        cur = (cur + TX_DESC_LEN + plen + TX_ALIGN - 1) & !(TX_ALIGN - 1);
    }
    n
}

// ---------------------------------------------------------------------------
// 帧级端口路由（e1k 栈分流——纯函数域）
// ---------------------------------------------------------------------------

/// NIC 端口后端（[`crate::e1k`] 帧级分流判读——RTL8152 up 即接管）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NicPort {
    /// e1000 直连（QEMU/实机 PCI 拓扑缺省后端）。
    E1k,
    /// RTL8152 USB 网卡（真机域 up 后接管）。
    Rtl8152,
}

/// 端口选择纯函数（attached ∧ up → Rtl8152；否则 E1k 缺省）。
pub fn port_select(rtl_attached: bool, rtl_up: bool) -> NicPort {
    if rtl_attached && rtl_up {
        NicPort::Rtl8152
    } else {
        NicPort::E1k
    }
}

/// 帧界判读（两端同谱——e1k E1K_MAX_FRAME 2048 / rtl RMS 1522：取严
/// 界 1522 为接管域统一闸）。
pub fn frame_fits(len: usize) -> bool {
    len > 0 && len <= RTL8152_RMS as usize
}

// ---------------------------------------------------------------------------
// 活体域（up 序列 / 帧泵 / 队列——QEMU absent soft 退让）
// ---------------------------------------------------------------------------

/// 数据面会话态（堆域惰性盒——BSS 零增长纪律，vgpu 同谱）。
struct DpState {
    /// RX 聚合缓冲四帧（16 KiB——链式 TD 承载）。
    rxf: [u64; 4],
    /// TX 单帧缓冲。
    txf: u64,
    /// OCP 写/读草稿帧。
    scratch_w: u64,
    scratch_r: u64,
    /// 本机 MAC（attach 读回域——PLA_IDR）。
    mac: [u8; 6],
    /// kind（0x8152/0x8153——up 序列分流）。
    pid: u16,
    /// up 兑现旗。
    up: bool,
    /// TX 聚合队列（**M83 笔3**——突发聚合域：定容 8 槽；≥2 帧即冲刷）。
    txq: [[u8; RX_Q_FRAME]; TX_Q_LEN],
    txqlen: [u16; TX_Q_LEN],
    txqh: usize,
    txqc: usize,
    txbytes: usize,
    /// OCP 寄存器域基址缓存（ocp_reg 基址切换判据——r8152.c tp->ocp_base）。
    ocp_base: u16,
    /// 聚合缓冲（堆域——16 KiB：硬件域四帧拼接 / 模拟域器件侧包装；
    /// 笔1 揭雷：栈上 16 KiB 数组 → 堆域迁移〔内核栈守卫纪律〕）。
    agg: [u8; AGG_BUF_SZ],
    /// RX 队列（单 URB 多包域——定容 8 槽）。
    q: [[u8; RX_Q_FRAME]; RX_Q_LEN],
    qlen: [u16; RX_Q_LEN],
    qhead: usize,
    qcount: usize,
}

static DP: ostd::sync::SpinLock<Option<Box<DpState>>> = ostd::sync::SpinLock::new(None);
/// 数据面 TX 帧计数（取证面）。
pub static TX_FRAMES: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// 数据面 RX 包计数（取证面）。
pub static RX_PKTS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// 聚合 URB 读回计数（取证面）。
pub static RX_URBS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// TX 聚合 URB 发出计数（**M83 笔3**——多包聚合取证面：URB 数 < 帧数
/// 即聚合兑现）。
pub static TX_URBS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// 链路缓存（bit0 = LINK_STATUS；bits7-4 = 速度位域——link_poll 更新）。
static LINK_CACHE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// TX 聚合 URB 计数读面（t256 取证面）。
pub fn tx_urbs() -> u64 {
    TX_URBS.load(core::sync::atomic::Ordering::Relaxed)
}

/// up 兑现读面（端口路由判读——[`crate::e1k::nic_port`] 消费）。
pub fn is_up() -> bool {
    DP.lock().as_ref().is_some_and(|s| s.up)
}

/// 本机 MAC 读面（attach PLA_IDR 域）。
pub fn mac() -> Option<[u8; 6]> {
    DP.lock().as_ref().map(|s| s.mac)
}

// OCP 访问器（对齐 dword + 位移——纯函数域 [`ocp_unaligned`] 消费面）。
fn ocp_read_dword(index: u16) -> Option<u32> {
    if index & 3 != 0 {
        return None; // 对齐域守卫
    }
    let g = DP.lock();
    let s = g.as_ref()?;
    crate::xhci::rtl8152_ocp_read(index, crate::xhci::MCU_TYPE_PLA, s.scratch_r)
}
fn ocp_write_dword(index: u16, val: u32) -> bool {
    if index & 3 != 0 {
        return false;
    }
    let g = DP.lock();
    let Some(s) = g.as_ref() else { return false };
    crate::xhci::rtl8152_ocp_write(
        index,
        crate::xhci::MCU_TYPE_PLA,
        val,
        byen_pack(BYTE_EN_DWORD),
        s.scratch_w,
    )
}
fn ocp_read_byte(index: u16) -> Option<u8> {
    let (idx, _shift, _, bits) = ocp_unaligned(index, BYTE_EN_BYTE);
    let v = ocp_read_dword(idx)?;
    Some(((v >> bits) & 0xFF) as u8)
}
fn ocp_read_word(index: u16) -> Option<u16> {
    let (idx, _shift, _, bits) = ocp_unaligned(index, BYTE_EN_WORD);
    let v = ocp_read_dword(idx)?;
    Some(((v >> bits) & 0xFFFF) as u16)
}
fn ocp_write_byte(index: u16, val: u8) -> bool {
    let (idx, _shift, byen, bits) = ocp_unaligned(index, BYTE_EN_BYTE);
    let g = DP.lock();
    let Some(s) = g.as_ref() else { return false };
    let data = (u32::from(val)) << bits;
    crate::xhci::rtl8152_ocp_write(
        idx,
        crate::xhci::MCU_TYPE_PLA,
        data,
        byen_pack(byen),
        s.scratch_w,
    )
}
fn ocp_write_word(index: u16, val: u16) -> bool {
    let (idx, _shift, byen, bits) = ocp_unaligned(index, BYTE_EN_WORD);
    let g = DP.lock();
    let Some(s) = g.as_ref() else { return false };
    let data = (u32::from(val)) << bits;
    crate::xhci::rtl8152_ocp_write(
        idx,
        crate::xhci::MCU_TYPE_PLA,
        data,
        byen_pack(byen),
        s.scratch_w,
    )
}

/// 链路列表就绪有界等待（exit_oob/first_init 1000×1ms 轮询——OSTD
/// 时基拍窗 300 tick 预算）。
fn wait_link_list_ready() -> bool {
    let deadline = ostd::time::now() + 300; // 300 tick 预算（~1 s 域）
    while ostd::time::now() < deadline {
        if ocp_read_byte(PLA_OOB_CTRL).is_some_and(link_list_ready) {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

/// nic 复位拍（rtl8152_nic_reset 1939-1950 实录——CR_RST 置位 + 清位
/// 有界等待）。
fn nic_reset() -> bool {
    if !ocp_write_byte(PLA_CR, CR_RST) {
        return false;
    }
    let deadline = ostd::time::now() + 300;
    while ostd::time::now() < deadline {
        if ocp_read_byte(PLA_CR).is_some_and(|v| v & CR_RST == 0) {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

/// 数据面 up 序列（真机域——r8152b_exit_oob + r8153_first_init 合谱 +
/// rtl_enable + MAC 落盘；PHY MDIO 自协商/RXDY 门控两域挂账）。
fn up_sequence(s: &mut DpState) -> bool {
    // ① exit_oob 首拍：RCR 清 ACPT_ALL（RMW）。
    let Some(rcr) = ocp_read_dword(crate::xhci::PLA_RCR) else {
        return false;
    };
    if !ocp_write_dword(crate::xhci::PLA_RCR, rcr_set_accept(rcr, false)) {
        return false;
    }
    // ② CRWECR 常态 + CR 清零。
    if !ocp_write_byte(PLA_CRWECR, 0) || !ocp_write_byte(PLA_CR, 0) {
        return false;
    }
    // ③ OOB NOW_IS_OOB 清位 + SFF7 BORW 清位。
    let Some(oob) = ocp_read_byte(PLA_OOB_CTRL) else {
        return false;
    };
    if !ocp_write_byte(PLA_OOB_CTRL, oob_clear_now(oob)) {
        return false;
    }
    let Some(sff7) = ocp_read_word(PLA_SFF_STS_7) else {
        return false;
    };
    if !ocp_write_word(PLA_SFF_STS_7, sff7_clear_borw(sff7)) {
        return false;
    }
    if !wait_link_list_ready() {
        return false;
    }
    // ④ SFF7 RE_INIT_LL 置位 + 二次就绪等待。
    let Some(sff7) = ocp_read_word(PLA_SFF_STS_7) else {
        return false;
    };
    if !ocp_write_word(PLA_SFF_STS_7, sff7_set_re_init_ll(sff7)) {
        return false;
    }
    if !wait_link_list_ready() {
        return false;
    }
    // ⑤ nic 复位拍。
    if !nic_reset() {
        return false;
    }
    // ⑥ FIFO 阈值（高速谱——USB2 HS 器件域）+ USB 域三寄存器。
    if !ocp_write_dword(PLA_RXFIFO_CTRL0, RXFIFO_THR1_NORMAL)
        || !ocp_write_dword(PLA_RXFIFO_CTRL1, RXFIFO_THR2_HIGH)
        || !ocp_write_dword(PLA_RXFIFO_CTRL2, RXFIFO_THR3_HIGH)
        || !ocp_write_dword(PLA_TXFIFO_CTRL, TXFIFO_THR_NORMAL)
        || !ocp_write_byte(USB_TX_AGG, TX_AGG_MAX_THRESHOLD)
        || !ocp_write_dword(USB_RX_BUF_TH, RX_THR_HIGH)
        || !ocp_write_dword(USB_TX_DMA, TEST_MODE_DISABLE | TX_SIZE_ADJUST1)
    {
        return false;
    }
    // ⑦ RMS + TCR0 自动 FIFO。
    if !ocp_write_word(PLA_RMS, RTL8152_RMS) {
        return false;
    }
    let Some(tcr0) = ocp_read_word(PLA_TCR0) else {
        return false;
    };
    if !ocp_write_word(PLA_TCR0, tcr0_auto_fifo(tcr0)) {
        return false;
    }
    // ⑧ 8153 谱：USB_USB_CTRL RX 聚合使能（8152 缺省使能零写）。
    if s.pid == crate::xhci::RTL8152_PID_8153 {
        let Some(uc) = ocp_read_word(USB_USB_CTRL) else {
            return false;
        };
        if !ocp_write_word(USB_USB_CTRL, usb_ctrl_rx_agg(uc, true)) {
            return false;
        }
    }
    // ⑨ rtl_enable：CR RE|TE 置位（rxdy_gated_en 挂账——v0 轮询模型零消费）。
    let Some(cr) = ocp_read_byte(PLA_CR) else {
        return false;
    };
    if !ocp_write_byte(PLA_CR, cr_enable(cr)) {
        return false;
    }
    // ⑩ MAC 落盘（PLA_IDR dword + IDR+4 word——BYTE_EN_SIX_BYTES 等价双拍）。
    let (lo, hi) = mac_write_pair(s.mac);
    if !ocp_write_dword(crate::xhci::PLA_IDR, lo) {
        return false;
    }
    if !ocp_write_word(crate::xhci::PLA_IDR + 4, hi as u16) {
        return false;
    }
    s.up = true;
    true
}

/// 数据面 bring-up（服务谱步 10 武装域——e1k/vgpu 幂等同谱）：
/// attached 判读 → 七帧装配（RX 四帧/TX/草稿双帧）→ up 序列。
pub fn bring_up() -> bool {
    let Some(live) = crate::xhci::rtl8152_live() else {
        return false; // 器件缺席——soft 退让
    };
    let mut g = DP.lock();
    if g.as_ref().is_some_and(|s| s.up) {
        return true; // 幂等
    }
    let Some(frames) = crate::vmm::global_frames() else {
        return false;
    };
    let mut rxf = [0u64; 4];
    for f in rxf.iter_mut() {
        let Some(x) = frames.alloc() else {
            return false;
        };
        *f = x;
    }
    let Some(txf) = frames.alloc() else {
        return false;
    };
    let Some(scratch_w) = frames.alloc() else {
        return false;
    };
    let Some(scratch_r) = frames.alloc() else {
        return false;
    };
    let mut st = Box::new(DpState {
        rxf,
        txf,
        scratch_w,
        scratch_r,
        mac: live.1,
        pid: live.0,
        up: false,
        txq: [[0u8; RX_Q_FRAME]; TX_Q_LEN],
        txqlen: [0u16; TX_Q_LEN],
        txqh: 0,
        txqc: 0,
        txbytes: 0,
        ocp_base: 0,
        agg: [0u8; AGG_BUF_SZ],
        q: [[0u8; RX_Q_FRAME]; RX_Q_LEN],
        qlen: [0u16; RX_Q_LEN],
        qhead: 0,
        qcount: 0,
    });
    if !up_sequence(&mut st) {
        return false; // up 失败——fail-visible（不登记态）
    }
    *g = Some(st);
    true
}

/// TX 单帧（e1k::tx_frame 分流域——tx 聚合构建 + bulk OUT EP2）。
pub fn tx_frame(data: &[u8]) -> bool {
    let mut g = DP.lock();
    let Some(s) = g.as_mut().filter(|s| s.up) else {
        return false;
    };
    if !frame_fits(data.len()) || txq_push(s, data) == 0 {
        return false; // 帧界违约 / 队列满——fail-visible
    }
    TX_FRAMES.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    // **M83 笔3 聚合冲刷策略**：队列 ≥2 帧即冲刷（突发聚合——TCP
    // SYN+ACK / DATA+FIN 等同拍簇一 URB 承载）或字节阈逼近单帧 4 KiB
    // 界；单帧留队至下次 tx_frame/rx_frame 入口/显式 tx_flush（轮询模型
    // 下毫秒级延迟——栈语义零扰）。
    if s.txqc >= 2 || s.txbytes >= TX_FLUSH_BYTES {
        return tx_flush_inner(s);
    }
    true
}

/// TX 队列入队（返回队列深度；0 = 满/帧界违约）。
fn txq_push(s: &mut DpState, data: &[u8]) -> usize {
    if s.txqc >= TX_Q_LEN || data.len() > RX_Q_FRAME {
        return 0;
    }
    let slot = (s.txqh + s.txqc) % TX_Q_LEN;
    s.txq[slot][..data.len()].copy_from_slice(data);
    s.txqlen[slot] = data.len() as u16;
    s.txqc += 1;
    s.txbytes += data.len();
    s.txqc
}

/// TX 聚合冲刷（**M83 笔3**：队列全量 → 多包聚合 URB；模拟域经器件侧
/// 解包模型逐帧上线〔e1000 替身〕；硬件域整 URB bulk OUT EP2）。空队
/// = true（幂等）。
fn tx_flush_inner(s: &mut DpState) -> bool {
    if s.txqc == 0 {
        return true;
    }
    // 队列帧借用（字段分离借用——txq/txqlen 只读）。
    let mut refs: [&[u8]; TX_Q_LEN] = [&[]; TX_Q_LEN];
    let (qh, qc) = (s.txqh, s.txqc);
    for (i, r) in refs.iter_mut().enumerate().take(qc) {
        let slot = (qh + i) % TX_Q_LEN;
        let n = s.txqlen[slot] as usize;
        *r = &s.txq[slot][..n];
    }
    let mut agg = [0u8; 4096];
    let Some((n, pkts)) = tx_agg_build_multi(&refs[..s.txqc], &mut agg) else {
        // 首包即越界（理论不可达——入队闸已拦）——清队防堵死，记账。
        s.txqh = 0;
        s.txqc = 0;
        s.txbytes = 0;
        return false;
    };
    let ok = if sim_enabled() {
        // 模拟域：器件侧解包（opts1 长度域 + align4 步进）→ 逐帧 e1000
        // 直发——与真机器件行为同构的线路替身。
        let mut parts = [(0u32, 0u32); TX_Q_LEN];
        let cnt = tx_agg_unwrap(&agg[..n], &mut parts);
        let mut all = cnt == pkts;
        for &(off, len) in parts.iter().take(cnt) {
            if !crate::e1k::tx_frame_hw(&agg[off as usize..(off + len) as usize]).is_ok() {
                all = false;
            }
        }
        all
    } else {
        // SAFETY: TX 帧域内界内写（n ≤ 4 KiB 帧容——冲刷阈守卫）。
        unsafe {
            let dst = s.txf as *mut u8;
            for (k, b) in agg[..n].iter().enumerate() {
                core::ptr::write_volatile(dst.add(k), *b);
            }
        }
        crate::xhci::rtl8152_bulk_tx(s.txf, n)
    };
    if ok {
        TX_URBS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        s.txqh = (s.txqh + pkts) % TX_Q_LEN;
        s.txqc = 0;
        s.txbytes = 0;
    }
    ok
}

/// TX 延迟入队（**M83 笔3** 自检/聚合域消费面——仅入队不冲刷：多帧
/// 一 URB 聚合实证面；正常栈路径走 [`tx_frame`] 冲刷策略）。
pub fn tx_frame_deferred(data: &[u8]) -> bool {
    let mut g = DP.lock();
    let Some(s) = g.as_mut().filter(|s| s.up) else {
        return false;
    };
    if !frame_fits(data.len()) || txq_push(s, data) == 0 {
        return false;
    }
    TX_FRAMES.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    true
}

/// TX 显式冲刷（服务谱/自检消费面——队列单帧出队）。
pub fn tx_flush() -> bool {
    let mut g = DP.lock();
    let Some(s) = g.as_mut() else { return false };
    tx_flush_inner(s)
}

/// RX 单帧轮询（e1k::rx_frame 分流域——队列空则击发一次 bulk IN
/// （16 KiB 链式 TD）+ 聚合解析入队；逐包出队）。
pub fn rx_frame(out: &mut [u8; RX_Q_FRAME]) -> Option<usize> {
    let mut g = DP.lock();
    let s = g.as_mut().filter(|s| s.up)?;
    if s.txqc > 0 {
        tx_flush_inner(s); // 队列单帧出队（轮询模型 TX 延迟收口）
    }
    if s.qcount == 0 {
        let n: usize;
        if sim_enabled() {
            // 模拟域：e1000 线路替身直收 → 器件侧 rx 聚合包装（24 B
            // rx_desc opts1 = 载荷+CRC；短帧补齐 ETH_ZLEN——真机 NIC 对
            // 短帧的填充行为同谱；ARP 42 B 域承载）→ 解析入队。
            let Some((f, rn)) = crate::e1k::rx_frame_hw() else {
                return None; // 零帧快径
            };
            RX_URBS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
            let plen = rn.clamp(ETH_ZLEN, RX_Q_FRAME);
            // 器件侧包装含帧尾 CRC 4 B（解析记账 pkt_len 含 CRC——首割
            // 揭雷：漏 CRC 占位即 used 越界截断 rx+=0 实录）。
            n = RX_DESC_LEN + plen + CRC_SIZE;
            s.agg[..n].fill(0);
            let opts1 = (plen as u32) + CRC_SIZE as u32;
            s.agg[..4].copy_from_slice(&opts1.to_le_bytes());
            s.agg[RX_DESC_LEN..RX_DESC_LEN + rn].copy_from_slice(&f[..rn]);
        } else {
            let rxf = s.rxf;
            let Some(got) = crate::xhci::rtl8152_bulk_rx(&rxf, AGG_BUF_SZ) else {
                return None; // 零帧快径（NAK/短预算）
            };
            RX_URBS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
            n = got;
            // 聚合域读回（四帧拼接 → 堆域 agg——帧内 volatile 读）。
            let per = AGG_BUF_SZ / 4;
            for (fi, &f) in rxf.iter().enumerate() {
                let take = n.saturating_sub(fi * per).min(per);
                // SAFETY: 帧域内界内读。
                unsafe {
                    let src = f as *const u8;
                    for k in 0..take {
                        s.agg[fi * per + k] = core::ptr::read_volatile(src.add(k));
                    }
                }
            }
        }
        let mut pkts = [(0u32, 0u32); RX_Q_LEN];
        let cnt = rx_agg_parse(&s.agg[..n], &mut pkts);
        for &(off, len) in pkts.iter().take(cnt) {
            if s.qcount >= RX_Q_LEN {
                break; // 队列满——fail-cosmetic 丢帧记账
            }
            let slot = (s.qhead + s.qcount) % RX_Q_LEN;
            let take = (len as usize).min(RX_Q_FRAME);
            s.q[slot][..take].copy_from_slice(&s.agg[off as usize..off as usize + take]);
            s.qlen[slot] = take as u16;
            s.qcount += 1;
        }
        if s.qcount == 0 {
            return None;
        }
    }
    let slot = s.qhead;
    let n = s.qlen[slot] as usize;
    out[..n].copy_from_slice(&s.q[slot][..n]);
    s.qhead = (s.qhead + 1) % RX_Q_LEN;
    s.qcount -= 1;
    RX_PKTS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    Some(n)
}

/// **M83-RTL8152DP 笔2 模拟域**：e1000 线路替身旗标（QEMU 无 rtl8152
/// 仿真器件——聚合描述符格式/端口路由/队列逻辑全真，USB bulk 传输与
/// OCP 寄存器域以 e1000 硬件环替身承载：tx = agg 构建 → 8 B desc 剥离
/// 〔器件侧解包行为〕→ e1000 直发；rx = e1000 直收 → 24 B rx_desc 包装
/// 〔opts1 = 载荷+CRC，短帧补齐 ETH_ZLEN——器件侧行为〕→ rx_agg_parse）。
static SIM: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// 模拟域开关读面。
pub fn sim_enabled() -> bool {
    SIM.load(core::sync::atomic::Ordering::Relaxed)
}

/// 端口在位判读（真件 attach ∨ 模拟域开启——[`crate::e1k::nic_port`]
/// 消费面；首割揭雷：仅看 xhci 真件在位即把模拟域挡在门外〔T255-SIM
/// port=0 实录〕）。
pub fn attached_or_sim() -> bool {
    crate::xhci::rtl8152_live().is_some() || sim_enabled()
}

/// 模拟域装配/退役（自检 t255 与引导旗标 `rtl8152sim` 消费面）：开启
/// = MAC 与 e1000 硬件同源（ARP/IP 一致性锚）+ up 置位 → [`NicPort`]
/// 接管；关闭 = up 清位 → 端口回 E1k。返回开启兑现（e1000 缺席 = false）。
pub fn sim_enable(on: bool) -> bool {
    if on {
        let Some(hmac) = crate::e1k::mac_hw() else {
            return false; // 线路替身缺席——模拟域无承载
        };
        let mut g = DP.lock();
        if let Some(s) = g.as_mut() {
            s.mac = hmac;
            s.up = true;
        } else {
            *g = Some(Box::new(DpState {
                rxf: [0; 4],
                txf: 0,
                scratch_w: 0,
                scratch_r: 0,
                mac: hmac,
                pid: 0,
                up: true,
                txq: [[0u8; RX_Q_FRAME]; TX_Q_LEN],
                txqlen: [0u16; TX_Q_LEN],
                txqh: 0,
                txqc: 0,
                txbytes: 0,
                ocp_base: 0,
                agg: [0u8; AGG_BUF_SZ],
                q: [[0u8; RX_Q_FRAME]; RX_Q_LEN],
                qlen: [0u16; RX_Q_LEN],
                qhead: 0,
                qcount: 0,
            }));
        }
        SIM.store(true, core::sync::atomic::Ordering::Relaxed);
        true
    } else {
        if let Some(s) = DP.lock().as_mut() {
            if s.txqc > 0 {
                tx_flush_inner(s); // 退役前队列清空（零帧丢失）
            }
            s.up = false;
            s.qcount = 0;
            s.qhead = 0;
        }
        SIM.store(false, core::sync::atomic::Ordering::Relaxed);
        true
    }
}

// ---------------------------------------------------------------------------
// M83-RTL8152DP 笔3 活体域：PHY 自协商（MDIO/MMD）+ EP3 链路通知
// ---------------------------------------------------------------------------

/// OCP 寄存器域写（ocp_reg_write 905-912：GPHY 基址切换〔缓存判读〕+
/// 0xB000 索引字写）。
fn ocp_reg_write(addr: u16, data: u16) -> bool {
    let (base, index) = ocp_reg_split(addr);
    let cur = DP.lock().as_ref().map(|s| s.ocp_base);
    if cur != Some(base) && !ocp_write_word(PLA_OCP_GPHY_BASE, base) {
        return false;
    }
    if let Some(s) = DP.lock().as_mut() {
        s.ocp_base = base;
    }
    ocp_write_word(index, data)
}

/// OCP 寄存器域读（ocp_reg_read 880-894 同谱）。
fn ocp_reg_read(addr: u16) -> Option<u16> {
    let (base, index) = ocp_reg_split(addr);
    let cur = DP.lock().as_ref().map(|s| s.ocp_base);
    if cur != Some(base) {
        if !ocp_write_word(PLA_OCP_GPHY_BASE, base) {
            return None;
        }
        if let Some(s) = DP.lock().as_mut() {
            s.ocp_base = base;
        }
    }
    ocp_read_word(index)
}

/// MDIO 寄存器读（r8152_mdio_read 912-915：OCP_BASE_MII + reg×2）。
pub fn mdio_read(reg: u16) -> Option<u16> {
    ocp_reg_read(mdio_addr(reg))
}

/// MDIO 寄存器写（r8152_mdio_write 906-910）。
pub fn mdio_write(reg: u16, val: u16) -> bool {
    ocp_reg_write(mdio_addr(reg), val)
}

/// MMD 间接写（r8152_mmd_write 3026-3031：indirect 三拍 + DATA + AR=0）。
pub fn mmd_write(dev: u16, reg: u16, data: u16) -> bool {
    for (r, v) in mmd_indirect(dev, reg) {
        if !ocp_reg_write(r, v) {
            return false;
        }
    }
    ocp_reg_write(OCP_EEE_DATA, data) && ocp_reg_write(OCP_EEE_AR, 0)
}

/// PHY 自协商（r8152b_hw_phy_cfg 2337-2348 + rtl8152_set_speed autoneg
/// 域 2700-2795：PDOWN 清位 → ADVERTISE 10/100 四相 → CTRL1000 千兆广告
/// → BMCR ANENABLE|ANRESTART|RESET → 复位完成等待〔50×20 ms → 300 tick
/// 预算〕）。真机域承载；模拟域无 OCP 寄存器 → false 如实。
pub fn phy_an() -> bool {
    let Some(bmcr0) = mdio_read(MII_BMCR) else {
        return false;
    };
    if let Some(nb) = phy_pdown_clear(bmcr0) {
        if !mdio_write(MII_BMCR, nb) {
            return false;
        }
    }
    let Some(anar0) = mdio_read(MII_ADVERTISE) else {
        return false;
    };
    let Some(gbcr0) = mdio_read(MII_CTRL1000) else {
        return false;
    };
    if !mdio_write(MII_CTRL1000, gbcr_set_1000(gbcr0)) {
        return false;
    }
    if !mdio_write(MII_ADVERTISE, anar_set_100(anar0)) {
        return false;
    }
    if !mdio_write(MII_BMCR, bmcr_an(true)) {
        return false; // PHY_RESET 旗随行（hw_phy_cfg 置位谱）
    }
    let deadline = ostd::time::now() + 300;
    while ostd::time::now() < deadline {
        if mdio_read(MII_BMCR).is_some_and(bmcr_reset_done) {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

/// 完整 PHY 补丁执行器（真机域——r8153_hw_phy_cfg 十二拍：RegW/RegSet/
/// RegClrV03 → ocp_reg_write〔RMW 读改写〕；Sram → SRAM_ADDR/SRAM_DATA
/// 两拍；PlaSet → PLA 字 RMW；BmcrPdownClr → mdio；PhyResetFlag → 自协
/// 商 reset 旗随行）。模拟/QEMU 域无 OCP → 首拍 false 如实。
pub fn phy_patch_8153(ver03: bool) -> bool {
    for &st in PHY_PATCH_8153.iter() {
        let ok = match st {
            PhyStep::RegW(a, v) => ocp_reg_write(a, v),
            PhyStep::RegSet(a, b) => match ocp_reg_read(a) {
                Some(v) => ocp_reg_write(a, v | b),
                None => false,
            },
            PhyStep::RegClrV03(a, b) => {
                if ver03 {
                    match ocp_reg_read(a) {
                        Some(v) => ocp_reg_write(a, v & !b),
                        None => false,
                    }
                } else {
                    true
                }
            }
            PhyStep::Sram(a, v) => {
                ocp_reg_write(OCP_SRAM_ADDR, a) && ocp_reg_write(OCP_SRAM_DATA, v)
            }
            PhyStep::PlaSet(a, b) => match ocp_read_word(a) {
                Some(v) => ocp_write_word(a, v | b),
                None => false,
            },
            PhyStep::BmcrPdownClr => match mdio_read(MII_BMCR) {
                Some(v) => match phy_pdown_clear(v) {
                    Some(nb) => mdio_write(MII_BMCR, nb),
                    None => true,
                },
                None => false,
            },
            PhyStep::PhyResetFlag => true, // 自协商 bmcr_an(true) 已随行 RESET
        };
        if !ok {
            return false; // 首拍失——fail-visible
        }
    }
    true
}

/// EP3 链路通知——**中断驱动模型**（**M83-RTL8152DP 笔4**：武装一次
/// [`crate::xhci::rtl8152_intr_arm`] → xHCI 中断通知〔xhci_irq_hook IP
/// 清位计数〕→ 服务拍单目收割 [`crate::xhci::rtl8152_intr_peek`]——零
/// 忙等；INTR_LINK 位 → PLA_PHYSTATUS 速度/链路判读 → 链路缓存更新 →
/// 下拍再武装）。模拟域 = e1000 STATUS.LU 线路替身（速度域记 1000 Mbps
/// ——PCI 千兆 NIC 替身如实）；真机域无 EP3 器件（QEMU）= 武装即 false。
pub fn link_poll() -> Option<(bool, u8)> {
    if sim_enabled() {
        let (_ctrl, status) = crate::e1k::link_bits()?;
        let up = status & 0x02 != 0; // e1000 STATUS.LU（bit1）
        let st = if up { LINK_STATUS | SPEED_1000 } else { 0 };
        LINK_CACHE.store(st, core::sync::atomic::Ordering::Relaxed);
        return Some((up, st & (SPEED_10 | SPEED_100 | SPEED_1000)));
    }
    // 真机域：已悬置即单目收割；未悬置即武装（下拍收割）。
    if !crate::xhci::intr_armed() {
        crate::xhci::rtl8152_intr_arm();
        return None;
    }
    let intr = crate::xhci::rtl8152_intr_peek()?;
    if !intr_link_change(intr) {
        return None; // 非链路变更通知——缓存维持（下拍再武装）
    }
    let st = ocp_read_byte(PLA_PHYSTATUS)?;
    let r = phy_status(st);
    LINK_CACHE.store(st, core::sync::atomic::Ordering::Relaxed);
    Some(r)
}

/// 链路在位读面（link_poll 缓存——LINK_STATUS 位）。
pub fn link_up() -> bool {
    LINK_CACHE.load(core::sync::atomic::Ordering::Relaxed) & LINK_STATUS != 0
}

/// 链路速度读面（缓存速度位域——0 = 未知/断链）。
pub fn link_speed() -> u8 {
    LINK_CACHE.load(core::sync::atomic::Ordering::Relaxed) & (SPEED_10 | SPEED_100 | SPEED_1000)
}

/// 数据面计数读面（取证面——up/TX/RX/URB 四元）。
pub fn counters() -> (bool, u64, u64, u64) {
    (
        is_up(),
        TX_FRAMES.load(core::sync::atomic::Ordering::Relaxed),
        RX_PKTS.load(core::sync::atomic::Ordering::Relaxed),
        RX_URBS.load(core::sync::atomic::Ordering::Relaxed),
    )
}
