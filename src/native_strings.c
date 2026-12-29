#include <stdlib.h>
#include <string.h>

static int valid_utf8(gilt_utf8 s) {
    if (s.len > PTRDIFF_MAX || (s.len && !s.data)) return 0;
    for (uint64_t i = 0; i < s.len;) {
        uint8_t b = s.data[i++];
        if (b < 0x80) continue;
        if (b < 0xc2 || b > 0xf4) return 0;
        unsigned n = b < 0xe0 ? 1 : b < 0xf0 ? 2 : 3;
        if (n > s.len - i) return 0;
        uint8_t first = s.data[i];
        if ((b == 0xe0 && first < 0xa0) || (b == 0xed && first >= 0xa0) ||
            (b == 0xf0 && first < 0x90) || (b == 0xf4 && first >= 0x90)) return 0;
        while (n--) if ((s.data[i++] & 0xc0) != 0x80) return 0;
    }
    return 1;
}

static uint64_t scalar_count(gilt_utf8 s) {
    uint64_t count = 0;
    for (uint64_t i = 0; i < s.len; i++) count += (s.data[i] & 0xc0) != 0x80;
    return count;
}

static uint64_t advance(gilt_utf8 s, uint64_t i, uint64_t n) {
    while (n--) {
        if (i == s.len) trap();
        do i++; while (i < s.len && (s.data[i] & 0xc0) == 0x80);
    }
    return i;
}

static gilt_utf8 text_slice(gilt_utf8 s, uint64_t start, uint64_t count) {
    uint64_t begin = advance(s, 0, start);
    uint64_t end = advance(s, begin, count);
    if (begin == end) return (gilt_utf8){0};
    return (gilt_utf8){s.data + begin, end - begin};
}

static int text_equal(gilt_utf8 a, gilt_utf8 b) {
    return a.len == b.len && (!a.len || !memcmp(a.data, b.data, a.len));
}

typedef struct TextBlock {
    struct TextBlock *next;
    uint8_t bytes[];
} TextBlock;

static _Thread_local TextBlock *scratch;
static _Thread_local size_t allocated;

static void clear_text(void) {
    while (scratch) {
        TextBlock *block = scratch;
        scratch = block->next;
        free(block);
    }
    allocated = 0;
}

static void *allocate_text(uint64_t bytes) {
    if (bytes > 1048576 - allocated) longjmp(failure, 2);
    void *p = malloc(bytes);
    if (!p) longjmp(failure, 2);
    allocated += bytes;
    return p;
}

static gilt_utf8 text_concat(gilt_utf8 a, gilt_utf8 b) {
    if (!a.len) return b;
    if (!b.len) return a;
    if (a.len > UINT64_MAX - sizeof(TextBlock) - b.len) longjmp(failure, 2);
    TextBlock *block = allocate_text(sizeof(TextBlock) + a.len + b.len);
    block->next = scratch;
    scratch = block;
    memcpy(block->bytes, a.data, a.len);
    memcpy(block->bytes + a.len, b.data, b.len);
    return (gilt_utf8){block->bytes, a.len + b.len};
}

static gilt_utf8 own_text(gilt_utf8 s) {
    if (!s.len) return (gilt_utf8){0};
    uint8_t *bytes = allocate_text(s.len);
    memcpy(bytes, s.data, s.len);
    return (gilt_utf8){bytes, s.len};
}

void gilt_utf8_release(gilt_utf8 *result) {
    free((void *)result->data);
    *result = (gilt_utf8){0};
}
