#include "program.h"
#include <assert.h>
#include <stdlib.h>
#include <string.h>

#define TEXT(s) ((gilt_utf8){(const uint8_t *)(s), sizeof(s)-1})

int main(void) {
    gilt_json_record_wide wide = {0};
    char *input = malloc(300012);
    assert(input);
    memcpy(input, "{\"rows\":[", 9);
    for (size_t i = 0; i < 100000; i++) memcpy(input+9+3*i, "{},", 3);
    memcpy(input+300008, "]}", 2);
    gilt_json_error limit = gilt_json_decode_wide((gilt_utf8){(uint8_t *)input,300010}, &wide);
    assert(limit.reason && !strcmp(limit.reason,"allocation limit"));
    assert(!strcmp(limit.path,"$.rows[65536]") && !wide.allocations);
    memcpy(input+8+3*65536, "]}", 2);
    assert(!gilt_json_decode_wide((gilt_utf8){(uint8_t *)input,10+3*65536}, &wide).reason);
    assert(wide.field_rows.len == 65536);
    gilt_json_release_wide(&wide);
    free(input);
    gilt_json_record_page page = {0};
    const gilt_utf8 full = TEXT("{\"rows\":[{},{\"title\":null},"
        "{\"id\":\"18446744073709551615\",\"title\":\"東🦊\"}]}");
    assert(!gilt_json_decode_page(full, &page).reason);
    assert(page.field_rows.state == GILT_VALUE && page.field_rows.len == 3);
    gilt_json_item_page_rows *rows = page.field_rows.items;
    assert(rows[0].field_title.state == GILT_MISSING);
    assert(rows[1].field_title.state == GILT_NULL);
    assert(rows[2].field_id.number == UINT64_MAX && rows[2].field_title.text.len == 7);
    gilt_utf8 output = {0};
    assert(!gilt_json_encode_page(&page, &output).reason);
    assert(output.len == full.len && !memcmp(output.data, full.data, full.len));
    const gilt_utf8 deep = TEXT("{\"rows\":[{\"a\":[{\"b\":[{\"c\":[{\"n\":255}]}]}]}]}");
    const struct { gilt_utf8 input; const char *path; } invalid[] = {
        {TEXT("{\"rows\":[{},{},{},{}]}"), "$.rows[3]"},
        {TEXT("{\"rows\":[{},{\"rank\":NaN}]}"), "$.rows[1].rank"},
        {TEXT("{\"rows\":[{},{\"rank\":Infinity}]}"), "$.rows[1].rank"},
        {TEXT("{\"rows\":[{},{\"rank\":1e999}]}"), "$.rows[1].rank"},
        {TEXT("{\"rows\":[{},{\"title\":\"東🦊!\"}]}"), "$.rows[1].title"},
        {TEXT("{\"rows\":[{},{\"title\":\"\\ud800\"}]}"), "$.rows[1].title"},
        {TEXT("{\"rows\":[{},{\"title\":null,\"title\":\"\"}]}"), "$.rows[1].title"},
        {TEXT("{\"rows\":[{\"a\":[{\"b\":[{\"c\":[{\"n\":[{}]}]}]}]}]}"), "$.rows[0].a[0].b[0].c[0].n"}
    };
    for (size_t i = 0; i < sizeof invalid / sizeof *invalid; i++) {
        gilt_json_error failure = gilt_json_decode_page(invalid[i].input, &page);
        assert(failure.reason && !strcmp(failure.path, invalid[i].path));
        assert(page.field_rows.items == rows && rows[2].field_id.number == UINT64_MAX);
    }
    const uint8_t *saved = output.data;
    page.field_rows.len = 4;
    gilt_json_error failure = gilt_json_encode_page(&page, &output);
    assert(failure.reason && !strcmp(failure.path, "$.rows[3]") && output.data == saved);
    page.field_rows.len = 3;
    rows[2].field_rank = (gilt_json_field){.state = GILT_VALUE, .number = 256};
    failure = gilt_json_encode_page(&page, &output);
    assert(failure.reason && !strcmp(failure.path, "$.rows[2].rank"));
    assert(output.data == saved && output.len == full.len && !memcmp(saved, full.data, full.len));
    gilt_utf8_release(&output);
    gilt_json_release_page(&page);
    uint8_t *bytes = malloc(1048577);
    assert(bytes);
    memcpy(bytes, deep.data, deep.len);
    memset(bytes + deep.len, ' ', 1048577 - deep.len);
    assert(!gilt_json_decode_page((gilt_utf8){bytes, 1048576}, &page).reason);
    failure = gilt_json_decode_page((gilt_utf8){bytes, 1048577}, &page);
    assert(failure.reason && !strcmp(failure.path, "$"));
    free(bytes);
    assert(!gilt_json_encode_page(&page, &output).reason);
    assert(output.len == deep.len && !memcmp(output.data, deep.data, deep.len));
    gilt_utf8_release(&output);
    gilt_json_release_page(&page);
    uint8_t *note = malloc(1048555);
    assert(note);
    memset(note, 'x', 1048555);
    gilt_json_item_page_rows row = {.field_note = {.state = GILT_VALUE, .text = {note, 1048554}}};
    page.field_rows = (gilt_json_field){.state = GILT_VALUE, .items = &row, .len = 1};
    assert(!gilt_json_encode_page(&page, &output).reason && output.len == 1048576);
    saved = output.data;
    row.field_note.text.len++;
    assert(gilt_json_encode_page(&page, &output).reason);
    assert(output.data == saved && output.len == 1048576);
    gilt_utf8_release(&output);
    free(note);
    const gilt_utf8 cases[] = {TEXT("{}"), TEXT("{\"rows\":null}"), TEXT("{\"rows\":[]}"),
                               TEXT("{\"rows\":[{\"title\":\"\"}]}")};
    for (size_t i = 0; i < sizeof cases / sizeof *cases; i++) {
        assert(!gilt_json_decode_page(cases[i], &page).reason);
        assert(!gilt_json_encode_page(&page, &output).reason);
        assert(output.len == cases[i].len && !memcmp(output.data, cases[i].data, output.len));
        gilt_utf8_release(&output);
        gilt_json_release_page(&page);
    }
    gilt_json_record_hit hit = {0};
    gilt_json_error error = gilt_json_decode_hit(
        TEXT("{\"rank\":255,\"title\":\"東\\ud83e\\udd8a\\u0000\\n\","
             "\"i\\u0064\":\"18446744073709551615\",\"active\":true}"), &hit);
    assert(!error.reason && hit.field_id.number == UINT64_MAX);
    assert(hit.field_rank.number == 255 && hit.field_active.number == 1);
    assert(hit.field_title.text.len == 9 && !memcmp(hit.field_title.text.data, "東🦊\0\n", 9));
    gilt_utf8 encoded = {0};
    assert(!gilt_json_encode_hit(&hit, &encoded).reason);
    const char expected[] = "{\"active\":true,\"id\":\"18446744073709551615\","
                            "\"rank\":255,\"title\":\"東🦊\\u0000\\n\"}";
    assert(encoded.len == sizeof(expected)-1 && !memcmp(encoded.data, expected, encoded.len));
    const struct { gilt_utf8 input; const char *path; } bad[] = {
        {TEXT("{\"id\":\"1\",\"\\u0069d\":\"secret\"}"), "$.id"},
        {TEXT("{\"id\":9007199254740993}"), "$.id"},
        {TEXT("{\"id\":\"18446744073709551616\"}"), "$.id"},
        {TEXT("{\"id\":\"01\"}"), "$.id"},
        {TEXT("{\"rank\":256}"), "$.rank"},
        {TEXT("{\"rank\":null}"), "$.rank"},
        {TEXT("{\"active\":false,\"id\":\"0\"}"), "$.title"},
        {TEXT("{\"rank\":1e0}"), "$.rank"},
        {TEXT("{\"active\":1}"), "$.active"},
        {TEXT("{\"title\":\"secret\"}"), "$.title"},
        {TEXT("{\"title\":\"\\ud800\"}"), "$.title"},
        {TEXT("{\"title\":\"\\udc00\"}"), "$.title"},
        {TEXT("{\"title\":\"\\u12"), "$.title"},
        {TEXT("{\"title\":\"\xc0\x80\"}"), "$.title"},
        {TEXT("{\"title\":\"\xed\xa0\x80\"}"), "$.title"},
        {TEXT("{\"title\":\"\xf0\x9f\"}"), "$.title"},
        {TEXT("{\"other\":\"secret\"}"), "$[@1:8]"},
        {TEXT("{\"active\":false}"), "$.id"},
    };
    const uint8_t *original = hit.storage.data;
    for (size_t i = 0; i < sizeof bad / sizeof *bad; i++) {
        error = gilt_json_decode_hit(bad[i].input, &hit);
        assert(error.reason && !strstr(error.reason, "secret") && !strcmp(error.path, bad[i].path));
        assert(hit.storage.data == original && hit.field_id.number == UINT64_MAX);
    }
    hit.field_rank.number = 256;
    const uint8_t *kept = encoded.data;
    error = gilt_json_encode_hit(&hit, &encoded);
    assert(error.reason && !strcmp(error.path, "$.rank") && encoded.data == kept);
    gilt_utf8_release(&encoded);
    gilt_json_release_hit(&hit);
    assert(!hit.storage.data && !hit.allocations && hit.field_id.state == GILT_MISSING);
    const gilt_utf8 sparse = TEXT("{\"active\":false,\"id\":\"0\",\"title\":null}");
    assert(!gilt_json_decode_hit(sparse, &hit).reason);
    assert(hit.field_rank.state == GILT_MISSING && hit.field_title.state == GILT_NULL);
    assert(!gilt_json_encode_hit(&hit, &encoded).reason);
    assert(encoded.len == sparse.len && !memcmp(encoded.data, sparse.data, sparse.len));
    gilt_utf8_release(&encoded);
    hit.field_rank.state = GILT_NULL;
    error = gilt_json_encode_hit(&hit, &encoded);
    assert(error.reason && !strcmp(error.path, "$.rank") && !encoded.data);
    hit.field_rank.state = GILT_MISSING;
    hit.field_title.state = GILT_MISSING;
    error = gilt_json_encode_hit(&hit, &encoded);
    assert(error.reason && !strcmp(error.path, "$.title") && !encoded.data);
    gilt_json_release_hit(&hit);
    assert(!hit.storage.data && !hit.allocations && hit.field_active.state == GILT_MISSING);
    return 0;
}
