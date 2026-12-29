#include "program.h"
#include <math.h>
#include <stdio.h>
#include <string.h>

int main(void) {
    const struct {
        const char *label;
        float reading;
        uint64_t expected;
    } cases[] = {
        {"A", 16777218.0f, 1},
        {"温é😀", 16777218.0f, 1},
        {"温é😀A", 16777218.0f, 0},
        {"", 16777218.0f, 0},
        {"温é😀", 16777216.0f, 0},
        {"温é😀", INFINITY, 0},
        {"温é😀", -INFINITY, 0},
        {"温é😀", NAN, 0},
    };
    for (size_t i = 0; i < sizeof cases / sizeof *cases; i++) {
        const char *label = cases[i].label;
        gilt_utf8 text = {(const uint8_t *)label, strlen(label)};
        uint64_t result = UINT64_MAX;
        int status = gilt_c_v1_alert(text, cases[i].reading, &result);
        if (status || result != cases[i].expected) {
            fprintf(stderr, "Unexpected decision for \"%s\" at %a (status %d)\n",
                    label, cases[i].reading, status);
            return 1;
        }
    }
    return 0;
}
