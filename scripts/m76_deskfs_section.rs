// ---- M76-DESKFS：LFS1 桌面文件域（文件面命令 + 文件管理器 + 编辑器承载） ----
//
// 设计谱（锁序单向：键域〔DESKCON/DESKED 持锁 → DESKFS/DESKWIN 态变更
// 零渲染〕→ 落锁 → 渲染域〔DESKWIN 持锁 → 内容面锁 DESKCON/DESKFS/
// DESKED〕——零回环）：
//   - 底座 = crystal Lfs（format_or_open 挂载即接管 + fsck-lite 脏旗
//     修复）经 meridian::vfs 门面，DataBlock = ATA 主通道从盘（index 1
//     数据盘——S8/boot-test 双域在位）。
//   - 域 = 单一 CWD（控制台 pwd/cd 与 Files 窗浏览同源——双面单事实源）。
//   - 内容序号 DESKFS_SEQ（任何 op 变更单调递增——Files 窗重绘门控，
//     Terminal seq 同谱）。
//   - 挂载点 = desktop_resident_loop 入场（fastboot/全谱双路径汇聚点
//     单接线）；自检域 t229 先挂 → 幂等跳过（序贯共存零冲突）。

use meridian::vfs::FileSystem as _;

/// 桌面文件域会话态。
struct DeskFsState {
    /// 已挂载 Lfs 实例（单写者 = kmain 桌面域 + 自检域序贯）。
    lfs: meridian::vfs::Lfs,
    /// 当前工作目录（规范绝对路径字节串；根 = "/"，其余无尾斜杠）。
    cwd: [u8; 64],
    /// cwd 有效长度。
    clen: usize,
}

/// 桌面文件域单例（None = 未挂载——文件命令面 fail-visible 降级行）。
static DESKFS: ostd::sync::SpinLock<Option<DeskFsState>> = ostd::sync::SpinLock::new(None);
/// 文件域内容序号（op 变更递增——Files 窗重绘门控单事实源）。
static DESKFS_SEQ: AtomicU64 = AtomicU64::new(1);
/// 键域窗效脏掩码（bit i = 窗 i 需重绘。exec 域〔DESKCON 持锁〕开窗/
/// 文件变更只置位零渲染——锁序单向纪律；deskcon_key_pump 尾拍 swap
/// 消费。bit1 = Files 窗〔deskfs_bump 置位〕、bit4 = Editor 窗）。
static DESKCON_WIN_DIRTY: AtomicUsize = AtomicUsize::new(0);

/// LFS1 桌面域挂载（幂等）：惰性块设备探测（fastboot 路径 block::init
/// 唯一前置）→ format_or_open → 会话态入场 + fsck 修复报告证据行。
/// 失败 fail-visible（ready=0 + 错误域行——文件命令面降级承载）。
fn deskfs_mount(log: &mut DualLog) {
    {
        let g = DESKFS.lock();
        if g.is_some() {
            let _ = writeln!(
                log,
                "LUMINA-DESKFS-MOUNT skip=already-mounted (自检域先挂——幂等跳过零重复 format_or_open)"
            );
            return;
        }
    }
    if !block::ready() {
        // 惰性探测：自检域 t56 已探测则就绪直过；fastboot 路径首探
        // （无盘域 ~2e7 轮询窗——延后域单拍预算内承载，t56 前置纪律
        // 注记同源）。
        if !block::init(log) {
            let _ = writeln!(
                log,
                "LUMINA-DESKFS-MOUNT ready=0 reason=ata-identify-failed (无数据盘域 fail-visible——文件命令面降级行)"
            );
            return;
        }
    }
    match meridian::vfs::Lfs::format_or_open(block::DataBlock::arced()) {
        Ok(lfs) => {
            let f = lfs.last_fsck();
            let mut st = DeskFsState {
                lfs,
                cwd: [0; 64],
                clen: 1,
            };
            st.cwd[0] = b'/';
            *DESKFS.lock() = Some(st);
            let _ = writeln!(
                log,
                "LUMINA-DESKFS-MOUNT ready=1 fsck orphans={} bitmap={} cookies={} refmt={} (LFS1 桌面文件域挂载——文件命令/文件管理器/编辑器/持久化闭环承载)",
                f.orphans_freed, f.data_bitmap_fixed, f.cookies_repaired, f.reformatted as u8
            );
        }
        Err(e) => {
            let _ = writeln!(
                log,
                "LUMINA-DESKFS-MOUNT ready=0 reason=format-or-open-{e:?} (挂载拒收——文件命令面降级行)"
            );
        }
    }
}

