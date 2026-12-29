//! Pure-`std` RFC 8032 Ed25519 signature verification and deterministic signing
//! with FIPS 180-4 SHA-512 (zero external crate dependencies).

use std::fmt;
use std::fs;
use std::path::Path;

/// A trusted Ed25519 release public key with a stable key identifier for rotation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedPublicKey {
    pub key_id: String,
    pub bytes: [u8; 32],
}

/// Built-in RustAuto release public keys (multiple keys supported for seamless rotation).
///
/// Rotating to a new release signing key appends a new entry here while retaining
/// previous entries so previously published qualified toolchains continue to verify.
pub const BUILTIN_TRUSTED_KEYS: &[(&str, [u8; 32])] = &[
    (
        "rustauto-release-2026-v1",
        [
            0x3b, 0x6a, 0x27, 0xbc, 0xce, 0xb6, 0xa4, 0x2d, 0x62, 0xa3, 0xa8, 0xd0, 0x2a, 0x6f,
            0x0d, 0x73, 0x65, 0x32, 0x15, 0x77, 0x1d, 0xe2, 0x43, 0xa6, 0x3a, 0xc0, 0x48, 0xa1,
            0x8b, 0x59, 0xda, 0x29,
        ],
    ),
    (
        "rustauto-release-2026-v2",
        [
            0xd7, 0x5a, 0x98, 0x01, 0x82, 0xb1, 0x0a, 0xb7, 0xd5, 0x4b, 0xfe, 0xd3, 0xc9, 0x64,
            0x07, 0x3a, 0x0e, 0xe1, 0x72, 0xf3, 0xda, 0xa6, 0x23, 0x25, 0xaf, 0x02, 0x1a, 0x68,
            0xf7, 0x07, 0x51, 0x1a,
        ],
    ),
];

/// Return the built-in trusted RustAuto release public keys.
pub fn builtin_trusted_keys() -> Vec<TrustedPublicKey> {
    BUILTIN_TRUSTED_KEYS
        .iter()
        .map(|(id, bytes)| TrustedPublicKey {
            key_id: (*id).to_string(),
            bytes: *bytes,
        })
        .collect()
}

/// Parsed detached Ed25519 signature with optional key-id hint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetachedSignature {
    pub key_id: Option<String>,
    pub bytes: [u8; 64],
}

// ============================================================================
// Pure-Rust FIPS 180-4 SHA-512
// ============================================================================

const SHA512_IV: [u64; 8] = [
    0x6a09_e667_f3bc_c908,
    0xbb67_ae85_84ca_a73b,
    0x3c6e_f372_fe94_f82b,
    0xa54f_f53a_5f1d_36f1,
    0x510e_527f_ade6_82d1,
    0x9b05_688c_2b3e_6c1f,
    0x1f83_d9ab_fb41_bd6b,
    0x5be0_cd19_137e_2179,
];

const SHA512_K: [u64; 80] = [
    0x428a_2f98_d728_ae22,
    0x7137_4491_23ef_65cd,
    0xb5c0_fbcf_ec4d_3b2f,
    0xe9b5_dba5_8189_dbbc,
    0x3956_c25b_f348_b538,
    0x59f1_11f1_b605_d019,
    0x923f_82a4_af19_4f9b,
    0xab1c_5ed5_da6d_8118,
    0xd807_aa98_a303_0242,
    0x1283_5b01_4570_6fbe,
    0x2431_85be_4ee4_b28c,
    0x550c_7dc3_d5ff_b4e2,
    0x72be_5d74_f27b_896f,
    0x80de_b1fe_3b16_96b1,
    0x9bdc_06a7_25c7_1235,
    0xc19b_f174_cf69_2694,
    0xe49b_69c1_9ef1_4ad2,
    0xefbe_4786_384f_25e3,
    0x0fc1_9dc6_8b8c_d5b5,
    0x240c_a1cc_77ac_9c65,
    0x2de9_2c6f_592b_0275,
    0x4a74_84aa_6ea6_e483,
    0x5cb0_a9dc_bd41_fbd4,
    0x76f9_88da_8311_53b5,
    0x983e_5152_ee66_dfab,
    0xa831_c66d_2db4_3210,
    0xb003_27c8_98fb_213f,
    0xbf59_7fc7_beef_0ee4,
    0xc6e0_0bf3_3da8_8fc2,
    0xd5a7_9147_930a_a725,
    0x06ca_6351_e003_826f,
    0x1429_2967_0a0e_6e70,
    0x27b7_0a85_46d2_2ffc,
    0x2e1b_2138_5c26_c926,
    0x4d2c_6dfc_5ac4_2aed,
    0x5338_0d13_9d95_b3df,
    0x650a_7354_8baf_63de,
    0x766a_0abb_3c77_b2a8,
    0x81c2_c92e_47ed_aee6,
    0x9272_2c85_1482_353b,
    0xa2bf_e8a1_4cf1_0364,
    0xa81a_664b_bc42_3001,
    0xc24b_8b70_d0f8_9791,
    0xc76c_51a3_0654_be30,
    0xd192_e819_d6ef_5218,
    0xd699_0624_5565_a910,
    0xf40e_3585_5771_202a,
    0x106a_a070_32bb_d1b8,
    0x19a4_c116_b8d2_d0c8,
    0x1e37_6c08_5141_ab53,
    0x2748_774c_df8e_eb99,
    0x34b0_bcb5_e19b_48a8,
    0x391c_0cb3_c5c9_5a63,
    0x4ed8_aa4a_e341_8acb,
    0x5b9c_ca4f_7763_e373,
    0x682e_6ff3_d6b2_b8a3,
    0x748f_82ee_5def_b2fc,
    0x78a5_636f_4317_2f60,
    0x84c8_7814_a1f0_ab72,
    0x8cc7_0208_1a64_39ec,
    0x90be_fffa_2363_1e28,
    0xa450_6ceb_de82_bde9,
    0xbef9_a3f7_b2c6_7915,
    0xc671_78f2_e372_532b,
    0xca27_3ece_ea26_619c,
    0xd186_b8c7_21c0_c207,
    0xeada_7dd6_cde0_eb1e,
    0xf57d_4f7f_ee6e_d178,
    0x06f0_67aa_7217_6fba,
    0x0a63_7dc5_a2c8_98a6,
    0x113f_9804_bef9_0dae,
    0x1b71_0b35_131c_471b,
    0x28db_77f5_2304_7d84,
    0x32ca_ab7b_40c7_2493,
    0x3c9e_be0a_15c9_bebc,
    0x431d_67c4_9c10_0d4c,
    0x4cc5_d4be_cb3e_42b6,
    0x597f_299c_fc65_7e2a,
    0x5fcb_6fab_3ad6_faec,
    0x6c44_198c_4a47_5817,
];

