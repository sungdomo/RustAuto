/*
 * RustAuto Clean-Room AURIX TC37x (TC1.6.2, CPU0..CPU2) Derivative LSL
 *
 * Authored from public Infineon AURIX TC37x hardware memory maps and kept
 * consistent with bsp/common/ld/targets.json TC3xx layouts for cores 0..2.
 */

#ifndef __RUSTAUTO_TC37X_LSL__
#define __RUSTAUTO_TC37X_LSL__

include "arch_tricore.lsl";

processor mpe
{
    derivative = tc37x;
}

derivative tc37x
{
    core tc0
    {
        architecture = TC1V1.6.2;
        space_id_offset = 100;
        copytable_space = vtc:linear;

        memory PFLASH0
        {
            mau = 8;
            size = 3M;
            type = rom;
            map (dest = bus:tc0:fpi_bus, dest_offset = 0x80000000, size = 3M);
        }

        memory PFLASH1
        {
            mau = 8;
            size = 3M;
            type = rom;
            map (dest = bus:tc0:fpi_bus, dest_offset = 0x80300000, size = 3M);
        }

        memory UCB_BMHD0_ORIG
        {
            mau = 8;
            size = 512;
            type = rom;
            map (dest = bus:tc0:fpi_bus, dest_offset = 0xAF400000, size = 512);
        }

        memory UCB_BMHD0_COPY
        {
            mau = 8;
            size = 512;
            type = rom;
            map (dest = bus:tc0:fpi_bus, dest_offset = 0xAF401000, size = 512);
        }

        memory DSPR0
        {
            mau = 8;
            size = 240K;
            type = ram;
            map (dest = bus:tc0:fpi_bus, dest_offset = 0x70000000, size = 240K);
        }

        memory PSPR0
        {
            mau = 8;
            size = 64K;
            type = ram;
            map (dest = bus:tc0:fpi_bus, dest_offset = 0x70100000, size = 64K);
        }

        memory DLMU0
        {
            mau = 8;
            size = 64K;
            type = ram;
            map (dest = bus:tc0:fpi_bus, dest_offset = 0xB0000000, size = 64K);
        }
    }

    core tc1
    {
        architecture = TC1V1.6.2;
        space_id_offset = 200;

        memory DSPR1
        {
            mau = 8;
            size = 240K;
            type = ram;
            map (dest = bus:tc1:fpi_bus, dest_offset = 0x60000000, size = 240K);
        }

        memory PSPR1
        {
            mau = 8;
            size = 64K;
            type = ram;
            map (dest = bus:tc1:fpi_bus, dest_offset = 0x60100000, size = 64K);
        }

        memory DLMU1
        {
            mau = 8;
            size = 64K;
            type = ram;
            map (dest = bus:tc1:fpi_bus, dest_offset = 0xB0010000, size = 64K);
        }
    }

    core tc2
    {
        architecture = TC1V1.6.2;
        space_id_offset = 300;

        memory DSPR2
        {
            mau = 8;
            size = 96K;
            type = ram;
            map (dest = bus:tc2:fpi_bus, dest_offset = 0x50000000, size = 96K);
        }

        memory PSPR2
        {
            mau = 8;
            size = 64K;
            type = ram;
            map (dest = bus:tc2:fpi_bus, dest_offset = 0x50100000, size = 64K);
        }

        memory DLMU2
        {
            mau = 8;
            size = 64K;
            type = ram;
            map (dest = bus:tc2:fpi_bus, dest_offset = 0xB0020000, size = 64K);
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
