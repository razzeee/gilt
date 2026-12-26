#include "program.h"

_Static_assert(GILT_V1_OK == 0 && GILT_V1_INVALID_ARGUMENT == 1 &&
               GILT_V1_PRECONDITION_FAILED == 2, "unexpected status codes");

int main(void) {
    uint8_t out = 17;
    if (gilt_abi_version() != 1) return 1;
    if (gilt_v1_flag(1, &out) != 0 || out != 1) return 2;
    if (gilt_v1_flag(1, 0) != 1) return 3;
    out = 17;
    for (int i = 2; i <= 255; ++i)
        if (gilt_v1_flag((uint8_t)i, &out) != 1 || out != 17) return 4;
    if (gilt_v1_flag(0, &out) != 2 || out != 17) return 5;
    if (gilt_v1_flag(1, &out) != 0 || out != 1) return 6;
    return 0;
}
