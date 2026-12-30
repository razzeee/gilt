#include <png.h>
#include <stddef.h>
#include <string.h>

enum { INPUT_LIMIT = 32 << 20, ARENA_SIZE = 36 << 20 };

typedef struct {
    uint8_t initialized;
    png_structp reader;
    png_infop info;
    png_colorp palette;
    png_bytep alpha;
    int colors, alphas;
    size_t length, offset, used;
    uint32_t width, remaining;
    GiltStatus status;
    uint8_t input[INPUT_LIMIT];
} Decoder;

static void *allocate(png_structp png, png_alloc_size_t size) {
    Decoder *d = png_get_mem_ptr(png);
    size_t alignment = _Alignof(max_align_t);
    size_t start = (d->used + alignment - 1) / alignment * alignment;
    if (size > ARENA_SIZE - start) {
        d->status = GILT_LIMIT;
        return NULL;
    }
    d->used = start + size;
    return (uint8_t *)d + start;
}

static void discard(png_structp png, void *ptr) {
    (void)png;
    (void)ptr;
}

static void fail(png_structp png, const char *message) {
    (void)message;
    png_longjmp(png, 1);
}

static void read_bytes(png_structp png, uint8_t *out, size_t count) {
    Decoder *d = png_get_io_ptr(png);
    if (count > d->length - d->offset) png_error(png, "truncated input");
    memcpy(out, d->input + d->offset, count);
    d->offset += count;
}

static int check_chunk(png_structp png, png_unknown_chunkp chunk) {
    if (!memcmp(chunk->name, "acTL", 4)) {
        Decoder *d = png_get_user_chunk_ptr(png);
        d->status = GILT_UNSUPPORTED;
        return -1;
    }
    return (chunk->name[0] & 0x20) ? 1 : -1;
}

GiltStatus gilt_open(void *arena, uint64_t size) {
    if (size < ARENA_SIZE) return GILT_LIMIT;
    Decoder *d = arena;
    d->used = sizeof *d;
    d->status = GILT_INVALID;
    d->reader = png_create_read_struct_2(PNG_LIBPNG_VER_STRING, NULL, fail, fail,
                                         d, allocate, discard);
    if (!d->reader) return GILT_HOST;
    d->initialized = 1;
    return GILT_OK;
}

void gilt_close(void *arena) {
    if (*(uint8_t *)arena) {
        Decoder *d = arena;
        png_destroy_read_struct(&d->reader, &d->info, NULL);
        d->initialized = 0;
    }
}

GiltResult gilt_step(void *arena, uint32_t op, const uint8_t *input,
                     uint64_t n, uint8_t *output, uint64_t cap) {
    Decoder *d = arena;
    png_structp png = d->reader;
    if (setjmp(png_jmpbuf(png))) return (GiltResult){.status = d->status};
    if (op == 0 && !d->info) {
        if (n > INPUT_LIMIT - d->length) return (GiltResult){.status = GILT_LIMIT};
        memcpy(d->input + d->length, input, n);
        d->length += n;
        return (GiltResult){GILT_OK};
    }
    if (op == 1 && !d->info) {
        if (d->length < 33 || png_sig_cmp(d->input, 0, 8) ||
            memcmp(d->input + 8, "\0\0\0\rIHDR", 8))
            return (GiltResult){.status = GILT_INVALID};
        uint32_t width = png_get_uint_32(d->input + 16);
        uint32_t height = png_get_uint_32(d->input + 20);
        if (width > 16384 || height > 16384 || (uint64_t)width * height > (1 << 24))
            return (GiltResult){.status = GILT_LIMIT};
        d->info = png_create_info_struct(png);
        if (!d->info) return (GiltResult){.status = GILT_LIMIT};
        png_set_read_fn(png, d, read_bytes);
        png_set_read_user_chunk_fn(png, d, check_chunk);
        png_set_crc_action(png, PNG_CRC_ERROR_QUIT, PNG_CRC_ERROR_QUIT);
        png_read_info(png, d->info);
        d->width = png_get_image_width(png, d->info);
        d->remaining = png_get_image_height(png, d->info);
        int color = png_get_color_type(png, d->info);
        if (png_get_bit_depth(png, d->info) > 8 ||
            png_get_interlace_type(png, d->info) != PNG_INTERLACE_NONE)
            return (GiltResult){.status = GILT_UNSUPPORTED};
        if (color == PNG_COLOR_TYPE_PALETTE) {
            if (!png_get_PLTE(png, d->info, &d->palette, &d->colors))
                return (GiltResult){.status = GILT_INVALID};
            png_get_tRNS(png, d->info, &d->alpha, &d->alphas, NULL);
            png_set_packing(png);
        } else {
            png_set_expand(png);
            if (!(color & PNG_COLOR_MASK_COLOR)) png_set_gray_to_rgb(png);
            if (!(color & PNG_COLOR_MASK_ALPHA) && !png_get_valid(png, d->info, PNG_INFO_tRNS))
                png_set_add_alpha(png, 255, PNG_FILLER_AFTER);
        }
        png_read_update_info(png, d->info);
        if (png_get_rowbytes(png, d->info) != (size_t)d->width * (d->palette ? 1 : 4))
            return (GiltResult){.status = GILT_INVALID};
        return (GiltResult){GILT_OK, 0, ((uint64_t)d->width << 32) | d->remaining};
    }
    if (op == 2 && d->remaining) {
        size_t stride = d->width * 4;
        if (cap < stride) return (GiltResult){.status = GILT_SHORT};
        size_t count = 0;
        while (d->remaining && cap - count >= stride) {
            uint8_t *row = output + count;
            png_read_row(png, row, NULL);
            if (d->palette) {
                for (size_t x = d->width; x-- > 0;) {
                    int index = row[x];
                    if (index >= d->colors) return (GiltResult){.status = GILT_INVALID};
                    png_color rgb = d->palette[index];
                    row[4*x] = rgb.red;
                    row[4*x+1] = rgb.green;
                    row[4*x+2] = rgb.blue;
                    row[4*x+3] = index < d->alphas ? d->alpha[index] : 255;
                }
            }
            count += stride;
            d->remaining--;
        }
        if (!d->remaining) {
            png_read_end(png, d->info);
            if (d->offset != d->length) return (GiltResult){.status = GILT_INVALID};
        }
        return (GiltResult){GILT_OK, count, 0};
    }
    return (GiltResult){.status = GILT_INVALID};
}