/// 文件域变更登记（DESKFS_SEQ 递增 + Files 窗脏位——deskcon_key_pump
/// 尾拍消费的单拍重绘谱；live_refresh seq 门控兜底）。
fn deskfs_bump() {
    DESKFS_SEQ.fetch_add(1, Ordering::Release);
    DESKCON_WIN_DIRTY.fetch_or(1 << 1, Ordering::AcqRel);
}

/// 路径词法规范化（cwd + 相对/绝对路径 → 规范绝对路径）：`..` 上溯
/// （越根钳制在根）、`.` 直过、连续/尾随斜杠收编。64 B 界 + 16 段界。
/// LFS 无符号链接——词法即语义（v0 记档）。
fn deskfs_normalize(base: &[u8], path: &[u8], out: &mut [u8; 64]) -> Result<usize, meridian::vfs::FsError> {
    let abs = !path.is_empty() && path[0] == b'/';
    // 拼接域：abs = path；相对 = base + '/' + path（base 恒以 '/' 起）。
    let mut joined = [0u8; 140];
    let mut jl = 0usize;
    let mut join = |s: &[u8]| -> Result<(), meridian::vfs::FsError> {
        for &b in s.iter() {
            if jl >= joined.len() {
                return Err(meridian::vfs::FsError::InvalidPath);
            }
            joined[jl] = b;
            jl += 1;
        }
        Ok(())
    };
    if abs {
        join(path)?;
    } else {
        join(base)?;
        if !path.is_empty() {
            if jl == 0 || joined[jl - 1] != b'/' {
                join(b"/")?;
            }
            join(path)?;
        }
    }
    // 词法折叠：段栈（joined 内偏移）——`..` 弹栈（越根零动作）、`.`
    // 直过、其余压栈。
    let mut segs = [0usize; 16];
    let mut segl = [0usize; 16];
    let mut sp = 0usize;
    let mut i = 0usize;
    while i < jl {
        while i < jl && joined[i] == b'/' {
            i += 1;
        }
        if i >= jl {
            break;
        }
        let s = i;
        while i < jl && joined[i] != b'/' {
            i += 1;
        }
        let l = i - s;
        if &joined[s..i] == b".." {
            if sp > 0 {
                sp -= 1;
            }
        } else if &joined[s..i] != b"." {
            if sp >= 16 {
                return Err(meridian::vfs::FsError::InvalidPath);
            }
            segs[sp] = s;
            segl[sp] = l;
            sp += 1;
        }
    }
    // 重组规范路径（根 = "/"；其余无尾随斜杠）。
    out[0] = b'/';
    let mut ol = 1usize;
    for k in 0..sp {
        let l = segl[k];
        if ol + 1 + l > out.len() {
            return Err(meridian::vfs::FsError::InvalidPath);
        }
        if ol > 1 {
            out[ol] = b'/';
            ol += 1;
        }
        out[ol..ol + l].copy_from_slice(&joined[segs[k]..segs[k] + l]);
        ol += l;
    }
    Ok(ol)
}

