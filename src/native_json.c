#include <stddef.h>
#include <stdio.h>

enum { JSON_LIMIT = 1048576 };

static gilt_json_error json_error(const char *path, const char *reason) {
    gilt_json_error error = {.reason = reason};
    snprintf(error.path, sizeof error.path, "%s", path);
    return error;
}

typedef struct {
    const char *path;
    size_t offset;
    enum { JSON_STRING, JSON_BOOL, JSON_U8, JSON_U64 } type;
    unsigned optional, nullable, limit;
} JsonField;

typedef struct {
    uint8_t *p, *end;
} JsonInput;

static void json_space(JsonInput *in) {
    while (in->p < in->end && memchr(" \t\r\n", *in->p, 4)) in->p++;
}

static int json_take(JsonInput *in, const char *token) {
    json_space(in);
    size_t n = strlen(token);
    if (n > (size_t)(in->end - in->p) || memcmp(in->p, token, n)) return 0;
    in->p += n;
    return 1;
}

static int json_hex(JsonInput *in) {
    if (in->end - in->p < 4) return -1;
    int value = 0;
    for (int i = 0; i < 4; i++) {
        int c = *in->p++;
        if (c >= '0' && c <= '9') value = value * 16 + c - '0';
        else if ((c | 32) >= 'a' && (c | 32) <= 'f') value = value * 16 + (c | 32) - 'a' + 10;
        else return -1;
    }
    return value;
}

static int json_string(JsonInput *in, gilt_utf8 *text) {
    if (!json_take(in, "\"")) return 0;
    uint8_t *start = in->p, *out = start;
    while (in->p < in->end) {
        unsigned c = *in->p++;
        if (c == '"') {
            *text = (gilt_utf8){start, out - start};
            return valid_utf8(*text);
        }
        if (c < 32) return 0;
        if (c != '\\') {
            *out++ = c;
            continue;
        }
        if (in->p == in->end) return 0;
        c = *in->p++;
        if (c != 'u') {
            const char *escapes = "\"\\/bfnrt";
            const char *escape = memchr(escapes, c, 8);
            if (!escape) return 0;
            *out++ = "\"\\/\b\f\n\r\t"[escape - escapes];
            continue;
        }
        int v = json_hex(in);
        if (v < 0 || (v >= 0xdc00 && v < 0xe000)) return 0;
        if (v >= 0xd800 && v < 0xdc00) {
            if (in->end - in->p < 2 || memcmp(in->p, "\\u", 2)) return 0;
            in->p += 2;
            int low = json_hex(in);
            if (low < 0xdc00 || low >= 0xe000) return 0;
            v = 0x10000 + ((v - 0xd800) << 10) + low - 0xdc00;
        }
        if (v >= 65536) {
            *out++ = 0xf0 | (v >> 18);
            *out++ = 0x80 | ((v >> 12) & 63);
        } else if (v >= 2048) *out++ = 0xe0 | (v >> 12);
        else if (v >= 128) *out++ = 0xc0 | (v >> 6);
        if (v >= 2048) *out++ = 0x80 | ((v >> 6) & 63);
        *out++ = v < 128 ? v : 0x80 | (v & 63);
    }
    return 0;
}

static int json_integer(gilt_utf8 digits, uint64_t *value) {
    if (!digits.len || digits.len > 20 || (digits.len > 1 && digits.data[0] == '0')) return 0;
    uint64_t n = 0;
    for (size_t i = 0; i < digits.len; i++) {
        unsigned d = digits.data[i] - '0';
        if (d > 9 || n > (UINT64_MAX - d) / 10) return 0;
        n = n * 10 + d;
    }
    *value = n;
    return 1;
}

static int json_value(JsonInput *in, const JsonField *field, gilt_json_field *value) {
    if (field->nullable && json_take(in, "null")) {
        value->state = GILT_NULL;
        return 1;
    }
    value->state = GILT_VALUE;
    json_space(in);
    gilt_utf8 digits;
    switch (field->type) {
    case JSON_STRING:
        return json_string(in, &value->text) && scalar_count(value->text) <= field->limit;
    case JSON_BOOL:
        value->number = json_take(in, "true");
        return value->number || json_take(in, "false");
    case JSON_U64:
        return json_string(in, &digits) && json_integer(digits, &value->number);
    case JSON_U8: {
        uint8_t *start = in->p;
        while (in->p < in->end && *in->p >= '0' && *in->p <= '9') in->p++;
        return json_integer((gilt_utf8){start, in->p - start}, &value->number) && value->number <= 255;
    }
    }
    return 0;
}

