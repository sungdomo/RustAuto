    .text
    .globl rh850_phase5d_ep_test
    .type rh850_phase5d_ep_test, @function
rh850_phase5d_ep_test:
    sld.b   12[ep], r6
    sld.bu  15[ep], r7
    sld.h   24[ep], r8
    sld.hu  30[ep], r9
    sst.b   r6, 13[ep]
    sst.h   r8, 26[ep]
    mac     r6, r7, r8, r10
    macu    r6, r7, r12, r14
    callt   3
    ctret
    jmp     [lp]

    .globl rh850_phase5d_fxu_test
    .type rh850_phase5d_fxu_test, @function
rh850_phase5d_fxu_test:
    ldv.qw  16[r6], wr1
    stv.qw  wr1, 32[r6]
    ldv.dw  2, 8[r6], wr2
    stv.dw  1, wr2, 16[r6]
    ldv.w   3, 12[r6], wr3
    stv.w   2, wr3, 24[r6]
    ldvz.h4 8[r6], wr4
    stvz.h4 wr4, 16[r6]

    movv.w4 wr1, wr5
    absf.s4 wr2, wr6
    negf.s4 wr3, wr7
    sqrtf.s4 wr4, wr8
    recipf.s4 wr5, wr9
    rsqrtf.s4 wr6, wr10

    addf.s4 wr1, wr2, wr3
    subf.s4 wr1, wr2, wr4
    mulf.s4 wr1, wr2, wr5
    divf.s4 wr1, wr2, wr6
    minf.s4 wr1, wr2, wr7
    maxf.s4 wr1, wr2, wr8

    addrf.s4 wr1, wr2, wr3
    subrf.s4 wr1, wr2, wr4
    mulrf.s4 wr1, wr2, wr5
    minrf.s4 wr1, wr2, wr6
    maxrf.s4 wr1, wr2, wr7

    addsubf.s4 wr1, wr2, wr3
    subaddf.s4 wr1, wr2, wr4
    addsubxf.s4 wr1, wr2, wr5
    subaddxf.s4 wr1, wr2, wr6
    addsubnf.s4 wr1, wr2, wr7
    subaddnf.s4 wr1, wr2, wr8
    addsubnxf.s4 wr1, wr2, wr9
    subaddnxf.s4 wr1, wr2, wr10
    addxf.s4 wr1, wr2, wr11
    subxf.s4 wr1, wr2, wr12
    mulxf.s4 wr1, wr2, wr13

    fmaf.s4 wr1, wr2, wr3
    fmsf.s4 wr1, wr2, wr4
    fnmaf.s4 wr1, wr2, wr5
    fnmsf.s4 wr1, wr2, wr6

    roundf.sw4 wr1, wr2
    roundf.suw4 wr1, wr3
    trncf.sw4 wr1, wr4
    trncf.suw4 wr1, wr5
    ceilf.sw4 wr1, wr6
    ceilf.suw4 wr1, wr7
    floorf.sw4 wr1, wr8
    floorf.suw4 wr1, wr9
    cvtf.sw4 wr1, wr10
    cvtf.suw4 wr1, wr11
    cvtf.ws4 wr1, wr12
    cvtf.uws4 wr1, wr13
    cvtf.hs4 wr1, wr14
    cvtf.sh4 wr1, wr15

    cmpf.s4 eq, wr1, wr2, wr3
    cmpf.s4 lt, wr1, wr2, wr4
    cmovf.w4 wr3, wr1, wr2, wr5
    shflv.w4 0x0e4, wr1, wr2, wr6
    flpv.s4 1, wr2, wr7
    trfsrv.w4 3, wr3
    jmp     [lp]
