/*
 * RustAuto Clean-Room AURIX TC27x (TC1.6P/TC1.6E, CPU0..CPU2) Derivative LSL
 *
 * Authored from public Infineon AURIX TC27x hardware memory maps:
 *   PFLASH0 : 0x8000_0000 (2 MiB)
 *   PFLASH1 : 0x8020_0000 (2 MiB)
 *   DSPR0   : 0x7000_0000 (112 KiB)
 *   DSPR1   : 0x6000_0000 (120 KiB)
 *   DSPR2   : 0x5000_0000 (120 KiB)
 *   PSPR0   : 0x7010_0000 (24 KiB)
 *   PSPR1   : 0x6010_0000 (32 KiB)
 *   PSPR2   : 0x5010_0000 (32 KiB)
 *   LMU     : 0xB000_0000 (32 KiB, non-cached Segment B)
 */

#ifndef __RUSTAUTO_TC27X_LSL__
#define __RUSTAUTO_TC27X_LSL__

include "arch_tricore.lsl";

processor mpe
{
    derivative = tc27x;
}

derivative tc27x
{
    core tc0
    {
        architecture = TC1V1.6.X;
        space_id_offset = 100;
        copytable_space = vtc:linear;

        memory PFLASH0
        {
            mau = 8;
            size = 2M;
            type = rom;
            map (dest = bus:tc0:fpi_bus, dest_offset = 0x80000000, size = 2M);
        }

        memory PFLASH1
        {
            mau = 8;
            size = 2M;
            type = rom;
            map (dest = bus:tc0:fpi_bus, dest_offset = 0x80200000, size = 2M);
        }

        memory DSPR0
        {
            mau = 8;
            size = 112K;
            type = ram;
            map (dest = bus:tc0:fpi_bus, dest_offset = 0x70000000, size = 112K);
        }

        memory PSPR0
        {
            mau = 8;
            size = 24K;
            type = ram;
            map (dest = bus:tc0:fpi_bus, dest_offset = 0x70100000, size = 24K);
        }

        memory LMU
        {
            mau = 8;
            size = 32K;
            type = ram;
            map (dest = bus:tc0:fpi_bus, dest_offset = 0xB0000000, size = 32K);
        }
    }

    core tc1
    {
        architecture = TC1V1.6.X;
        space_id_offset = 200;

        memory DSPR1
        {
            mau = 8;
            size = 120K;
            type = ram;
            map (dest = bus:tc1:fpi_bus, dest_offset = 0x60000000, size = 120K);
        }

        memory PSPR1
        {
            mau = 8;
            size = 32K;
            type = ram;
            map (dest = bus:tc1:fpi_bus, dest_offset = 0x60100000, size = 32K);
        }
    }

    core tc2
    {
        architecture = TC1V1.6.X;
        space_id_offset = 300;

        memory DSPR2
        {
            mau = 8;
            size = 120K;
            type = ram;
            map (dest = bus:tc2:fpi_bus, dest_offset = 0x50000000, size = 120K);
        }

        memory PSPR2
        {
            mau = 8;
            size = 32K;
            type = ram;
            map (dest = bus:tc2:fpi_bus, dest_offset = 0x50100000, size = 32K);
        }
    }

    core vtc
    {
        architecture = TC;
        import tc0;
        import tc1;
        import tc2;
    }
}

#endif