/// `DeskFsState` 域内路径解析（→ vnode + 规范绝对路径）：规范化后根起
/// 逐段 lookup（中段非目录自然拒绝）。
fn deskfs_walk(
    st: &DeskFsState,
    path: &[u8],
) -> Result<(u64, [u8; 64], usize), meridian::vfs::FsError> {
    let mut canon = [0u8; 64];
    let clen = deskfs_normalize(&st.cwd[..st.clen], path, &mut canon)?;
    let mut cur = st.lfs.root_vnode();
    let mut i = 1usize;
    while i < clen {
        let mut j = i;
        while j < clen && canon[j] != b'/' {
            j += 1;
        }
        let name = core::str::from_utf8(&canon[i..j])
            .map_err(|_| meridian::vfs::FsError::InvalidPath)?;
        cur = st.lfs.lookup(cur, name)?;
        i = j + 1;
    }
    Ok((cur.0, canon, clen))
}

/// FsError → 控制台短名（fail-visible 行的面孔映射）。
fn deskfs_err_name(e: meridian::vfs::FsError) -> &'static str {
    match e {
        meridian::vfs::FsError::InvalidPath => "invalid-path",
        meridian::vfs::FsError::NotFound => "not-found",
        meridian::vfs::FsError::NotADirectory => "not-a-dir",
        meridian::vfs::FsError::IsDirectory => "is-a-dir",
        meridian::vfs::FsError::AlreadyExists => "exists",
        meridian::vfs::FsError::DirectoryNotEmpty => "dir-not-empty",
        meridian::vfs::FsError::NotSupported => "not-supported",
        meridian::vfs::FsError::Busy => "busy",
        meridian::vfs::FsError::NoSpace => "no-space",
    }
}

/// 错误行组装（"op: <err>" 定长拼装——返回行长；零串接分配）。
fn deskfs_err_line(out: &mut [u8; 48], op: &[u8], e: meridian::vfs::FsError) -> usize {
    let take = op.len().min(24);
    out[..take].copy_from_slice(&op[..take]);
    let name = deskfs_err_name(e).as_bytes();
    let nt = name.len().min(48 - take);
    out[take..take + nt].copy_from_slice(&name[..nt]);
    take + nt
}

/// 父目录 + 末段名解析（mkdir/rm/edit 的 create/unlink 落点）。
/// 末段必须具名（`.`/`..`/空段拒收）。返回 (父 vnode, 末段, 末段长,
/// 规范全路径, 长度)。
#[allow(clippy::type_complexity)]
fn deskfs_split_parent(
    st: &DeskFsState,
    arg: &[u8],
) -> Result<(u64, [u8; 31], usize, [u8; 64], usize), meridian::vfs::FsError> {
    // 尾随斜杠修剪 + 末段界定位。
    let mut end = arg.len();
    while end > 0 && arg[end - 1] == b'/' {
        end -= 1;
    }
    if end == 0 {
        return Err(meridian::vfs::FsError::InvalidPath);
    }
    let mut start = end;
    while start > 0 && arg[start - 1] != b'/' {
        start -= 1;
    }
    let last = &arg[start..end];
    if last.is_empty() || last == b"." || last == b".." || last.len() > 31 {
        return Err(meridian::vfs::FsError::InvalidPath);
    }
    // 父链规范化（根上溯语义经 deskfs_normalize 词法折叠承载）。
    let parent: &[u8] = if start <= 1 { b"" } else { &arg[..start - 1] };
    let mut pcanon = [0u8; 64];
    let plen = if parent.is_empty() {
        pcanon[0] = b'/';
        1
    } else {
        deskfs_normalize(&st.cwd[..st.clen], parent, &mut pcanon)?
    };
    let mut cur = st.lfs.root_vnode();
    let mut i = 1usize;
    while i < plen {
        let mut j = i;
        while j < plen && pcanon[j] != b'/' {
            j += 1;
        }
        let name = core::str::from_utf8(&pcanon[i..j])
            .map_err(|_| meridian::vfs::FsError::InvalidPath)?;
        cur = st.lfs.lookup(cur, name)?;
        i = j + 1;
    }
    // 全路径 = 父规范 + 末段。
    let mut canon = pcanon;
    let mut clen = plen;
    if clen + 1 + last.len() > 64 {
        return Err(meridian::vfs::FsError::InvalidPath);
    }
    if clen > 1 {
        canon[clen] = b'/';
        clen += 1;
    }
    canon[clen..clen + last.len()].copy_from_slice(last);
    clen += last.len();
    let mut lname = [0u8; 31];
    lname[..last.len()].copy_from_slice(last);
    Ok((cur.0, lname, last.len(), canon, clen))
}

