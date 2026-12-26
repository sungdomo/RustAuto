# GDB starter init for examples/cargo-c-ffi-demo
# Terminal 1: RUSTAUTO_GDB=1 cargo +rustauto run --target tricore-tc162-unknown-none-eabi
# Terminal 2: gdb-multiarch -x .gdbinit target/tricore-tc162-unknown-none-eabi/debug/cargo-c-ffi-demo

set pagination off
set confirm off
set print pretty on
target remote localhost:1234
break rust_main
break _halt
