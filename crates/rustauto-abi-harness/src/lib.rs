#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiType {
    I8,
    I16,
    I32,
    U32,
    F32,
    I64,
    U64,
    F64,
    Ptr,
    Struct { size: u32, align: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgLoc {
    Reg(&'static str),
    RegPair(&'static str, &'static str),
    IndirectReg(&'static str),
    Stack { offset: u32, size: u32 },
}

pub fn assign_tricore_eabi_args(params: &[AbiType]) -> Vec<ArgLoc> {
    const D_REGS: [&str; 4] = ["d4", "d5", "d6", "d7"];
    const A_REGS: [&str; 4] = ["a4", "a5", "a6", "a7"];

    let mut d_used = [false; 4];
    let mut a_used = [false; 4];
    let mut stack_off = 0u32;
    let mut out = Vec::with_capacity(params.len());

    let alloc_d = |d_used: &mut [bool; 4]| -> Option<&'static str> {
        for (idx, used) in d_used.iter_mut().enumerate() {
            if !*used {
                *used = true;
                return Some(D_REGS[idx]);
            }
        }
        None
    };

    let alloc_a = |a_used: &mut [bool; 4]| -> Option<&'static str> {
        for (idx, used) in a_used.iter_mut().enumerate() {
            if !*used {
                *used = true;
                return Some(A_REGS[idx]);
            }
        }
        None
    };

    let alloc_e = |d_used: &mut [bool; 4]| -> Option<&'static str> {
        if !d_used[0] && !d_used[1] {
            d_used[0] = true;
            d_used[1] = true;
            Some("e4")
        } else if !d_used[2] && !d_used[3] {
            d_used[2] = true;
            d_used[3] = true;
            Some("e6")
        } else {
            None
        }
    };

    for ty in params {
        match *ty {
            AbiType::Ptr => {
                if let Some(reg) = alloc_a(&mut a_used) {
                    out.push(ArgLoc::Reg(reg));
                } else {
                    out.push(ArgLoc::Stack {
                        offset: stack_off,
                        size: 4,
                    });
                    stack_off += 4;
                }
            }
            AbiType::I8 | AbiType::I16 | AbiType::I32 | AbiType::U32 | AbiType::F32 => {
                if let Some(reg) = alloc_d(&mut d_used) {
                    out.push(ArgLoc::Reg(reg));
                } else {
                    out.push(ArgLoc::Stack {
                        offset: stack_off,
                        size: 4,
                    });
                    stack_off += 4;
                }
            }
            AbiType::I64 | AbiType::U64 | AbiType::F64 => {
                if let Some(reg) = alloc_e(&mut d_used) {
                    out.push(ArgLoc::Reg(reg));
                } else {
                    out.push(ArgLoc::Stack {
                        offset: stack_off,
                        size: 8,
                    });
                    stack_off += 8;
                }
            }
            AbiType::Struct { size, .. } if size <= 4 => {
                if let Some(reg) = alloc_d(&mut d_used) {
                    out.push(ArgLoc::Reg(reg));
                } else {
                    out.push(ArgLoc::Stack {
                        offset: stack_off,
                        size: 4,
                    });
                    stack_off += 4;
                }
            }
            AbiType::Struct { size, .. } if size <= 8 => {
                if let Some(reg) = alloc_e(&mut d_used) {
                    out.push(ArgLoc::Reg(reg));
                } else {
                    out.push(ArgLoc::Stack {
                        offset: stack_off,
                        size: 8,
                    });
                    stack_off += 8;
                }
            }
            AbiType::Struct { .. } => {
                if let Some(reg) = alloc_a(&mut a_used) {
                    out.push(ArgLoc::IndirectReg(reg));
                } else {
                    out.push(ArgLoc::Stack {
                        offset: stack_off,
                        size: 4,
                    });
                    stack_off += 4;
                }
            }
        }
    }

    out
}

pub fn assign_tricore_eabi_return(ret: &AbiType) -> ArgLoc {
    match *ret {
        AbiType::Ptr => ArgLoc::Reg("a2"),
        AbiType::I8 | AbiType::I16 | AbiType::I32 | AbiType::U32 | AbiType::F32 => {
            ArgLoc::Reg("d2")
        }
        AbiType::I64 | AbiType::U64 | AbiType::F64 => ArgLoc::Reg("e2"),
        AbiType::Struct { size, .. } if size <= 4 => ArgLoc::Reg("d2"),
        AbiType::Struct { size, .. } if size <= 8 => ArgLoc::Reg("e2"),
        AbiType::Struct { .. } => ArgLoc::IndirectReg("a2"),
    }
}