/// Files 窗可见行表（首行 `..` 上溯〔根域省略〕+ 目录项行 ≤ 12）。
/// 行 = (名字字节, 长度, 是否目录, 是否上溯行)。返回 (可见行数, 目录
/// 项总数)。readdir 名字典序（Lfs 全量面稳定序——绘制/点击同源）。
fn deskfs_dir_rows(rows: &mut [([u8; 31], u8, bool, bool); 13]) -> (usize, usize) {
    let g = DESKFS.lock();
    let Some(st) = g.as_ref() else {
        return (0, 0);
    };
    let mut vis = 0usize;
    if st.clen > 1 {
        rows[vis].0[..2].copy_from_slice(b"..");
        rows[vis].1 = 2;
        rows[vis].2 = true;
        rows[vis].3 = true;
        vis += 1;
    }
    // cwd 逐段走查（cwd 已规范——免词法折叠直接 lookup）。
    let mut cur = st.lfs.root_vnode();
    let mut i = 1usize;
    while i < st.clen {
        let mut j = i;
        while j < st.clen && st.cwd[j] != b'/' {
            j += 1;
        }
        if let Ok(name) = core::str::from_utf8(&st.cwd[i..j]) {
            if let Ok(v) = st.lfs.lookup(cur, name) {
                cur = v;
            }
        }
        i = j + 1;
    }
    match st.lfs.readdir(cur) {
        Ok(entries) => {
            let total = entries.len();
            for e in entries.iter().take(13 - vis) {
                let nb = e.name.as_bytes();
                let take = nb.len().min(31);
                rows[vis].0 = [0; 31];
                rows[vis].0[..take].copy_from_slice(&nb[..take]);
                rows[vis].1 = take as u8;
                rows[vis].2 = e.kind.is_dir();
                rows[vis].3 = false;
                vis += 1;
            }
            (vis, total)
        }
        Err(_) => (vis, 0),
    }
}

// ---- 控制台文件命令族（DESKCON 持锁域调用——DESKFS 二级锁序贯） ----

/// `pwd`——当前工作目录。
fn deskcon_op_pwd(con: &mut DeskConState) {
    let g = DESKFS.lock();
    match g.as_ref() {
        Some(st) => {
            let mut b = [0u8; 64];
            let take = st.clen.min(64);
            b[..take].copy_from_slice(&st.cwd[..take]);
            con.append(&b[..take]);
        }
        None => con.append(b"fs: lfs1 not mounted"),
    }
}

/// `cd <dir>`——工作目录迁移（目录性闸 + 规范化；缺省 = 根）。
fn deskcon_op_cd(con: &mut DeskConState, arg: &[u8]) {
    let mut g = DESKFS.lock();
    let Some(st) = g.as_mut() else {
        con.append(b"fs: lfs1 not mounted");
        return;
    };
    let target: &[u8] = if arg.is_empty() { b"/" } else { arg };
    let mut changed = false;
    match deskfs_walk(st, target) {
        Ok((v, canon, clen)) => {
            let is_dir = st
                .lfs
                .metadata(meridian::vfs::VnodeId(v))
                .map(|m| m.kind.is_dir())
                .unwrap_or(false);
            if is_dir {
                st.cwd = canon;
                st.clen = clen;
                changed = true;
            } else {
                con.append(b"cd: not a dir");
            }
        }
        Err(e) => {
            let mut eb = [0u8; 48];
            let n = deskfs_err_line(&mut eb, b"cd: ", e);
            con.append(&eb[..n]);
        }
    }
    drop(g);
    if changed {
        deskfs_bump();
    }
}

