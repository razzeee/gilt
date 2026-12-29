#include "program.h"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef TRACK_ALLOCATIONS
#include <stddef.h>
void *__real_malloc(size_t);
void __real_free(void *);
static size_t live, peak;
static int fail_after = -1;

void *__wrap_malloc(size_t n) {
    if (!fail_after) return NULL;
    if (fail_after > 0) fail_after--;
    max_align_t *p = __real_malloc(sizeof *p + n);
    assert(p);
    memcpy(p, &n, sizeof n);
    live += n;
    if (live > peak) peak = live;
    return p + 1;
}

void __wrap_free(void *data) {
    if (!data) return;
    max_align_t *p = (max_align_t *)data - 1;
    size_t n;
    memcpy(&n, p, sizeof n);
    assert(live >= n);
    live -= n;
    __real_free(p);
}
#endif

int main(void) {
    const uint8_t bytes[] = {'x', 0, 0xf0, 0x9f, 0x98, 0x80, 'e', 0xcc, 0x81};
    const uint8_t joined[] = {0, 0xf0, 0x9f, 0x98, 0x80, 'e', 0xcc, 0x81, 0xc3, 0xa9};
    uint8_t *input = malloc(sizeof bytes);
    memcpy(input, bytes, sizeof bytes);
    gilt_utf8 kept = {0};
    assert(!gilt_c_v1_clip((gilt_utf8){input, sizeof bytes}, 1, 4, &kept));
    memset(input, 0xff, sizeof bytes);
    free(input);
    const gilt_utf8 invalid[] = {
        {NULL, 1}, {bytes, UINT64_MAX},
        {(const uint8_t *)"x\x80", 2}, {(const uint8_t *)"\xc0\x80", 2},
        {(const uint8_t *)"\xe0\x80\x80", 3}, {(const uint8_t *)"\xed\xa0\x80", 3},
        {(const uint8_t *)"\xf0\x80\x80\x80", 4}, {(const uint8_t *)"\xf4\x90\x80\x80", 4},
        {(const uint8_t *)"\xf0\x9f\x98", 3}, {(const uint8_t *)"\xc2x", 2}
    };
    gilt_utf8 sentinel = {bytes, sizeof bytes};
    for (size_t i = 0; i < sizeof invalid / sizeof *invalid; i++) {
        assert(gilt_c_v1_join(invalid[i], &sentinel) == 1);
        assert(sentinel.data == bytes && sentinel.len == sizeof bytes);
    }
    assert(gilt_c_v1_clip(kept, 4, 1, &sentinel) == 3);
    assert(gilt_c_v1_clip(kept, 1, UINT64_MAX, &sentinel) == 3);
#ifdef TRACK_ALLOCATIONS
    peak = live;
#endif
    assert(gilt_c_v1_prefix(kept, 6, &sentinel) == 3);
    assert(sentinel.data == bytes && sentinel.len == sizeof bytes);
#ifdef TRACK_ALLOCATIONS
    assert(peak > kept.len && live == kept.len);
#endif
    gilt_utf8 prefix = {0};
    assert(!gilt_c_v1_prefix(kept, 3, &prefix));
    assert(prefix.len == 6 && fwrite(prefix.data, 1, prefix.len, stdout) == prefix.len);
    gilt_utf8_release(&prefix);
    static const uint8_t large[1048577];
    gilt_utf8 exact = {0};
    assert(!gilt_c_v1_clip((gilt_utf8){large, sizeof large}, 0, 1048576, &exact));
    assert(exact.len == 1048576 && !memcmp(exact.data, large, exact.len));
    gilt_utf8_release(&exact);
    assert(gilt_c_v1_clip((gilt_utf8){large, sizeof large}, 0, sizeof large, &sentinel) == 2);
    assert(sentinel.data == bytes && sentinel.len == sizeof bytes);
    assert(gilt_c_v1_join((gilt_utf8){large, 524288}, &sentinel) == 2);
    assert(sentinel.data == bytes && sentinel.len == sizeof bytes);
#ifdef TRACK_ALLOCATIONS
    assert(live == kept.len);
    for (int i = 0; i < 2; i++) {
        fail_after = i;
        assert(gilt_c_v1_join(kept, &sentinel) == 2);
        assert(sentinel.data == bytes && sentinel.len == sizeof bytes);
        assert(live == kept.len);
    }
    fail_after = -1;
    peak = live;
#endif
    for (int i = 0; i < 1000; i++) {
        gilt_utf8 out = {0};
        assert(kept.len == sizeof bytes - 1 && !memcmp(kept.data, bytes + 1, kept.len));
        assert(!gilt_c_v1_join(kept, &out));
        assert(out.len == sizeof joined && !memcmp(out.data, joined, out.len));
        gilt_utf8_release(&out);
        assert(!out.data && !out.len);
        assert(!gilt_c_v1_clip(kept, 1, 1, &out));
        assert(out.len == 4 && !memcmp(out.data, bytes + 2, out.len));
#ifdef TRACK_ALLOCATIONS
        assert(live == kept.len + out.len);
#endif
        gilt_utf8_release(&out);
        assert(!out.data && !out.len);
        assert(!gilt_c_v1_clip(kept, 4, 0, &out));
        assert(!out.len);
        gilt_utf8_release(&out);
#ifdef TRACK_ALLOCATIONS
        assert(live == kept.len);
#endif
    }
    gilt_utf8_release(&kept);
#ifdef TRACK_ALLOCATIONS
    assert(!live && peak >= sizeof joined + sizeof bytes - 1);
    printf("peak %zu bytes, retained %zu bytes\n", peak, live);
#endif
}
