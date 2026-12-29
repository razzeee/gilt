typedef unsigned long long U;
typedef struct { unsigned tag, payload; } Pair;
typedef struct { unsigned tag; U payload; } WidePair;

#ifndef __wasm__
typedef union { float value; unsigned bits; } F32;

static inline unsigned f32_finite(unsigned bits) {
    return (bits & 0x7fffffff) < 0x7f800000;
}

static inline unsigned f32_add(unsigned x, unsigned y) {
    F32 a = {.bits = x}, b = {.bits = y};
    F32 sum = {.value = a.value + b.value};
    return sum.bits;
}

static inline unsigned f32_gt(unsigned x, unsigned y) {
    F32 a = {.bits = x}, b = {.bits = y};
    return a.value > b.value;
}

static inline __int128 convert_checked(__int128 min, __int128 max, __int128 value) {
    if (value < min || value > max) __builtin_trap();
    return value;
}

static inline long long signed_calc(unsigned op, long long max, __int128 a, __int128 b) {
    __int128 value;
    switch (op) {
        case 43: value = a + b; break;
        case 45: value = a - b; break;
        case 42: value = a * b; break;
        case 47: if (!b) __builtin_trap(); value = a / b; break;
        case 37: if (!b) __builtin_trap(); value = a % b; break;
        default: __builtin_trap();
    }
    return convert_checked(-max - 1, max, value);
}
#endif

static inline U calc(unsigned op, U max, U a, U b) {
    U value;
    switch (op) {
        case 43:
            if (a > max - b) __builtin_trap();
            return a + b;
        case 45:
            if (a < b) __builtin_trap();
            return a - b;
        case 42:
            value = a * b;
            if (a && value / a != b) __builtin_trap();
            if (value > max) __builtin_trap();
            return value;
        case 47:
            if (!b) __builtin_trap();
            return a / b;
        case 37:
            if (!b) __builtin_trap();
            return a % b;
        default: __builtin_trap();
    }
}