/// `ls [path]`——目录清单（d/f 谱 + 目录 `/` 后缀 + 文件尺寸；空目录
/// 占位行）。
fn deskcon_op_ls(con: &mut DeskConState, arg: &[u8]) {
    let g = DESKFS.lock();
    let Some(st) = g.as_ref() else {
        con.append(b"fs: lfs1 not mounted");
        return;
    };
    let target: &[u8] = if arg.is_empty() {
        &st.cwd[..st.clen]
    } else {
        arg
    };
    match deskfs_walk(st, target) {
        Ok((v, _, _)) => {
            let vn = meridian::vfs::VnodeId(v);
            match st.lfs.readdir(vn) {
                Ok(entries) => {
                    if entries.is_empty() {
                        con.append(b"(empty)");
                        return;
                    }
                    for e in entries.iter() {
                        let mut lb = [0u8; 56];
                        let nb = e.name.as_bytes();
                        let take = nb.len().min(40);
                        lb[0] = if e.kind.is_dir() { b'd' } else { b'f' };
                        lb[1] = b' ';
                        lb[2..2 + take].copy_from_slice(&nb[..take]);
                        let mut n = 2 + take;
                        if e.kind.is_dir() {
                            lb[n] = b'/';
                            n += 1;
                        } else {
                            let size = st.lfs.metadata(e.vnode).map(|mm| mm.size).unwrap_or(0);
                            lb[n] = b' ';
                            n += 1;
                            n += put_dec(&mut lb[n..], size);
                            lb[n] = b'B';
                            n += 1;
                        }
                        con.append(&lb[..n]);
                    }
                }
                Err(e) => {
                    let mut eb = [0u8; 48];
                    let n = deskfs_err_line(&mut eb, b"ls: ", e);
                    con.append(&eb[..n]);
                }
            }
        }
        Err(e) => {
            let mut eb = [0u8; 48];
            let n = deskfs_err_line(&mut eb, b"ls: ", e);
            con.append(&eb[..n]);
        }
    }
}

/// `cat <file>`——文件内容（≤ 16 行 + 截断记档行；目录拒绝）。
fn deskcon_op_cat(con: &mut DeskConState, arg: &[u8]) {
    if arg.is_empty() {
        con.append(b"usage: cat <file>");
        return;
    }
    let g = DESKFS.lock();
    let Some(st) = g.as_ref() else {
        con.append(b"fs: lfs1 not mounted");
        return;
    };
    match deskfs_walk(st, arg) {
        Ok((v, _, _)) => {
            let vn = meridian::vfs::VnodeId(v);
            match st.lfs.metadata(vn) {
                Ok(m) if m.kind.is_dir() => con.append(b"cat: is a dir"),
                Ok(m) => {
                    let mut data = [0u8; 1536];
                    let mut got = 0usize;
                    while got < data.len() {
                        match st.lfs.read_at(vn, got as u64, &mut data[got..]) {
                            Ok(0) => break,
                            Ok(k) => got += k,
                            Err(_) => break,
                        }
                    }
                    // 行切分（\n 界；≤ 16 行窗 + 溢出记档行）。
                    let mut lines_printed = 0usize;
                    let mut s = 0usize;
                    let mut i = 0usize;
                    while i <= got && lines_printed < 16 {
                        if i == got {
                            if i > s {
                                con.append(&data[s..i]);
                                lines_printed += 1;
                            }
                            break;
                        }
                        if data[i] == b'\n' {
                            if i > s {
                                con.append(&data[s..i]);
                                lines_printed += 1;
                            }
                            s = i + 1;
                        }
                        i += 1;
                    }
                    let total = m.size;
                    if got < total as usize || lines_printed >= 16 {
                        let mut vb = [0u8; 64];
                        vb[..6].copy_from_slice(b"(+more");
                        let mut n = 6usize;
                        vb[n] = b' ';
                        n += 1;
                        n += put_dec(&mut vb[n..], total);
                        vb[n] = b'B';
                        n += 1;
                        vb[n..n + 5].copy_from_slice(b" read");
                        n += 5;
                        vb[n] = b'=';
                        n += 1;
                        n += put_dec(&mut vb[n..], got as u64);
                        con.append(&vb[..n]);
                    }
                }
                Err(e) => {
                    let mut eb = [0u8; 48];
                    let n = deskfs_err_line(&mut eb, b"cat: ", e);
                    con.append(&eb[..n]);
                }
            }
        }
        Err(e) => {
            let mut eb = [0u8; 48];
            let n = deskfs_err_line(&mut eb, b"cat: ", e);
            con.append(&eb[..n]);
        }
    }
}

