#include "program.h"
#include <assert.h>
#include <math.h>
#include <string.h>
#include <xmmintrin.h>

int main(void) {
    float f;
    double d;
    uint32_t single;
    uint64_t wide;
    assert(!gilt_c_v1_single(0x1.000002p0f, 0x1.fffffcp-1f, &f));
    memcpy(&single, &f, sizeof single);
    assert(single == 0);
    assert(!gilt_c_v1_double(0x1.0000000000001p0, 0x1.ffffffffffffep-1, &d));
    memcpy(&wide, &d, sizeof wide);
    assert(wide == 0);
    assert(!gilt_c_v1_half(0x1p-1073, &d));
    memcpy(&wide, &d, sizeof wide);
    assert(wide == 1);
    assert(!gilt_c_v1_half(-0x1p-1074, &d));
    memcpy(&wide, &d, sizeof wide);
    assert(wide == UINT64_C(0x8000000000000000));
    assert(!gilt_c_v1_quotient(1, 3, &f));
    memcpy(&single, &f, sizeof single);
    assert(single == UINT32_C(0x3eaaaaab));
    assert(!gilt_c_v1_quotient(0, 0, &f) && isnan(f));
    assert(!gilt_c_v1_quotient(-1, 0, &f) && isinf(f) && signbit(f));
    unsigned control = _mm_getcsr();
    _mm_setcsr(control | _MM_FLUSH_ZERO_ON);
    d = 42;
    assert(gilt_c_v1_half(0x1p-1073, &d) == 1 && d == 42);
    _mm_setcsr(control | _MM_ROUND_UP);
    assert(gilt_c_v1_half(1, &d) == 1 && d == 42);
    _mm_setcsr(control);
}
