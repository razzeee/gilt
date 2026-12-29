#include <stdint.h>

typedef struct { __int128 tag, payload; } Tagged;

static __int128 checked(__int128 n, __int128 min, __int128 max) {
    if (n < min || n > max) trap();
    return n;
}

static int64_t divisor(int64_t n) {
    if (!n) trap();
    return n;
}

static uint64_t arith(unsigned op, uint64_t a, uint64_t b, uint64_t max) {
    __uint128_t v;
    switch (op) {
        case 0: v = (__uint128_t)a + b; break;
        case 1: if (a < b) trap(); v = a - b; break;
        case 2: v = (__uint128_t)a * b; break;
        case 3: if (!b) trap(); v = a / b; break;
        case 4: if (!b) trap(); v = a % b; break;
        default: trap();
    }
    if (v > max) trap();
    return (uint64_t)v;
}