/// Models RustAuto's **RH850 ELF-EABI** argument register and stack assignment
/// (`r6`–`r9`, even-aligned 64-bit register pairs `r6:r7`/`r8:r9` skipping `r7`
/// after a 32-bit argument, and 4-byte stack spills).
///
/// Despite the historical `ccrh` function name, this oracle reflects RustAuto's
/// ELF-EABI lowering rather than full Renesas CC-RH rules (for example, CC-RH
/// V2.08.00 packs a 64-bit argument after a 32-bit argument into unaligned
/// `r7:r8`). See `docs/abi/RH850_ABI.md` and `qualification/ABI_INTEROP.md`
/// for the verified compatible subset and documented divergences.
pub fn assign_rh850_ccrh_args(params: &[AbiType]) -> Vec<ArgLoc> {
    const GPRS: [&str; 4] = ["r6", "r7", "r8", "r9"];
    let mut next_gpr = 0usize;
    let mut stack_off = 0u32;
    let mut spilled = false;
    let mut out = Vec::with_capacity(params.len());

    for ty in params {
        match *ty {
            AbiType::I8
            | AbiType::I16
            | AbiType::I32
            | AbiType::U32
            | AbiType::F32
            | AbiType::Ptr => {
                if !spilled && next_gpr < GPRS.len() {
                    out.push(ArgLoc::Reg(GPRS[next_gpr]));
                    next_gpr += 1;
                } else {
                    spilled = true;
                    out.push(ArgLoc::Stack {
                        offset: stack_off,
                        size: 4,
                    });
                    stack_off += 4;
                }
            }
            AbiType::I64 | AbiType::U64 | AbiType::F64 => {
                let aligned = if next_gpr % 2 == 1 {
                    next_gpr + 1
                } else {
                    next_gpr
                };
                if !spilled && aligned + 1 < GPRS.len() {
                    out.push(ArgLoc::RegPair(GPRS[aligned], GPRS[aligned + 1]));
                    next_gpr = aligned + 2;
                } else {
                    spilled = true;
                    out.push(ArgLoc::Stack {
                        offset: stack_off,
                        size: 8,
                    });
                    stack_off += 8;
                }
            }
            AbiType::Struct { size, align } => {
                let words = size.div_ceil(4).max(1);
                let align_words = align.div_ceil(4).max(1);
                if align_words >= 2 && next_gpr % 2 == 1 {
                    next_gpr += 1;
                }
                if !spilled && words == 1 && next_gpr < GPRS.len() {
                    out.push(ArgLoc::Reg(GPRS[next_gpr]));
                    next_gpr += 1;
                } else if !spilled && words == 2 && next_gpr + 1 < GPRS.len() {
                    out.push(ArgLoc::RegPair(GPRS[next_gpr], GPRS[next_gpr + 1]));
                    next_gpr += 2;
                } else {
                    spilled = true;
                    let aligned_bytes = words * 4;
                    out.push(ArgLoc::Stack {
                        offset: stack_off,
                        size: aligned_bytes,
                    });
                    stack_off += aligned_bytes;
                }
            }
        }
    }

    out
}

pub fn assign_rh850_ccrh_native_args(params: &[AbiType]) -> Vec<ArgLoc> {
    const GPRS: [&str; 4] = ["r6", "r7", "r8", "r9"];
    let mut next_gpr = 0usize;
    let mut stack_off = 0u32;
    let mut spilled = false;
    let mut out = Vec::with_capacity(params.len());

    for ty in params {
        match *ty {
            AbiType::I8
            | AbiType::I16
            | AbiType::I32
            | AbiType::U32
            | AbiType::F32
            | AbiType::Ptr => {
                if !spilled && next_gpr < GPRS.len() {
                    out.push(ArgLoc::Reg(GPRS[next_gpr]));
                    next_gpr += 1;
                } else {
                    spilled = true;
                    out.push(ArgLoc::Stack {
                        offset: stack_off,
                        size: 4,
                    });
                    stack_off += 4;
                }
            }
            AbiType::I64 | AbiType::U64 | AbiType::F64 => {
                // Renesas CC-RH packs 64-bit args into consecutive GPRs (including r7:r8).
                if !spilled && next_gpr + 1 < GPRS.len() {
                    out.push(ArgLoc::RegPair(GPRS[next_gpr], GPRS[next_gpr + 1]));
                    next_gpr += 2;
                } else {
                    spilled = true;
                    out.push(ArgLoc::Stack {
                        offset: stack_off,
                        size: 8,
                    });
                    stack_off += 8;
                }
            }
            AbiType::Struct { size, .. } => {
                let words = size.div_ceil(4).max(1);
                if !spilled && words == 1 && next_gpr < GPRS.len() {
                    out.push(ArgLoc::Reg(GPRS[next_gpr]));
                    next_gpr += 1;
                } else if !spilled && words == 2 && next_gpr + 1 < GPRS.len() {
                    out.push(ArgLoc::RegPair(GPRS[next_gpr], GPRS[next_gpr + 1]));
                    next_gpr += 2;
                } else {
                    spilled = true;
                    let aligned_bytes = words * 4;
                    out.push(ArgLoc::Stack {
                        offset: stack_off,
                        size: aligned_bytes,
                    });
                    stack_off += aligned_bytes;
                }
            }
        }
    }

    out
}