static gilt_json_error json_read(const JsonField *fields, gilt_utf8 input, void *record, gilt_utf8 *storage) {
    if (!input.data || !input.len || input.len > JSON_LIMIT)
        return json_error("$", "invalid input size");
    uint8_t *data = malloc(input.len);
    if (!data) return json_error("$", "allocation failed");
    memcpy(data, input.data, input.len);
    JsonInput in = {data, data + input.len};
    gilt_json_error error = json_error("$", "expected JSON object");
    if (!json_take(&in, "{")) goto failed;
    if (!json_take(&in, "}")) {
        for (;;) {
            json_space(&in);
            size_t start = in.p - data;
            error = json_error("$", "invalid field name");
            gilt_utf8 key;
            if (!json_string(&in, &key)) goto failed;
            const JsonField *f = fields;
            while (f->path && (strlen(f->path + 2) != key.len || memcmp(f->path + 2, key.data, key.len))) f++;
            if (!f->path) {
                snprintf(error.path, sizeof error.path, "$[@%zu:%td]", start, in.p - data);
                error.reason = "unknown field";
                goto failed;
            }
            error = json_error(f->path, "duplicate field");
            gilt_json_field *value = (void *)((uint8_t *)record + f->offset);
            if (value->state != GILT_MISSING) goto failed;
            error.reason = "invalid value";
            if (!json_take(&in, ":") || !json_value(&in, f, value)) goto failed;
            if (json_take(&in, "}")) break;
            error.reason = "invalid field terminator";
            if (!json_take(&in, ",")) goto failed;
        }
    }
    json_space(&in);
    if (in.p != in.end) {
        error = json_error("$", "trailing input");
        goto failed;
    }
    for (const JsonField *f = fields; f->path; f++) {
        gilt_json_field *value = (void *)((uint8_t *)record + f->offset);
        if (!f->optional && value->state == GILT_MISSING) {
            error = json_error(f->path, "missing field");
            goto failed;
        }
    }
    *storage = (gilt_utf8){data, input.len};
    return (gilt_json_error){0};
failed:
    free(data);
    return error;
}

typedef struct {
    uint8_t *data;
    size_t len, capacity;
} JsonOutput;

static int json_append(JsonOutput *out, const void *data, size_t n) {
    if (n > JSON_LIMIT - out->len) return 0;
    if (out->len + n > out->capacity) {
        size_t capacity = out->capacity ? out->capacity : 128;
        while (capacity < out->len + n) capacity *= 2;
        void *bytes = realloc(out->data, capacity);
        if (!bytes) return 0;
        out->data = bytes;
        out->capacity = capacity;
    }
    memcpy(out->data + out->len, data, n);
    out->len += n;
    return 1;
}

static int json_quote(JsonOutput *out, gilt_utf8 text) {
    if (!json_append(out, "\"", 1)) return 0;
    for (size_t i = 0; i < text.len; i++) {
        uint8_t c = text.data[i];
        const char *special = "\"\\\b\f\n\r\t";
        const char *escape = memchr(special, c, 7);
        if (escape) {
            uint8_t pair[] = {'\\', "\"\\bfnrt"[escape - special]};
            if (!json_append(out, pair, 2)) return 0;
        } else if (c < 32) {
            char hex[7];
            snprintf(hex, sizeof hex, "\\u%04x", (unsigned)c);
            if (!json_append(out, hex, 6)) return 0;
        } else if (!json_append(out, &c, 1)) return 0;
    }
    return json_append(out, "\"", 1);
}

static gilt_json_error json_write(const JsonField *fields, const void *record, gilt_utf8 *result) {
    JsonOutput out = {0};
    const char *path = "$";
    if (!json_append(&out, "{", 1)) goto limit;
    for (const JsonField *f = fields; f->path; f++) {
        const gilt_json_field *value = (const void *)((const uint8_t *)record + f->offset);
        if (value->state == GILT_MISSING && f->optional) continue;
        path = f->path;
        if (!json_append(&out, out.len == 1 ? "\"" : ",\"", out.len == 1 ? 1 : 2) ||
            !json_append(&out, path + 2, strlen(path + 2)) || !json_append(&out, "\":", 2)) goto limit;
        if (value->state == GILT_NULL && f->nullable) {
            if (!json_append(&out, "null", 4)) goto limit;
        } else if (value->state != GILT_VALUE) goto invalid;
        else if (f->type == JSON_STRING) {
            if (value->text.len > JSON_LIMIT || !valid_utf8(value->text) ||
                scalar_count(value->text) > f->limit) goto invalid;
            if (!json_quote(&out, value->text)) goto limit;
        } else if (f->type == JSON_BOOL) {
            if (value->number > 1) goto invalid;
            if (!json_append(&out, value->number ? "true" : "false", value->number ? 4 : 5)) goto limit;
        } else {
            if (f->type == JSON_U8 && value->number > 255) goto invalid;
            char digits[23];
            int n = snprintf(digits, sizeof digits, f->type == JSON_U64 ? "\"%llu\"" : "%llu",
                             (unsigned long long)value->number);
            if (!json_append(&out, digits, n)) goto limit;
        }
    }
    if (!json_append(&out, "}", 1)) goto limit;
    *result = (gilt_utf8){out.data, out.len};
    return (gilt_json_error){0};
invalid:
    free(out.data);
    return json_error(path, "invalid value");
limit:
    free(out.data);
    return json_error(path, "output limit or allocation failure");
}
