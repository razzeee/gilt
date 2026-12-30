typedef unsigned long long U;
typedef struct { unsigned tag, payload; } Pair;
typedef struct { unsigned tag; U payload; } WidePair;

#ifndef __wasm__
typedef union { float value; unsigned bits; } F32;
typedef union { double value; U bits; } F64;

static inline unsigned f64_finite(U bits) {
    return (bits & 0x7fffffffffffffffULL) < 0x7ff0000000000000ULL;
}

static inline U f64_add(U x, U y) {
    F64 a = {.bits = x}, b = {.bits = y};
    F64 sum = {.value = a.value + b.value};
    return sum.bits;
}

static inline unsigned f64_gt(U x, U y) {
    F64 a = {.bits = x}, b = {.bits = y};
    return a.value > b.value;
}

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

static inline U f32_to_f64(unsigned x) {
    return (F64){.value = (F32){.bits = x}.value}.bits;
}

static inline unsigned f64_to_f32(U x) {
    double v = (F64){.bits = x}.value;
    if (f64_finite(x)) {
        if (v >= 0x1.ffffffp127 || v <= -0x1.ffffffp127) __builtin_trap();
        if (v > 0x1.fffffep127) return 0x7f7fffff;
        if (v < -0x1.fffffep127) return 0xff7fffff;
    }
    return (F32){.value = (float)v}.bits;
}

static inline unsigned int_to_f32(__int128 x) {
    return (F32){.value = (float)x}.bits;
}

static inline U int_to_f64(__int128 x) {
    return (F64){.value = (double)x}.bits;
}

static inline __int128 reading_to_int(U max, unsigned is_signed, unsigned wide, U bits) {
    double v = wide ? (F64){.bits = bits}.value : (F32){.bits = bits}.value;
    double upper = (double)max + 1.0;
    int above_min = is_signed ? (max == 0x7fffffffffffffffULL ? v >= -0x1p63 : v > -upper - 1.0)
                              : v > -1.0;
    if (!above_min || !(v < upper)) __builtin_trap();
    return (__int128)v;
}

#endif

static inline __int128 convert_checked(__int128 min, __int128 max, __int128 value) {
    if (value < min || value > max) __builtin_trap();
    return value;
}

static inline long long signed_calc(unsigned op, long long max, __int128 a, __int128 b) {
    __int128 value;
#ifdef __wasm__
    long long x = a, y = b;
    switch (op) {
        case 43: value = a + b; break;
        case 45: value = a - b; break;
        case 42: {
            U left = x < 0 ? 0ULL - x : (U)x;
            U right = y < 0 ? 0ULL - y : (U)y;
            U limit = (U)max + ((x < 0) != (y < 0));
            if (left && right > limit / left) __builtin_trap();
            return x * y;
        }
        case 47:
            if (!y || (x == -max - 1 && y == -1)) __builtin_trap();
            return x / y;
        case 37:
            if (!y) __builtin_trap();
            return y == -1 ? 0 : x % y;
        default: __builtin_trap();
    }
#else
    switch (op) {
        case 43: value = a + b; break;
        case 45: value = a - b; break;
        case 42: value = a * b; break;
        case 47: if (!b) __builtin_trap(); value = a / b; break;
        case 37: if (!b) __builtin_trap(); value = a % b; break;
        default: __builtin_trap();
    }
#endif
    return convert_checked(-max - 1, max, value);
}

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
