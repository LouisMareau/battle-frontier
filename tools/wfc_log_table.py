"""The WFC solver's log table: FRAC[m] = round(65536 * log2(1 + m / 256)) for m in 0..256.

Run by hand, never by a build: `python tools/wfc_log_table.py`. It reads nothing, works in
40-digit decimals, rounds half up, and prints the array and its FNV-1a hash (64 bits, over
each value's four little-endian bytes) as Rust, for crates/world/src/wfc/logtab.rs. The
committed table is the authority; this only says where it came from.
"""

from decimal import ROUND_HALF_UP, Decimal, getcontext

getcontext().prec = 40

LN2 = Decimal(2).ln()


def frac(m):
    return int((Decimal(65536) * (Decimal(1) + Decimal(m) / Decimal(256)).ln() / LN2).quantize(Decimal(1), rounding=ROUND_HALF_UP))


def fnv1a(values):
    h = 0xCBF29CE484222325
    for v in values:
        for b in v.to_bytes(4, "little"):
            h ^= b
            h = (h * 0x100000001B3) % (1 << 64)
    return h


table = [frac(m) for m in range(256)]
rows = ["    " + ", ".join(str(v) for v in table[i:i + 16]) + "," for i in range(0, 256, 16)]
print("pub const FRAC: [u32; 256] = [")
print("\n".join(rows))
print("];")
print(f"pub const FRAC_HASH: u64 = 0x{fnv1a(table):016x};")
