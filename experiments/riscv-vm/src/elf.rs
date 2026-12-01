const ENTRY: u64 = 0x10000;
const OFFSET: usize = 4096;
const MAX_CODE: usize = 4096;

pub fn image(code: &[u8]) -> Result<Vec<u8>, &'static str> {
    if code.is_empty() || code.len() > MAX_CODE || !code.len().is_multiple_of(4) {
        return Err("Guest tick code must fit in one page");
    }
    // Bare RV64 ELF with one read-only executable segment. No OS imports,
    // relocations, guest allocator, or writable function pointers are needed.
    let host = code.len();
    let segment_len = host + 12;
    let end = OFFSET + segment_len;
    let sections = (end + 7) & !7;
    let strings = b"\0.text\0.shstrtab\0";
    let names = sections + 3 * 64;
    let mut data = vec![0; names + strings.len()];
    macro_rules! write {
        ($at:expr, $value:expr) => {{
            let bytes = $value.to_le_bytes();
            data[$at..$at + bytes.len()].copy_from_slice(&bytes);
        }};
    }
    data[..8].copy_from_slice(b"\x7fELF\x02\x01\x01\0");
    write!(16, 2_u16); // ET_EXEC
    write!(18, 243_u16); // EM_RISCV
    write!(20, 1_u32);
    write!(24, ENTRY);
    write!(32, 64_u64);
    write!(40, sections as u64);
    write!(48, 4_u32); // Double-float ABI
    write!(52, 64_u16);
    write!(54, 56_u16);
    write!(56, 1_u16);
    write!(58, 64_u16);
    write!(60, 3_u16);
    write!(62, 2_u16);
    write!(64, 1_u32); // PT_LOAD
    write!(68, 5_u32); // R-X
    write!(72, OFFSET as u64);
    write!(80, ENTRY);
    write!(88, ENTRY);
    write!(96, segment_len as u64);
    write!(104, segment_len as u64);
    write!(112, 4096_u64);
    data[OFFSET..OFFSET + code.len()].copy_from_slice(code);
    // li a7, 1; ecall; ret. Arguments and results use the RISC-V C ABI.
    write!(OFFSET + host, 0x00100893_u32);
    write!(OFFSET + host + 4, 0x00000073_u32);
    write!(OFFSET + host + 8, 0x00008067_u32);
    let text = sections + 64;
    write!(text, 1_u32);
    write!(text + 4, 1_u32); // SHT_PROGBITS
    write!(text + 8, 6_u64); // SHF_ALLOC | SHF_EXECINSTR
    write!(text + 16, ENTRY);
    write!(text + 24, OFFSET as u64);
    write!(text + 32, segment_len as u64);
    write!(text + 48, 4_u64);
    let shstrtab = sections + 128;
    write!(shstrtab, 7_u32);
    write!(shstrtab + 4, 3_u32); // SHT_STRTAB
    write!(shstrtab + 24, names as u64);
    write!(shstrtab + 32, strings.len() as u64);
    write!(shstrtab + 48, 1_u64);
    data[names..].copy_from_slice(strings);
    Ok(data)
}