#[derive(Clone)]
struct Sha512 {
    state: [u64; 8],
    buffer: [u8; 128],
    buffer_len: usize,
    total_len: u128,
}

impl Sha512 {
    fn new() -> Self {
        Self {
            state: SHA512_IV,
            buffer: [0u8; 128],
            buffer_len: 0,
            total_len: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_len = self.total_len.wrapping_add(data.len() as u128);
        if self.buffer_len > 0 {
            let need = 128 - self.buffer_len;
            if data.len() < need {
                self.buffer[self.buffer_len..self.buffer_len + data.len()].copy_from_slice(data);
                self.buffer_len += data.len();
                return;
            }
            self.buffer[self.buffer_len..128].copy_from_slice(&data[..need]);
            let block = self.buffer;
            sha512_compress(&mut self.state, &block);
            self.buffer_len = 0;
            data = &data[need..];
        }
        while data.len() >= 128 {
            let block: &[u8; 128] = data[..128].try_into().expect("128-byte block");
            sha512_compress(&mut self.state, block);
            data = &data[128..];
        }
        if !data.is_empty() {
            self.buffer[..data.len()].copy_from_slice(data);
            self.buffer_len = data.len();
        }
    }

    fn finalize(mut self) -> [u8; 64] {
        let bit_len = self.total_len.wrapping_mul(8);
        self.buffer[self.buffer_len] = 0x80;
        self.buffer_len += 1;

        if self.buffer_len > 112 {
            self.buffer[self.buffer_len..128].fill(0);
            let block = self.buffer;
            sha512_compress(&mut self.state, &block);
            self.buffer_len = 0;
        }
        self.buffer[self.buffer_len..112].fill(0);
        self.buffer[112..128].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.buffer;
        sha512_compress(&mut self.state, &block);

        let mut out = [0u8; 64];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 8..(i + 1) * 8].copy_from_slice(&word.to_be_bytes());
        }
        out
    }
}

fn sha512_compress(state: &mut [u64; 8], block: &[u8; 128]) {
    let mut w = [0u64; 80];
    for (i, slot) in w.iter_mut().enumerate().take(16) {
        let off = i * 8;
        *slot = u64::from_be_bytes([
            block[off],
            block[off + 1],
            block[off + 2],
            block[off + 3],
            block[off + 4],
            block[off + 5],
            block[off + 6],
            block[off + 7],
        ]);
    }
    for i in 16..80 {
        let s0 = w[i - 15].rotate_right(1) ^ w[i - 15].rotate_right(8) ^ (w[i - 15] >> 7);
        let s1 = w[i - 2].rotate_right(19) ^ w[i - 2].rotate_right(61) ^ (w[i - 2] >> 6);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }

    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for i in 0..80 {
        let s1 = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
        let ch = (e & f) ^ ((!e) & g);
        let temp1 = h
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(SHA512_K[i])
            .wrapping_add(w[i]);
        let s0 = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let temp2 = s0.wrapping_add(maj);

        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(temp1);
        d = c;
        c = b;
        b = a;
        a = temp1.wrapping_add(temp2);
    }

    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
    state[4] = state[4].wrapping_add(e);
    state[5] = state[5].wrapping_add(f);
    state[6] = state[6].wrapping_add(g);
    state[7] = state[7].wrapping_add(h);
}

// ============================================================================
// Field arithmetic modulo p = 2^255 - 19 (5 x 51-bit radix-2^51 limbs)
// ============================================================================

const MASK51: u64 = (1u64 << 51) - 1;

#[derive(Clone, Copy, Debug)]
struct Fe([u64; 5]);

impl Fe {
    const ZERO: Fe = Fe([0, 0, 0, 0, 0]);
    const ONE: Fe = Fe([1, 0, 0, 0, 0]);

    // d = -121665 / 121666 mod p
    const D: Fe = Fe([
        0x0003_4dca_1359_78a3,
        0x0001_a828_3b15_6ebd,
        0x0005_e7a2_6001_c029,
        0x0007_39c6_63a0_3cbb,
        0x0005_2036_cee2_b6ff,
    ]);

    // 2 * d mod p
    const D2: Fe = Fe([
        0x0006_9b94_26b2_f159,
        0x0003_5050_762a_dd7a,
        0x0003_cf44_c003_8052,
        0x0006_738c_c740_7977,
        0x0002_406d_9dc5_6dff,
    ]);

    // sqrt(-1) mod p = 2^((p-1)/4) mod p
    const SQRT_M1: Fe = Fe([
        0x0006_1b27_4a0e_a0b0,
        0x0000_d5a5_fc8f_189d,
        0x0007_ef5e_9cbd_0c60,
        0x0007_8595_a680_4c9e,
        0x0002_b832_4804_fc1d,
    ]);

