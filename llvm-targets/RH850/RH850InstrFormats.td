//===-- RH850InstrFormats.td - RH850 Instruction Formats ---*- tablegen -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

class InstRH<dag outs, dag ins, string asmstr, list<dag> pattern, int sz>
    : Instruction {
  let Namespace = "RH850";
  dag OutOperandList = outs;
  dag InOperandList = ins;
  let AsmString = asmstr;
  let Pattern = pattern;
  let Size = sz;
}

class InstRH16<dag outs, dag ins, string asmstr, list<dag> pattern>
    : InstRH<outs, ins, asmstr, pattern, 2> {
  field bits<16> Inst;
  field bits<16> SoftFail = 0;
}

class InstRH32<dag outs, dag ins, string asmstr, list<dag> pattern>
    : InstRH<outs, ins, asmstr, pattern, 4> {
  field bits<32> Inst;
  field bits<32> SoftFail = 0;
}

class InstRH48<dag outs, dag ins, string asmstr, list<dag> pattern>
    : InstRH<outs, ins, asmstr, pattern, 6> {
  field bits<48> Inst;
  field bits<48> SoftFail = 0;
}
