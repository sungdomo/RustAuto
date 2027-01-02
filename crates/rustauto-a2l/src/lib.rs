//! Zero-dependency ASAP2 (`.a2l`) ECU calibration synchronizer and CI drift checker.
//!
//! Resolves `MEASUREMENT`, `CHARACTERISTIC`, and `AXIS_PTS` blocks against linked
//! TriCore (`EM_TRICORE`) and RH850 (`EM_V800`) ELF32 binaries using DWARF v4/v5
//! debug metadata (with `.symtab` fallback for flat symbols), updates `ECU_ADDRESS`
//! and optional `DATATYPE`/`MATRIX_DIM`/`BIT_MASK` fields while preserving comments,
//! whitespace, `IF_DATA` XCP/CCP blocks, `COMPU_METHOD`, and `RECORD_LAYOUT` definitions.

pub mod generate;
pub mod parser;
pub mod sync;

pub use generate::{
    A2lGenerateOptions, A2lGenerateOutput, A2lGenerateReport, A2lMemorySegment,
    generate_a2l_multi_elf, generate_a2l_str,
};
pub use parser::{
    A2lBlock, A2lBlockKind, AddressField, BitMaskField, DataTypeField, IncludeDirective,
    MatrixDimField, ParsedA2l, RecordLayoutInfo, Span, SymbolLink, parse_a2l,
};
pub use sync::{
    A2lDataType, A2lDiagnostic, A2lFileSyncOutput, A2lGraphSyncOutput, A2lSyncOptions,
    A2lSyncOutput, A2lSyncReport, DiagnosticKind, DiagnosticSeverity, SymbolOrigin,
    sync_a2l_file_multi_elf, sync_a2l_multi_elf, sync_a2l_str,
};