    // Base point B = (Bx, By)
    const BX: Fe = Fe([
        0x0006_2d60_8f25_d51a,
        0x0004_12a4_b4f6_592a,
        0x0007_5b71_71a4_b31d,
        0x0001_ff60_5271_18fe,
        0x0002_1693_6d3c_d6e5,
    ]);

    const BY: Fe = Fe([
        0x0006_6666_6666_6658,
        0x0004_cccc_cccc_cccc,
        0x0001_9999_9999_9999,
        0x0003_3333_3333_3333,
        0x0006_6666_6666_6666,
    ]);

    fn from_bytes_canonical(bytes: &[u8; 32]) -> Option<Fe> {
        // Mask off the sign bit (bit 255) before checking canonical < p.
        let mut b = *bytes;
        b[31] &= 0x7f;
        // Reject values >= p = 2^255 - 19 (i.e. bytes 1..31 all 0xff with b[31]==0x7f and b[0]>=0xed).
        let is_non_canonical = b[31] == 0x7f && b[1..31].iter().all(|&x| x == 0xff) && b[0] >= 0xed;
        if is_non_canonical {
            return None;
        }
        let load64 = |off: usize| -> u64 {
            u64::from_le_bytes([
                b[off],
                b[off + 1],
                b[off + 2],
                b[off + 3],
                b[off + 4],
                b[off + 5],
                b[off + 6],
                b[off + 7],
            ])
        };
        let l0 = load64(0) & MASK51;
        let l1 = (load64(6) >> 3) & MASK51;
        let l2 = (load64(12) >> 6) & MASK51;
        let l3 = (load64(19) >> 1) & MASK51;
        let l4 = (load64(24) >> 12) & MASK51;
        Some(Fe([l0, l1, l2, l3, l4]))
    }

    fn reduce(&self) -> Fe {
        let mut h = self.0;
        let c0 = h[0] >> 51;
        h[0] &= MASK51;
        h[1] += c0;
        let c1 = h[1] >> 51;
        h[1] &= MASK51;
        h[2] += c1;
        let c2 = h[2] >> 51;
        h[2] &= MASK51;
        h[3] += c2;
        let c3 = h[3] >> 51;
        h[3] &= MASK51;
        h[4] += c3;
        let c4 = h[4] >> 51;
        h[4] &= MASK51;
        h[0] += c4 * 19;
        let c0 = h[0] >> 51;
        h[0] &= MASK51;
        h[1] += c0;
        Fe(h)
    }

    fn to_bytes(self) -> [u8; 32] {
        let mut h = self.reduce().0;
        // Canonical reduction: subtract p if h >= p.
        let mut q = (h[0] + 19) >> 51;
        q = (h[1] + q) >> 51;
        q = (h[2] + q) >> 51;
        q = (h[3] + q) >> 51;
        q = (h[4] + q) >> 51;

        h[0] += 19 * q;
        let c0 = h[0] >> 51;
        h[0] &= MASK51;
        h[1] += c0;
        let c1 = h[1] >> 51;
        h[1] &= MASK51;
        h[2] += c1;
        let c2 = h[2] >> 51;
        h[2] &= MASK51;
        h[3] += c2;
        let c3 = h[3] >> 51;
        h[3] &= MASK51;
        h[4] += c3;
        h[4] &= MASK51;

        let mut out = [0u8; 32];
        out[0..8].copy_from_slice(&(h[0] | (h[1] << 51)).to_le_bytes());
        out[8..16].copy_from_slice(&((h[1] >> 13) | (h[2] << 38)).to_le_bytes());
        out[16..24].copy_from_slice(&((h[2] >> 26) | (h[3] << 25)).to_le_bytes());
        out[24..32].copy_from_slice(&((h[3] >> 39) | (h[4] << 12)).to_le_bytes());
        out
    }

    fn add(&self, rhs: &Fe) -> Fe {
        Fe([
            self.0[0] + rhs.0[0],
            self.0[1] + rhs.0[1],
            self.0[2] + rhs.0[2],
            self.0[3] + rhs.0[3],
            self.0[4] + rhs.0[4],
        ])
        .reduce()
    }

    fn sub(&self, rhs: &Fe) -> Fe {
        // Add 2*p before subtracting to avoid underflow.
        const P2_0: u64 = 0x000f_ffff_ffff_ffda; // 2 * (2^51 - 19)
        const P2_N: u64 = 0x000f_ffff_ffff_fffe; // 2 * (2^51 - 1)
        let a = self.reduce().0;
        let b = rhs.reduce().0;
        Fe([
            (a[0] + P2_0) - b[0],
            (a[1] + P2_N) - b[1],
            (a[2] + P2_N) - b[2],
            (a[3] + P2_N) - b[3],
            (a[4] + P2_N) - b[4],
        ])
        .reduce()
    }

    fn neg(&self) -> Fe {
        Fe::ZERO.sub(self)
    }

    fn mul(&self, rhs: &Fe) -> Fe {
        let a = self.reduce().0;
        let b = rhs.reduce().0;
        let a0 = u128::from(a[0]);
        let a1 = u128::from(a[1]);
        let a2 = u128::from(a[2]);
        let a3 = u128::from(a[3]);
        let a4 = u128::from(a[4]);
        let b0 = u128::from(b[0]);
        let b1 = u128::from(b[1]);
        let b2 = u128::from(b[2]);
        let b3 = u128::from(b[3]);
        let b4 = u128::from(b[4]);

        let b1_19 = b1 * 19;
        let b2_19 = b2 * 19;
        let b3_19 = b3 * 19;
        let b4_19 = b4 * 19;

        let mut t0 = a0 * b0 + a1 * b4_19 + a2 * b3_19 + a3 * b2_19 + a4 * b1_19;
        let mut t1 = a0 * b1 + a1 * b0 + a2 * b4_19 + a3 * b3_19 + a4 * b2_19;
        let mut t2 = a0 * b2 + a1 * b1 + a2 * b0 + a3 * b4_19 + a4 * b3_19;
        let mut t3 = a0 * b3 + a1 * b2 + a2 * b1 + a3 * b0 + a4 * b4_19;
        let mut t4 = a0 * b4 + a1 * b3 + a2 * b2 + a3 * b1 + a4 * b0;

        let mask = u128::from(MASK51);
        t1 += t0 >> 51;
        t0 &= mask;
        t2 += t1 >> 51;
        t1 &= mask;
        t3 += t2 >> 51;
        t2 &= mask;
        t4 += t3 >> 51;
        t3 &= mask;
        t0 += (t4 >> 51) * 19;
        t4 &= mask;
        t1 += t0 >> 51;
        t0 &= mask;

        Fe([t0 as u64, t1 as u64, t2 as u64, t3 as u64, t4 as u64])
    }

