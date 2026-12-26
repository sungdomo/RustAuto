# GDB starter init for examples/cargo-std-demo
# Terminal 1: RUSTAUTO_GDB=1 cargo +rustauto run --target tricore-tc162-unknown-rustauto-eabi
# Terminal 2: gdb-multiarch -x .gdbinit target/tricore-tc162-unknown-rustauto-eabi/debug/cargo-std-demo

set pagination off
set confirm off
set print pretty on
target remote localhost:1234
break main
break _halt