/// `mkdir <dir>`——目录创建（父目录解析 + create(Dir)）。
fn deskcon_op_mkdir(con: &mut DeskConState, arg: &[u8]) {
    if arg.is_empty() {
        con.append(b"usage: mkdir <dir>");
        return;
    }
    let mut g = DESKFS.lock();
    let Some(st) = g.as_mut() else {
        con.append(b"fs: lfs1 not mounted");
        return;
    };
    let mut created = false;
    match deskfs_split_parent(st, arg) {
        Ok((pv, lname, llen, _, _)) => {
            let name = core::str::from_utf8(&lname[..llen])
                .map_err(|_| meridian::vfs::FsError::InvalidPath)
                .and_then(|n| Ok(n));
            match name {
                Ok(nm) => match st.lfs.create(meridian::vfs::VnodeId(pv), nm, meridian::vfs::NodeKind::Dir) {
                    Ok(_) => {
                        con.append(b"ok");
                        created = true;
                    }
                    Err(e) => {
                        let mut eb = [0u8; 48];
                        let n = deskfs_err_line(&mut eb, b"mkdir: ", e);
                        con.append(&eb[..n]);
                    }
                },
                Err(e) => {
                    let mut eb = [0u8; 48];
                    let n = deskfs_err_line(&mut eb, b"mkdir: ", e);
                    con.append(&eb[..n]);
                }
            }
        }
        Err(e) => {
            let mut eb = [0u8; 48];
            let n = deskfs_err_line(&mut eb, b"mkdir: ", e);
            con.append(&eb[..n]);
        }
    }
    drop(g);
    if created {
        deskfs_bump();
    }
}

/// `rm <name>`——摘除（文件/空目录；目录非空拒绝 fail-visible）。
fn deskcon_op_rm(con: &mut DeskConState, arg: &[u8]) {
    if arg.is_empty() {
        con.append(b"usage: rm <name>");
        return;
    }
    let mut g = DESKFS.lock();
    let Some(st) = g.as_mut() else {
        con.append(b"fs: lfs1 not mounted");
        return;
    };
    let mut removed = false;
    match deskfs_split_parent(st, arg) {
        Ok((pv, lname, llen, _, _)) => {
            match core::str::from_utf8(&lname[..llen]) {
                Ok(nm) => match st.lfs.unlink(meridian::vfs::VnodeId(pv), nm) {
                    Ok(()) => {
                        con.append(b"ok");
                        removed = true;
                    }
                    Err(e) => {
                        let mut eb = [0u8; 48];
                        let n = deskfs_err_line(&mut eb, b"rm: ", e);
                        con.append(&eb[..n]);
                    }
                },
                Err(_) => con.append(b"rm: invalid-path"),
            }
        }
        Err(e) => {
            let mut eb = [0u8; 48];
            let n = deskfs_err_line(&mut eb, b"rm: ", e);
            con.append(&eb[..n]);
        }
    }
    drop(g);
    if removed {
        deskfs_bump();
    }
}