    fn sq(&self) -> Fe {
        self.mul(self)
    }

    fn pow_p_minus_2(&self) -> Fe {
        // p - 2 = 2^255 - 21
        let z2 = self.sq();
        let z9 = z2.sq().sq().mul(self);
        let z11 = z9.mul(&z2);
        let z2_5_0 = z11.sq().mul(&z9);
        let mut t = z2_5_0;
        for _ in 0..5 {
            t = t.sq();
        }
        let z2_10_0 = t.mul(&z2_5_0);
        t = z2_10_0;
        for _ in 0..10 {
            t = t.sq();
        }
        let z2_20_0 = t.mul(&z2_10_0);
        t = z2_20_0;
        for _ in 0..20 {
            t = t.sq();
        }
        let z2_40_0 = t.mul(&z2_20_0);
        t = z2_40_0;
        for _ in 0..10 {
            t = t.sq();
        }
        let z2_50_0 = t.mul(&z2_10_0);
        t = z2_50_0;
        for _ in 0..50 {
            t = t.sq();
        }
        let z2_100_0 = t.mul(&z2_50_0);
        t = z2_100_0;
        for _ in 0..100 {
            t = t.sq();
        }
        let z2_200_0 = t.mul(&z2_100_0);
        t = z2_200_0;
        for _ in 0..50 {
            t = t.sq();
        }
        let z2_250_0 = t.mul(&z2_50_0);
        t = z2_250_0;
        for _ in 0..5 {
            t = t.sq();
        }
        t.mul(&z11)
    }

    fn pow_22523(&self) -> Fe {
        // (p - 5) / 8 = 2^252 - 3
        let z2 = self.sq();
        let z9 = z2.sq().sq().mul(self);
        let z11 = z9.mul(&z2);
        let z2_5_0 = z11.sq().mul(&z9);
        let mut t = z2_5_0;
        for _ in 0..5 {
            t = t.sq();
        }
        let z2_10_0 = t.mul(&z2_5_0);
        t = z2_10_0;
        for _ in 0..10 {
            t = t.sq();
        }
        let z2_20_0 = t.mul(&z2_10_0);
        t = z2_20_0;
        for _ in 0..20 {
            t = t.sq();
        }
        let z2_40_0 = t.mul(&z2_20_0);
        t = z2_40_0;
        for _ in 0..10 {
            t = t.sq();
        }
        let z2_50_0 = t.mul(&z2_10_0);
        t = z2_50_0;
        for _ in 0..50 {
            t = t.sq();
        }
        let z2_100_0 = t.mul(&z2_50_0);
        t = z2_100_0;
        for _ in 0..100 {
            t = t.sq();
        }
        let z2_200_0 = t.mul(&z2_100_0);
        t = z2_200_0;
        for _ in 0..50 {
            t = t.sq();
        }
        let z2_250_0 = t.mul(&z2_50_0);
        t = z2_250_0;
        for _ in 0..2 {
            t = t.sq();
        }
        t.mul(self)
    }

    fn eq_ct(&self, rhs: &Fe) -> bool {
        self.to_bytes() == rhs.to_bytes()
    }

    fn is_negative(&self) -> bool {
        (self.to_bytes()[0] & 1) == 1
    }
}

// ============================================================================
// Extended Twisted Edwards Curve Points: (X : Y : Z : T), x=X/Z, y=Y/Z, xy=T/Z
// ============================================================================

#[derive(Clone, Copy)]
struct Point {
    x: Fe,
    y: Fe,
    z: Fe,
    t: Fe,
}

impl Point {
    fn identity() -> Self {
        Self {
            x: Fe::ZERO,
            y: Fe::ONE,
            z: Fe::ONE,
            t: Fe::ZERO,
        }
    }

    fn basepoint() -> Self {
        Self {
            x: Fe::BX,
            y: Fe::BY,
            z: Fe::ONE,
            t: Fe::BX.mul(&Fe::BY),
        }
    }

    fn add(&self, q: &Point) -> Point {
        let a = self.y.sub(&self.x).mul(&q.y.sub(&q.x));
        let b = self.y.add(&self.x).mul(&q.y.add(&q.x));
        let c = self.t.mul(&Fe::D2).mul(&q.t);
        let d = self.z.add(&self.z).mul(&q.z);
        let e = b.sub(&a);
        let f = d.sub(&c);
        let g = d.add(&c);
        let h = b.add(&a);
        Point {
            x: e.mul(&f),
            y: g.mul(&h),
            z: f.mul(&g),
            t: e.mul(&h),
        }
    }

    fn double(&self) -> Point {
        let a = self.x.sq();
        let b = self.y.sq();
        let z2 = self.z.sq();
        let c = z2.add(&z2);
        let h = a.add(&b);
        let xy = self.x.add(&self.y).sq();
        let e = h.sub(&xy);
        let g = a.sub(&b);
        let f = c.add(&g);
        Point {
            x: e.mul(&f),
            y: g.mul(&h),
            z: f.mul(&g),
            t: e.mul(&h),
        }
    }

