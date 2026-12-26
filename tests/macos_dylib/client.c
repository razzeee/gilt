#include "program.h"
#include <dlfcn.h>
#include <stdio.h>

_Static_assert(GILT_V1_OK == 0 && GILT_V1_INVALID_ARGUMENT == 1 &&
               GILT_V1_PRECONDITION_FAILED == 2, "unexpected status codes");

int main(void) {
    void *lib = dlopen("./libprogram.dylib", RTLD_NOW | RTLD_LOCAL);
    if (!lib) {
        fprintf(stderr, "%s\n", dlerror());
        return 1;
    }
    uint32_t (*version)(void) = dlsym(lib, "gilt_abi_version");
    int32_t (*flag)(uint8_t, uint8_t *) = dlsym(lib, "gilt_v1_flag");
    if (!version || !flag || version() != 1) return 2;
    uint8_t out = 17;
    for (int i = 2; i <= 255; ++i) {
        if (flag((uint8_t)i, &out) != 1 || out != 17) return 3;
    }
    if (flag(1, &out) != 0 || out != 1) return 4;
    out = 17;
    if (flag(0, &out) != 2 || out != 17) return 5;
    if (flag(1, &out) != 0 || out != 1) return 6;
    if (flag(1, NULL) != 1) return 7;
    out = 17;
    if (flag(1, &out) != 0 || out != 1) return 8;
    return dlclose(lib) != 0;
}
