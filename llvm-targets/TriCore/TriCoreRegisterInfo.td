//===-- TriCoreRegisterInfo.td - TriCore Register defs -----*- tablegen -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

let Namespace = "TriCore" in {

def subreg_even : SubRegIndex<32, 0>;
def subreg_odd  : SubRegIndex<32, 32>;

class TriCoreReg<bits<16> Enc, string n, list<string> alt = []>
    : Register<n, alt> {
  let HWEncoding = Enc;
}

class TriCoreDataReg<bits<16> Enc, string n> : TriCoreReg<Enc, n>;
class TriCoreAddrReg<bits<16> Enc, string n, list<string> alt = []>
    : TriCoreReg<Enc, n, alt>;

class TriCoreExtReg<bits<16> Enc, string n, list<Register> subregs>
    : RegisterWithSubRegs<n, subregs> {
  let HWEncoding = Enc;
  let SubRegIndices = [subreg_even, subreg_odd];
  let CoveredBySubRegs = 1;
}

// 16 Data Registers (D0-D15), DWARF IDs 0..15
foreach i = 0-15 in {
  def D#i : TriCoreDataReg<i, "d"#i>, DwarfRegNum<[i]>;
}

// 16 Address Registers (A0-A15), DWARF IDs 16..31
def A0  : TriCoreAddrReg<0,  "a0">,        DwarfRegNum<[16]>;
def A1  : TriCoreAddrReg<1,  "a1">,        DwarfRegNum<[17]>;
def A2  : TriCoreAddrReg<2,  "a2">,        DwarfRegNum<[18]>;
def A3  : TriCoreAddrReg<3,  "a3">,        DwarfRegNum<[19]>;
def A4  : TriCoreAddrReg<4,  "a4">,        DwarfRegNum<[20]>;
def A5  : TriCoreAddrReg<5,  "a5">,        DwarfRegNum<[21]>;
def A6  : TriCoreAddrReg<6,  "a6">,        DwarfRegNum<[22]>;
def A7  : TriCoreAddrReg<7,  "a7">,        DwarfRegNum<[23]>;
def A8  : TriCoreAddrReg<8,  "a8">,        DwarfRegNum<[24]>;
def A9  : TriCoreAddrReg<9,  "a9">,        DwarfRegNum<[25]>;
def A10 : TriCoreAddrReg<10, "a10", ["sp"]>, DwarfRegNum<[26]>;
def A11 : TriCoreAddrReg<11, "a11", ["ra"]>, DwarfRegNum<[27]>;
def A12 : TriCoreAddrReg<12, "a12">,       DwarfRegNum<[28]>;
def A13 : TriCoreAddrReg<13, "a13">,       DwarfRegNum<[29]>;
def A14 : TriCoreAddrReg<14, "a14">,       DwarfRegNum<[30]>;
def A15 : TriCoreAddrReg<15, "a15">,       DwarfRegNum<[31]>;

// 64-bit Extended Data Register Pairs (E0, E2, ..., E14)
def E0  : TriCoreExtReg<0,  "e0",  [D0,  D1]>;
def E2  : TriCoreExtReg<2,  "e2",  [D2,  D3]>;
def E4  : TriCoreExtReg<4,  "e4",  [D4,  D5]>;
def E6  : TriCoreExtReg<6,  "e6",  [D6,  D7]>;
def E8  : TriCoreExtReg<8,  "e8",  [D8,  D9]>;
def E10 : TriCoreExtReg<10, "e10", [D10, D11]>;
def E12 : TriCoreExtReg<12, "e12", [D12, D13]>;
def E14 : TriCoreExtReg<14, "e14", [D14, D15]>;

// 64-bit Extended Address Register Pairs (P0, P2, ..., P14)
def P0  : TriCoreExtReg<0,  "p0",  [A0,  A1]>;
def P2  : TriCoreExtReg<2,  "p2",  [A2,  A3]>;
def P4  : TriCoreExtReg<4,  "p4",  [A4,  A5]>;
def P6  : TriCoreExtReg<6,  "p6",  [A6,  A7]>;
def P8  : TriCoreExtReg<8,  "p8",  [A8,  A9]>;
def P10 : TriCoreExtReg<10, "p10", [A10, A11]>;
def P12 : TriCoreExtReg<12, "p12", [A12, A13]>;
def P14 : TriCoreExtReg<14, "p14", [A14, A15]>;

// Program Status Word (carry/sticky/overflow implicit register)
def PSW : TriCoreReg<0, "psw">;

// Register Classes
def DataRegs : RegisterClass<"TriCore", [i32, f32], 32, (add
  D0, D1, D2, D3, D4, D5, D6, D7,
  D8, D9, D10, D11, D12, D13, D14, D15
)>;

def AddrRegs : RegisterClass<"TriCore", [i32], 32, (add
  A2, A3, A4, A5, A6, A7,
  A12, A13, A14, A15,
  A0, A1, A8, A9, A10, A11
)>;

def ExtRegs : RegisterClass<"TriCore", [untyped, i64, f64], 64, (add
  E0, E2, E4, E6, E8, E10, E12, E14
)> {
  let Size = 64;
}

def PairAddrRegs : RegisterClass<"TriCore", [i64], 64, (add
  P0, P2, P4, P6, P8, P10, P12, P14
)>;

} // Namespace = "TriCore"