    fn scalar_mul(&self, scalar: &[u8; 32]) -> Point {
        let mut acc = Point::identity();
        let mut addend = *self;
        for byte in scalar {
            for bit in 0..8 {
                if (byte >> bit) & 1 == 1 {
                    acc = acc.add(&addend);
                }
                addend = addend.double();
            }
        }
        acc
    }

    fn compress(&self) -> [u8; 32] {
        let z_inv = self.z.pow_p_minus_2();
        let x = self.x.mul(&z_inv);
        let y = self.y.mul(&z_inv);
        let mut out = y.to_bytes();
        if x.is_negative() {
            out[31] |= 0x80;
        }
        out
    }

    fn decompress(bytes: &[u8; 32]) -> Option<Point> {
        let y = Fe::from_bytes_canonical(bytes)?;
        let sign = (bytes[31] >> 7) & 1 == 1;

        let y2 = y.sq();
        let u = y2.sub(&Fe::ONE); // y^2 - 1
        let v = Fe::D.mul(&y2).add(&Fe::ONE); // d*y^2 + 1

        let v3 = v.sq().mul(&v);
        let v7 = v3.sq().mul(&v);
        let mut x = u.mul(&v3).mul(&u.mul(&v7).pow_22523());

        let vx2 = v.mul(&x.sq());
        if !vx2.eq_ct(&u) {
            if vx2.eq_ct(&u.neg()) {
                x = x.mul(&Fe::SQRT_M1);
            } else {
                return None;
            }
        }

        if x.eq_ct(&Fe::ZERO) && sign {
            return None;
        }
        if x.is_negative() != sign {
            x = x.neg();
        }

        Some(Point {
            x,
            y,
            z: Fe::ONE,
            t: x.mul(&y),
        })
    }
}

// ============================================================================
// Scalar arithmetic modulo L = 2^252 + 27742317777372353535851937790883648493
// ============================================================================

const L: [u8; 32] = [
    0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10,
];

fn scalar_is_canonical(s: &[u8; 32]) -> bool {
    // Return true iff s < L (little-endian comparison from MSB down).
    for i in (0..32).rev() {
        if s[i] < L[i] {
            return true;
        }
        if s[i] > L[i] {
            return false;
        }
    }
    false
}

/// Reduce a 512-bit little-endian integer modulo L using schoolbook bit-by-bit reduction.
fn scalar_reduce_512(input: &[u8; 64]) -> [u8; 32] {
    // Represent accumulator in 33 bytes (264 bits) so 2*acc never overflows.
    let mut acc = [0u8; 33];
    for byte_idx in (0..64).rev() {
        let byte = input[byte_idx];
        for bit_idx in (0..8).rev() {
            // acc = (acc << 1) | bit
            let mut carry = (byte >> bit_idx) & 1;
            for b in &mut acc {
                let next_carry = *b >> 7;
                *b = (*b << 1) | carry;
                carry = next_carry;
            }
            // If acc >= L, subtract L.
            if ge_l(&acc) {
                sub_l(&mut acc);
            }
        }
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&acc[..32]);
    out
}

fn ge_l(acc: &[u8; 33]) -> bool {
    if acc[32] != 0 {
        return true;
    }
    for i in (0..32).rev() {
        if acc[i] > L[i] {
            return true;
        }
        if acc[i] < L[i] {
            return false;
        }
    }
    true
}

fn sub_l(acc: &mut [u8; 33]) {
    let mut borrow: u16 = 0;
    for i in 0..32 {
        let lhs = u16::from(acc[i]);
        let rhs = u16::from(L[i]) + borrow;
        if lhs >= rhs {
            acc[i] = (lhs - rhs) as u8;
            borrow = 0;
        } else {
            acc[i] = ((lhs + 256) - rhs) as u8;
            borrow = 1;
        }
    }
    acc[32] = acc[32].wrapping_sub(borrow as u8);
}

/// Compute (a * b + c) mod L for 32-byte little-endian scalars.
fn scalar_mul_add(a: &[u8; 32], b: &[u8; 32], c: &[u8; 32]) -> [u8; 32] {
    let mut prod = [0u8; 64];
    for i in 0..32 {
        let mut carry: u16 = 0;
        for j in 0..32 {
            let sum = u16::from(prod[i + j]) + u16::from(a[i]) * u16::from(b[j]) + carry;
            prod[i + j] = (sum & 0xff) as u8;
            carry = sum >> 8;
        }
        prod[i + 32] = (u16::from(prod[i + 32]) + carry) as u8;
    }
    let mut carry: u16 = 0;
    for i in 0..32 {
        let sum = u16::from(prod[i]) + u16::from(c[i]) + carry;
        prod[i] = (sum & 0xff) as u8;
        carry = sum >> 8;
    }
    for byte in &mut prod[32..64] {
        if carry == 0 {
            break;
        }
        let sum = u16::from(*byte) + carry;
        *byte = (sum & 0xff) as u8;
        carry = sum >> 8;
    }
    scalar_reduce_512(&prod)
}

fn clamp_scalar(h_lo: &[u8]) -> [u8; 32] {
    let mut a = [0u8; 32];
    a.copy_from_slice(&h_lo[..32]);
    a[0] &= 248;
    a[31] &= 63;
    a[31] |= 64;
    a
}

// ============================================================================
// Public Ed25519 API
// ============================================================================

/// Derive the 32-byte Ed25519 public key from a 32-byte secret seed.
pub fn public_key_from_seed(seed: &[u8; 32]) -> [u8; 32] {
    let mut h = Sha512::new();
    h.update(seed);
    let digest = h.finalize();
    let a = clamp_scalar(&digest[..32]);
    Point::basepoint().scalar_mul(&a).compress()
}

