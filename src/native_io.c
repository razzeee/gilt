static int space(int c) {
    return c == ' ' || (c >= '\t' && c <= '\r');
}

static int number(__int128 *value, __int128 min, __int128 max) {
    int c;
    do c = getchar_unlocked(); while (space(c));
    if (c == EOF) return 0;
    int negative = c == '-' && min < 0;
    if (c == '+' || negative) c = getchar_unlocked();
    if (c < '0' || c > '9') exit(4);
    uint64_t n = 0;
    do {
        if (__builtin_mul_overflow(n, 10, &n) ||
            __builtin_add_overflow(n, c - '0', &n)) exit(4);
        c = getchar_unlocked();
    } while (c >= '0' && c <= '9');
    if (c != EOF && !space(c)) exit(4);
    *value = negative ? -(__int128)n : (__int128)n;
    if (*value < min || *value > max) exit(4);
    return 1;
}

static void answer(__int128 value) {
    if (value < 0) putchar_unlocked('-');
    uint64_t n = value < 0 ? -value : value;
    char digits[20];
    unsigned count = 0;
    while (n >= 10) {
        digits[count++] = '0' + n % 10;
        n /= 10;
    }
    putchar_unlocked('0' + n);
    while (count) putchar_unlocked(digits[--count]);
    putchar_unlocked('\n');
}
