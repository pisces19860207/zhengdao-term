// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 极简 ELF64（aarch64 小端）解析：仅取用户态 loader 与 tracer 需要的头/程序头/PT_INTERP。
//! 可跨平台编译（宿主机单测不需要 ptrace）。

pub const EM_AARCH64: u16 = 183;
pub const ET_EXEC: u16 = 2;
pub const ET_DYN: u16 = 3;
pub const PT_LOAD: u32 = 1;
pub const PT_INTERP: u32 = 3;
pub const PF_X: u32 = 1;
pub const PF_W: u32 = 2;
pub const PF_R: u32 = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadSegment {
    pub offset: u64,
    pub vaddr: u64,
    pub filesz: u64,
    pub memsz: u64,
    pub flags: u32,
    pub align: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElfInfo {
    pub is_dyn: bool,
    pub e_type: u16,
    pub entry: u64,
    pub phoff: u64,
    pub phentsize: u16,
    pub phnum: u16,
    pub interp: Option<Vec<u8>>,
    pub loads: Vec<LoadSegment>,
    /// 主程序头在内存里的地址相对值（pass 给 AT_PHDR 时还需要加 load_bias）
    pub phdr_vaddr_in_file: Option<u64>,
}

pub fn is_elf(bytes: &[u8]) -> bool {
    bytes.len() >= 4 && bytes[0] == 0x7f && bytes[1] == b'E' && bytes[2] == b'L' && bytes[3] == b'F'
}

fn rd_u16(b: &[u8], off: usize) -> Option<u16> {
    b.get(off..off + 2).map(|s| u16::from_le_bytes([s[0], s[1]]))
}
fn rd_u32(b: &[u8], off: usize) -> Option<u32> {
    b.get(off..off + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}
fn rd_u64(b: &[u8], off: usize) -> Option<u64> {
    b.get(off..off + 8).map(|s| {
        u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]])
    })
}