/// Deterministically sign `message` with a 32-byte Ed25519 secret seed (RFC 8032).
pub fn sign(seed: &[u8; 32], message: &[u8]) -> [u8; 64] {
    let mut h = Sha512::new();
    h.update(seed);
    let digest = h.finalize();
    let a = clamp_scalar(&digest[..32]);
    let prefix = &digest[32..64];
    let public_key = Point::basepoint().scalar_mul(&a).compress();

    // r = SHA-512(prefix || message) mod L
    let mut hr = Sha512::new();
    hr.update(prefix);
    hr.update(message);
    let r = scalar_reduce_512(&hr.finalize());

    let r_point = Point::basepoint().scalar_mul(&r).compress();

    // k = SHA-512(R || A || message) mod L
    let mut hk = Sha512::new();
    hk.update(&r_point);
    hk.update(&public_key);
    hk.update(message);
    let k = scalar_reduce_512(&hk.finalize());

    // S = (r + k * a) mod L
    let s = scalar_mul_add(&k, &a, &r);

    let mut sig = [0u8; 64];
    sig[..32].copy_from_slice(&r_point);
    sig[32..64].copy_from_slice(&s);
    sig
}

/// Verify an RFC 8032 Ed25519 signature over `message` using a 32-byte public key.
///
/// Rejects non-canonical `S >= L` and invalid curve encodings.
pub fn verify(public_key: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> bool {
    let r_bytes: [u8; 32] = signature[..32].try_into().expect("32-byte R");
    let s_bytes: [u8; 32] = signature[32..64].try_into().expect("32-byte S");

    if !scalar_is_canonical(&s_bytes) {
        return false;
    }

    let Some(a_point) = Point::decompress(public_key) else {
        return false;
    };
    let Some(r_point) = Point::decompress(&r_bytes) else {
        return false;
    };

    let mut hk = Sha512::new();
    hk.update(&r_bytes);
    hk.update(public_key);
    hk.update(message);
    let k = scalar_reduce_512(&hk.finalize());

    // Check [S]B == R + [k]A
    let lhs = Point::basepoint().scalar_mul(&s_bytes);
    let rhs = r_point.add(&a_point.scalar_mul(&k));
    lhs.compress() == rhs.compress()
}

/// Verify `message` + `signature` against a ring of trusted public keys.
/// Returns the matching `key_id` on success.
pub fn verify_with_keyring(
    keys: &[TrustedPublicKey],
    message: &[u8],
    sig: &DetachedSignature,
) -> Result<String, String> {
    if keys.is_empty() {
        return Err("no trusted Ed25519 public keys configured".to_string());
    }
    // If signature carries a key_id hint, try matching key(s) first, then fall back to full ring.
    if let Some(hint) = &sig.key_id {
        for key in keys.iter().filter(|k| k.key_id == *hint) {
            if verify(&key.bytes, message, &sig.bytes) {
                return Ok(key.key_id.clone());
            }
        }
    }
    for key in keys {
        if verify(&key.bytes, message, &sig.bytes) {
            return Ok(key.key_id.clone());
        }
    }
    Err(format!(
        "Ed25519 signature verification failed against {} trusted public key(s)",
        keys.len()
    ))
}

// ============================================================================
// Hex, Base64, PEM, Key & Signature Parsing Helpers
// ============================================================================

pub fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

pub fn decode_hex(s: &str) -> Result<Vec<u8>, String> {
    let clean: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if !clean.len().is_multiple_of(2) {
        return Err("odd number of hex characters".to_string());
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    let bytes = clean.as_bytes();
    for pair in bytes.as_chunks::<2>().0 {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn hex_nibble(b: u8) -> Result<u8, String> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(format!("invalid hex byte 0x{b:02x}")),
    }
}

pub fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if clean.is_empty() || !clean.len().is_multiple_of(4) {
        return Err("invalid base64 length".to_string());
    }
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for (chunk_idx, chunk) in clean.as_chunks::<4>().0.iter().enumerate() {
        let is_last = (chunk_idx + 1) * 4 == clean.len();
        let mut vals = [0u8; 4];
        let mut pad = 0usize;
        for i in 0..4 {
            let b = chunk[i];
            if b == b'=' {
                if !is_last || i < 2 {
                    return Err("misplaced base64 padding".to_string());
                }
                pad += 1;
                vals[i] = 0;
            } else {
                if pad > 0 {
                    return Err("non-padding byte after base64 '='".to_string());
                }
                vals[i] = match b {
                    b'A'..=b'Z' => b - b'A',
                    b'a'..=b'z' => b - b'a' + 26,
                    b'0'..=b'9' => b - b'0' + 52,
                    b'+' => 62,
                    b'/' => 63,
                    _ => return Err(format!("invalid base64 character 0x{b:02x}")),
                };
            }
        }
        out.push((vals[0] << 2) | (vals[1] >> 4));
        if pad < 2 {
            out.push((vals[1] << 4) | (vals[2] >> 2));
        }
        if pad < 1 {
            out.push((vals[2] << 6) | vals[3]);
        }
    }
    Ok(out)
}

// ASN.1 DER prefixes for Ed25519 (OID 1.3.101.112)
const ED25519_SPKI_DER_PREFIX: &[u8] = &[
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];
const ED25519_PKCS8_DER_PREFIX: &[u8] = &[
    0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
];

fn extract_pem_body(text: &str, label: &str) -> Option<String> {
    let begin = format!("-----BEGIN {label}-----");
    let end = format!("-----END {label}-----");
    let start_idx = text.find(&begin)? + begin.len();
    let rest = &text[start_idx..];
    let end_idx = rest.find(&end)?;
    Some(rest[..end_idx].trim().to_string())
}

/// Parse an Ed25519 public key from raw 32 bytes, hex, base64, or OpenSSL SPKI PEM.
pub fn parse_public_key_bytes(raw: &[u8], default_id: &str) -> Result<TrustedPublicKey, String> {
    if raw.len() == 32 {
        let mut bytes = [0u8; 32];
        bytes.copy_from_slice(raw);
        return Ok(TrustedPublicKey {
            key_id: default_id.to_string(),
            bytes,
        });
    }
    let text = std::str::from_utf8(raw)
        .map_err(|_| {
            format!(
                "invalid Ed25519 public key ({} bytes, not valid UTF-8 or 32-byte raw key)",
                raw.len()
            )
        })?
        .trim();

    if let Some(body) = extract_pem_body(text, "PUBLIC KEY") {
        let der = decode_base64(&body)
            .map_err(|e| format!("failed to decode PEM public key base64: {e}"))?;
        if der.len() == ED25519_SPKI_DER_PREFIX.len() + 32
            && der.starts_with(ED25519_SPKI_DER_PREFIX)
        {
            let mut bytes = [0u8; 32];
            bytes.copy_from_slice(&der[ED25519_SPKI_DER_PREFIX.len()..]);
            return Ok(TrustedPublicKey {
                key_id: default_id.to_string(),
                bytes,
            });
        }
        return Err(
            "PEM PUBLIC KEY is not an Ed25519 SubjectPublicKeyInfo (OID 1.3.101.112)".to_string(),
        );
    }

    // Optional "<key-id>:<hex-or-base64>" or "ed25519:<key-id>:<hex>"
    let (key_id, payload) = if let Some(rest) = text.strip_prefix("ed25519:") {
        if let Some((id, val)) = rest.split_once(':') {
            (id.trim().to_string(), val.trim())
        } else {
            (default_id.to_string(), rest.trim())
        }
    } else if let Some((id, val)) = text.split_once(':') {
        (id.trim().to_string(), val.trim())
    } else {
        (default_id.to_string(), text)
    };

    if payload.len() == 64 && payload.bytes().all(|b| b.is_ascii_hexdigit()) {
        let decoded = decode_hex(payload)?;
        let mut bytes = [0u8; 32];
        bytes.copy_from_slice(&decoded);
        return Ok(TrustedPublicKey { key_id, bytes });
    }

    if let Ok(decoded) = decode_base64(payload)
        && decoded.len() == 32
    {
        let mut bytes = [0u8; 32];
        bytes.copy_from_slice(&decoded);
        return Ok(TrustedPublicKey { key_id, bytes });
    }

    Err(format!(
        "unrecognized Ed25519 public key format for '{default_id}' (expected 32-byte raw, 64-char hex, base64, or PEM PUBLIC KEY)"
    ))
}

/// Parse one or more Ed25519 public keys from a file (PEM, single raw/hex/base64 key, or line-delimited keyring).
pub fn load_public_keys_from_file(path: &Path) -> Result<Vec<TrustedPublicKey>, String> {
    let raw = fs::read(path)
        .map_err(|e| format!("failed to read public key file '{}': {e}", path.display()))?;
    let default_id = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("custom-key");

    if raw.len() == 32 {
        return Ok(vec![parse_public_key_bytes(&raw, default_id)?]);
    }
    if let Ok(text) = std::str::from_utf8(&raw)
        && text.contains("-----BEGIN PUBLIC KEY-----")
    {
        return Ok(vec![parse_public_key_bytes(&raw, default_id)?]);
    }
    if let Ok(single) = parse_public_key_bytes(&raw, default_id) {
        return Ok(vec![single]);
    }

    // Fallback: line-delimited list of hex/base64 keys (ignoring blank lines and # comments).
    let text = std::str::from_utf8(&raw)
        .map_err(|_| format!("unrecognized binary public key file '{}'", path.display()))?;
    let mut keys = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let id = format!("{default_id}#{}", idx + 1);
        keys.push(parse_public_key_bytes(trimmed.as_bytes(), &id)?);
    }
    if keys.is_empty() {
        return Err(format!(
            "no Ed25519 public keys found in '{}'",
            path.display()
        ));
    }
    Ok(keys)
}

