//===-- TriCoreInstrFormats.td - TriCore Formats -----------*- tablegen -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

class InstTC<dag outs, dag ins, string asmstr, list<dag> pattern, int sz>
    : Instruction {
  let Namespace = "TriCore";
  dag OutOperandList = outs;
  dag InOperandList = ins;
  let AsmString = asmstr;
  let Pattern = pattern;
  let Size = sz;
}

class InstTC16<dag outs, dag ins, string asmstr, list<dag> pattern>
    : InstTC<outs, ins, asmstr, pattern, 2> {
  field bits<16> Inst;
  field bits<16> SoftFail = 0;
}

class InstTC32<dag outs, dag ins, string asmstr, list<dag> pattern>
    : InstTC<outs, ins, asmstr, pattern, 4> {
  field bits<32> Inst;
  field bits<32> SoftFail = 0;
}