pub fn assign_rh850_ccrh_native_return(ret: &AbiType) -> ArgLoc {
    match *ret {
        AbiType::I8 | AbiType::I16 | AbiType::I32 | AbiType::U32 | AbiType::F32 | AbiType::Ptr => {
            ArgLoc::Reg("r10")
        }
        AbiType::I64 | AbiType::U64 | AbiType::F64 => ArgLoc::RegPair("r10", "r11"),
        // Renesas CC-RH returns all structs (including <= 8B) via hidden sret ptr in r6.
        AbiType::Struct { .. } => ArgLoc::IndirectReg("r6"),
    }
}

/// Models RustAuto's **RH850 ELF-EABI** return-value register assignment
/// (`r10` for 32-bit scalars/pointers and `<= 4B` structs, `r10:r11` for 64-bit
/// scalars and `<= 8B` structs, and indirect `sret` for larger structs).
///
/// Despite the historical `ccrh` function name, this oracle reflects RustAuto's
/// ELF-EABI lowering rather than full Renesas CC-RH rules (CC-RH V2.08.00
/// returns `<= 8B` structs via a hidden `sret` pointer in `r6`). See
/// `docs/abi/RH850_ABI.md` and `qualification/ABI_INTEROP.md`.
pub fn assign_rh850_ccrh_return(ret: &AbiType) -> ArgLoc {
    match *ret {
        AbiType::I8 | AbiType::I16 | AbiType::I32 | AbiType::U32 | AbiType::F32 | AbiType::Ptr => {
            ArgLoc::Reg("r10")
        }
        AbiType::I64 | AbiType::U64 | AbiType::F64 => ArgLoc::RegPair("r10", "r11"),
        AbiType::Struct { size, .. } if size <= 4 => ArgLoc::Reg("r10"),
        AbiType::Struct { size, .. } if size <= 8 => ArgLoc::RegPair("r10", "r11"),
        AbiType::Struct { .. } => ArgLoc::IndirectReg("r10"),
    }
}

fn c_type_name(ty: &AbiType) -> &'static str {
    match ty {
        AbiType::I8 => "int8_t",
        AbiType::I16 => "int16_t",
        AbiType::I32 => "int32_t",
        AbiType::U32 => "uint32_t",
        AbiType::F32 => "float",
        AbiType::I64 => "int64_t",
        AbiType::U64 => "uint64_t",
        AbiType::F64 => "double",
        AbiType::Ptr => "const void *",
        AbiType::Struct { .. } => "struct rustauto_agg",
    }
}

fn rust_type_name(ty: &AbiType) -> &'static str {
    match ty {
        AbiType::I8 => "i8",
        AbiType::I16 => "i16",
        AbiType::I32 => "i32",
        AbiType::U32 => "u32",
        AbiType::F32 => "f32",
        AbiType::I64 => "i64",
        AbiType::U64 => "u64",
        AbiType::F64 => "f64",
        AbiType::Ptr => "*const core::ffi::c_void",
        AbiType::Struct { .. } => "RustAutoAgg",
    }
}

fn rust_default_return_expr(ty: &AbiType) -> &'static str {
    match ty {
        AbiType::I8 | AbiType::I16 | AbiType::I32 | AbiType::U32 | AbiType::I64 | AbiType::U64 => {
            "0"
        }
        AbiType::F32 | AbiType::F64 => "0.0",
        AbiType::Ptr => "core::ptr::null()",
        AbiType::Struct { .. } => "RustAutoAgg::default()",
    }
}