/// Parse a 32-byte Ed25519 private signing seed from raw 32 bytes, hex, base64, or OpenSSL PKCS#8 PEM.
pub fn parse_private_key_seed(raw: &[u8]) -> Result<[u8; 32], String> {
    if raw.len() == 32 {
        let mut seed = [0u8; 32];
        seed.copy_from_slice(raw);
        return Ok(seed);
    }
    let text = std::str::from_utf8(raw)
        .map_err(|_| format!("invalid Ed25519 private key ({} bytes)", raw.len()))?
        .trim();

    if let Some(body) = extract_pem_body(text, "PRIVATE KEY") {
        let der = decode_base64(&body)
            .map_err(|e| format!("failed to decode PEM private key base64: {e}"))?;
        if der.len() == ED25519_PKCS8_DER_PREFIX.len() + 32
            && der.starts_with(ED25519_PKCS8_DER_PREFIX)
        {
            let mut seed = [0u8; 32];
            seed.copy_from_slice(&der[ED25519_PKCS8_DER_PREFIX.len()..]);
            return Ok(seed);
        }
        return Err(
            "PEM PRIVATE KEY is not a PKCS#8 Ed25519 private key (OID 1.3.101.112)".to_string(),
        );
    }

    if text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit()) {
        let decoded = decode_hex(text)?;
        let mut seed = [0u8; 32];
        seed.copy_from_slice(&decoded);
        return Ok(seed);
    }

    if let Ok(decoded) = decode_base64(text)
        && decoded.len() == 32
    {
        let mut seed = [0u8; 32];
        seed.copy_from_slice(&decoded);
        return Ok(seed);
    }

    Err("unrecognized Ed25519 private key format (expected 32-byte raw seed, 64-char hex, base64, or PKCS#8 PEM)".to_string())
}

