#include <inttypes.h>

static void answer_f32(float x) {
    uint32_t bits;
    memcpy(&bits, &x, sizeof bits);
    if (isnan(x)) bits = UINT32_C(0x7fc00000);
    printf("{\"type\":\"f32\",\"bits\":\"0x%08" PRIx32 "\"}\n", bits);
}

static void answer_f64(double x) {
    uint64_t bits;
    memcpy(&bits, &x, sizeof bits);
    if (isnan(x)) bits = UINT64_C(0x7ff8000000000000);
    printf("{\"type\":\"f64\",\"bits\":\"0x%016" PRIx64 "\"}\n", bits);
}

static void expect(const char *text) {
    while (*text) if (getchar_unlocked() != *text++) exit(4);
}

static uint64_t read_bits(int width) {
    int c;
    do c = getchar_unlocked(); while (space(c));
    if (c != '{') exit(4);
    expect("\"");
    c = getchar_unlocked();
    const char *type = width == 32 ? "ype\":\"f32\"" : "ype\":\"f64\"";
    if (c == 't') {
        expect(type);
        expect(",\"b");
    } else if (c != 'b') exit(4);
    expect("its\":\"0x");
    uint64_t bits = 0;
    for (int i = 0; i < width; i += 4) {
        int digit = getchar_unlocked();
        bits <<= 4;
        if (digit >= '0' && digit <= '9') bits |= digit - '0';
        else if (digit >= 'a' && digit <= 'f') bits |= digit - 'a' + 10;
        else exit(4);
    }
    expect("\"");
    if (c == 'b') {
        expect(",\"t");
        expect(type);
    }
    expect("}");
    c = getchar_unlocked();
    if (c != EOF && !space(c)) exit(4);
    return bits;
}
