typedef unsigned long long U;
typedef struct { unsigned tag, payload; } Pair;
typedef struct { unsigned tag; U payload; } WidePair;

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