/// Parse a detached Ed25519 signature from raw 64 bytes, 128-char hex, base64, or `ed25519:<key-id>:<hex>`.
pub fn parse_detached_signature(raw: &[u8]) -> Result<DetachedSignature, String> {
    if raw.len() == 64 {
        let mut bytes = [0u8; 64];
        bytes.copy_from_slice(raw);
        return Ok(DetachedSignature {
            key_id: None,
            bytes,
        });
    }
    let text = std::str::from_utf8(raw)
        .map_err(|_| {
            format!(
                "invalid detached Ed25519 signature ({} bytes; expected 64 raw bytes, 128 hex chars, or base64)",
                raw.len()
            )
        })?
        .trim();

    let (key_id, payload) = if let Some(rest) = text.strip_prefix("ed25519:") {
        if let Some((id, val)) = rest.split_once(':') {
            (Some(id.trim().to_string()), val.trim())
        } else {
            (None, rest.trim())
        }
    } else {
        (None, text)
    };

    if payload.len() == 128 && payload.bytes().all(|b| b.is_ascii_hexdigit()) {
        let decoded = decode_hex(payload)?;
        let mut bytes = [0u8; 64];
        bytes.copy_from_slice(&decoded);
        return Ok(DetachedSignature { key_id, bytes });
    }

    if let Ok(decoded) = decode_base64(payload)
        && decoded.len() == 64
    {
        let mut bytes = [0u8; 64];
        bytes.copy_from_slice(&decoded);
        return Ok(DetachedSignature { key_id, bytes });
    }

    Err("unrecognized detached Ed25519 signature format".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex32(s: &str) -> [u8; 32] {
        decode_hex(s).unwrap().try_into().unwrap()
    }

    fn hex64(s: &str) -> [u8; 64] {
        decode_hex(s).unwrap().try_into().unwrap()
    }

    #[test]
    fn rfc8032_test_vectors_sign_and_verify() {
        // RFC 8032 Section 7.1 TEST 1 (empty message)
        let sk1 = hex32("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60");
        let pk1 = hex32("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
        let sig1 = hex64(
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155\
             5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
        );
        assert_eq!(public_key_from_seed(&sk1), pk1);
        assert_eq!(sign(&sk1, b""), sig1);
        assert!(verify(&pk1, b"", &sig1));
        assert!(!verify(&pk1, b"x", &sig1));

        // RFC 8032 Section 7.1 TEST 2 (1-byte message 0x72)
        let sk2 = hex32("4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb");
        let pk2 = hex32("3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c");
        let sig2 = hex64(
            "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da\
             085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00",
        );
        assert_eq!(public_key_from_seed(&sk2), pk2);
        assert_eq!(sign(&sk2, &[0x72]), sig2);
        assert!(verify(&pk2, &[0x72], &sig2));

        // RFC 8032 Section 7.1 TEST 3 (2-byte message 0xaf82)
        let sk3 = hex32("c5aa8df43f9f837bedb7442f31dcb7b166d38535076f094b85ce3a2e0b4458f7");
        let pk3 = hex32("fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025");
        let sig3 = hex64(
            "6291d657deec24024827e69c3abe01a30ce548a284743a445e3680d7db5ac3ac\
             18ff9b538d16f290ae67f760984dc6594a7c15e9716ed28dc027beceea1ec40a",
        );
        assert_eq!(public_key_from_seed(&sk3), pk3);
        assert_eq!(sign(&sk3, &[0xaf, 0x82]), sig3);
        assert!(verify(&pk3, &[0xaf, 0x82], &sig3));

        // Tampering a single bit in signature must fail.
        let mut tampered = sig3;
        tampered[0] ^= 0x01;
        assert!(!verify(&pk3, &[0xaf, 0x82], &tampered));

        // Non-canonical S >= L must fail.
        let mut non_canon = sig1;
        non_canon[32..64].copy_from_slice(&L);
        assert!(!verify(&pk1, b"", &non_canon));
    }

    #[test]
    fn keyring_rotation_and_format_parsers() {
        let seed_old = [0x11u8; 32];
        let seed_new = [0x22u8; 32];
        let pk_old = public_key_from_seed(&seed_old);
        let pk_new = public_key_from_seed(&seed_new);

        let ring = vec![
            TrustedPublicKey {
                key_id: "release-2025".to_string(),
                bytes: pk_old,
            },
            TrustedPublicKey {
                key_id: "release-2026".to_string(),
                bytes: pk_new,
            },
        ];

        let msg = b"deadbeef  ./toolchain/bin/rustc\n";
        let sig_old_raw = sign(&seed_old, msg);
        let sig_new_raw = sign(&seed_new, msg);

        let parsed_raw = parse_detached_signature(&sig_old_raw).unwrap();
        assert_eq!(
            verify_with_keyring(&ring, msg, &parsed_raw).unwrap(),
            "release-2025"
        );

        let hex_sig = format!("ed25519:release-2026:{}\n", encode_hex(&sig_new_raw));
        let parsed_hex = parse_detached_signature(hex_sig.as_bytes()).unwrap();
        assert_eq!(
            verify_with_keyring(&ring, msg, &parsed_hex).unwrap(),
            "release-2026"
        );

        // Untrusted key fails
        let untrusted_sig = sign(&[0x99u8; 32], msg);
        assert!(
            verify_with_keyring(
                &ring,
                msg,
                &parse_detached_signature(&untrusted_sig).unwrap()
            )
            .is_err()
        );

        // Hex public key parser
        let pk_hex = encode_hex(&pk_new);
        let parsed_pk = parse_public_key_bytes(pk_hex.as_bytes(), "hex-key").unwrap();
        assert_eq!(parsed_pk.bytes, pk_new);
    }
}