pub fn generate_ffi_test_pair(
    case_name: &str,
    params: &[AbiType],
    ret: &AbiType,
) -> (String, String) {
    let c_params: Vec<String> = params
        .iter()
        .enumerate()
        .map(|(i, t)| format!("{} p{i}", c_type_name(t)))
        .collect();
    let r_params: Vec<String> = params
        .iter()
        .enumerate()
        .map(|(i, t)| format!("p{i}: {}", rust_type_name(t)))
        .collect();

    let c_src = format!(
        "#include <stdint.h>\n\n\
         extern {ret_c} rust_{case_name}({params_c});\n",
        ret_c = c_type_name(ret),
        params_c = if c_params.is_empty() {
            "void".to_string()
        } else {
            c_params.join(", ")
        }
    );

    let r_unused = params
        .iter()
        .enumerate()
        .map(|(i, _)| format!("    let _ = p{i};\n"))
        .collect::<String>();

    let r_src = format!(
        "#[unsafe(no_mangle)]\n\
         pub extern \"C\" fn rust_{case_name}({params_r}) -> {ret_r} {{\n\
         {r_unused}    {ret_expr}\n\
         }}\n",
        params_r = r_params.join(", "),
        ret_r = rust_type_name(ret),
        ret_expr = rust_default_return_expr(ret),
    );

    (c_src, r_src)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tricore_splits_addr_and_data_and_e_pairs() {
        let params = [
            AbiType::Ptr,
            AbiType::I32,
            AbiType::Ptr,
            AbiType::I64,
            AbiType::I32,
            AbiType::I32,
            AbiType::Ptr,
            AbiType::Ptr,
            AbiType::Ptr,
        ];
        let locs = assign_tricore_eabi_args(&params);
        assert_eq!(
            locs,
            vec![
                ArgLoc::Reg("a4"),
                ArgLoc::Reg("d4"),
                ArgLoc::Reg("a5"),
                // d4 is taken, so e4 is unavailable; 64-bit goes to e6 (d6:d7)
                ArgLoc::Reg("e6"),
                ArgLoc::Reg("d5"),
                // d4..d7 all occupied -> stack
                ArgLoc::Stack { offset: 0, size: 4 },
                ArgLoc::Reg("a6"),
                ArgLoc::Reg("a7"),
                ArgLoc::Stack { offset: 4, size: 4 },
            ]
        );
        assert_eq!(assign_tricore_eabi_return(&AbiType::Ptr), ArgLoc::Reg("a2"));
        assert_eq!(assign_tricore_eabi_return(&AbiType::I64), ArgLoc::Reg("e2"));
    }

    #[test]
    fn rh850_ccrh_shared_gprs_and_spill() {
        let params = [AbiType::Ptr, AbiType::I64, AbiType::U32, AbiType::I32];
        let locs = assign_rh850_ccrh_args(&params);
        assert_eq!(
            locs,
            vec![
                ArgLoc::Reg("r6"),
                // r7 skipped for aligned 64-bit pair r8:r9
                ArgLoc::RegPair("r8", "r9"),
                ArgLoc::Stack { offset: 0, size: 4 },
                ArgLoc::Stack { offset: 4, size: 4 },
            ]
        );
        assert_eq!(
            assign_rh850_ccrh_return(&AbiType::U64),
            ArgLoc::RegPair("r10", "r11")
        );
    }

    #[test]
    fn rh850_ccrh_native_unaligned_pair_and_small_struct_sret() {
        let params = [AbiType::I32, AbiType::I64, AbiType::U32, AbiType::I32];
        let locs = assign_rh850_ccrh_native_args(&params);
        assert_eq!(
            locs,
            vec![
                ArgLoc::Reg("r6"),
                // CC-RH packs 64-bit arg into unaligned r7:r8 after 32-bit arg
                ArgLoc::RegPair("r7", "r8"),
                ArgLoc::Reg("r9"),
                ArgLoc::Stack { offset: 0, size: 4 },
            ]
        );
        assert_eq!(
            assign_rh850_ccrh_native_return(&AbiType::Struct { size: 8, align: 4 }),
            ArgLoc::IndirectReg("r6")
        );
    }

    #[test]
    fn ffi_test_pair_generation() {
        let (c_src, r_src) =
            generate_ffi_test_pair("add_ptr", &[AbiType::Ptr, AbiType::I32], &AbiType::I32);
        assert!(c_src.contains("extern int32_t rust_add_ptr(const void * p0, int32_t p1);"));
        assert!(r_src.contains("#[unsafe(no_mangle)]"));
        assert!(r_src.contains(
            "pub extern \"C\" fn rust_add_ptr(p0: *const core::ffi::c_void, p1: i32) -> i32"
        ));
        assert!(!r_src.contains("todo!"));
        assert!(r_src.contains("    0\n}"));
    }
}
