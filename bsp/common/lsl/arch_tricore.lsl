/*
 * RustAuto Clean-Room TriCore Architecture LSL Definitions
 *
 * Authored from public Infineon TriCore architecture specifications.
 * Provides shared base architecture, FPI bus, and linear address space
 * definitions for bundled AURIX derivative LSL files.
 */

#ifndef __RUSTAUTO_ARCH_TRICORE_LSL__
#define __RUSTAUTO_ARCH_TRICORE_LSL__

architecture TC
{
    endianness
    {
        little;
    }

    bus fpi_bus
    {
        mau = 8;
        width = 32;
    }

    space linear
    {
        id = 1;
        mau = 8;
        map (src_offset = 0x0, dest_offset = 0x0, size = 4G, dest = bus:fpi_bus);
    }
}

architecture TC1V1.6.X extends TC
{
}

architecture TC1V1.6.2 extends TC
{
}

architecture TC1V1.8 extends TC
{
}

#endif