/// 解析 ELF64 小端 aarch64；非法/不支持返回 Err(字符串)。
pub fn parse(bytes: &[u8]) -> Result<ElfInfo, &'static str> {
    if !is_elf(bytes) {
        return Err("not ELF");
    }
    if bytes.len() < 64 {
        return Err("truncated ELF header");
    }
    if bytes[4] != 2 {
        return Err("not ELF64");
    }
    if bytes[5] != 1 {
        return Err("not little-endian");
    }
    let e_type = rd_u16(bytes, 16).ok_or("bad header")?;
    if e_type != ET_EXEC && e_type != ET_DYN {
        return Err("unsupported ELF type");
    }
    let e_machine = rd_u16(bytes, 18).ok_or("bad header")?;
    if e_machine != EM_AARCH64 {
        return Err("not aarch64");
    }
    let entry = rd_u64(bytes, 24).ok_or("bad header")?;
    let phoff = rd_u64(bytes, 32).ok_or("bad header")?;
    let phentsize = rd_u16(bytes, 54).ok_or("bad header")?;
    let phnum = rd_u16(bytes, 56).ok_or("bad header")?;
    if phentsize < 56 || phnum as usize > 1024 {
        return Err("bad program header table");
    }
    let mut loads = Vec::new();
    let mut interp = None;
    let mut phdr_vaddr_in_file = None;
    for i in 0..phnum {
        let base = (phoff as usize)
            .checked_add(i as usize * phentsize as usize)
            .ok_or("bad phoff")?;
        let p_type = rd_u32(bytes, base).ok_or("truncated phdr")?;
        let p_flags = rd_u32(bytes, base + 4).ok_or("truncated phdr")?;
        let p_offset = rd_u64(bytes, base + 8).ok_or("truncated phdr")?;
        let p_vaddr = rd_u64(bytes, base + 16).ok_or("truncated phdr")?;
        let p_filesz = rd_u64(bytes, base + 32).ok_or("truncated phdr")?;
        let p_memsz = rd_u64(bytes, base + 40).ok_or("truncated phdr")?;
        let p_align = rd_u64(bytes, base + 48).ok_or("truncated phdr")?;
        match p_type {
            PT_LOAD => {
                // 畸形 ELF：段在文件里的字节数不可能大于内存里的字节数，提前拒绝，
                // 避免 loader 按 filesz 拷贝越界或按 memsz 算地址时踩到异常值。
                if p_filesz > p_memsz {
                    return Err("segment filesz > memsz");
                }
                loads.push(LoadSegment {
                    offset: p_offset,
                    vaddr: p_vaddr,
                    filesz: p_filesz,
                    memsz: p_memsz,
                    flags: p_flags,
                    align: p_align,
                });
            }
            PT_INTERP => {
                let start = p_offset as usize;
                let end = start
                    .checked_add(p_filesz as usize)
                    .filter(|e| *e <= bytes.len())
                    .ok_or("truncated PT_INTERP")?;
                let raw = &bytes[start..end];
                let nul = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
                let raw = &raw[..nul];
                if !raw.is_empty() {
                    interp = Some(raw.to_vec());
                }
            }
            _ => {}
        }
    }
    if loads.is_empty() {
        return Err("no PT_LOAD");
    }
    // 找包含 phoff 的 PT_LOAD，计算 AT_PHDR 相对虚拟地址
    for seg in &loads {
        if phoff >= seg.offset && phoff < seg.offset.saturating_add(seg.filesz) {
            if let Some(v) = seg.vaddr.checked_add(phoff - seg.offset) {
                phdr_vaddr_in_file = Some(v);
            }
            break;
        }
    }
    Ok(ElfInfo {
        is_dyn: e_type == ET_DYN,
        e_type,
        entry,
        phoff,
        phentsize,
        phnum,
        interp,
        loads,
        phdr_vaddr_in_file,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_elf() {
        assert!(!is_elf(b"#!/bin/sh\n"));
        assert!(parse(b"hello").is_err());
    }

    #[test]
    fn parses_minimal_elf() {
        let mut b = vec![0u8; 64 + 56];
        b[0..4].copy_from_slice(b"\x7fELF");
        b[4] = 2;
        b[5] = 1;
        b[16..18].copy_from_slice(&ET_DYN.to_le_bytes());
        b[18..20].copy_from_slice(&EM_AARCH64.to_le_bytes());
        b[24..32].copy_from_slice(&0x1234u64.to_le_bytes());
        b[32..40].copy_from_slice(&64u64.to_le_bytes());
        b[54..56].copy_from_slice(&56u16.to_le_bytes());
        b[56..58].copy_from_slice(&1u16.to_le_bytes());
        let base = 64;
        b[base..base + 4].copy_from_slice(&PT_LOAD.to_le_bytes());
        b[base + 4..base + 8].copy_from_slice(&(PF_R | PF_X).to_le_bytes());
        b[base + 8..base + 16].copy_from_slice(&0u64.to_le_bytes());
        b[base + 16..base + 24].copy_from_slice(&0u64.to_le_bytes());
        b[base + 32..base + 40].copy_from_slice(&120u64.to_le_bytes());
        b[base + 40..base + 48].copy_from_slice(&120u64.to_le_bytes());
        b[base + 48..base + 56].copy_from_slice(&4096u64.to_le_bytes());
        let info = parse(&b).unwrap();
        assert!(info.is_dyn);
        assert_eq!(info.entry, 0x1234);
        assert_eq!(info.loads.len(), 1);
        assert_eq!(info.phdr_vaddr_in_file, Some(64));
    }

    #[test]
    fn rejects_segment_with_filesz_greater_than_memsz() {
        let mut b = vec![0u8; 64 + 56];
        b[0..4].copy_from_slice(b"\x7fELF");
        b[4] = 2;
        b[5] = 1;
        b[16..18].copy_from_slice(&ET_EXEC.to_le_bytes());
        b[18..20].copy_from_slice(&EM_AARCH64.to_le_bytes());
        b[32..40].copy_from_slice(&64u64.to_le_bytes());
        b[54..56].copy_from_slice(&56u16.to_le_bytes());
        b[56..58].copy_from_slice(&1u16.to_le_bytes());
        let base = 64;
        b[base..base + 4].copy_from_slice(&PT_LOAD.to_le_bytes());
        b[base + 32..base + 40].copy_from_slice(&999u64.to_le_bytes());
        b[base + 40..base + 48].copy_from_slice(&120u64.to_le_bytes());
        assert!(parse(&b).is_err());
    }
}
