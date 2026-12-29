#include "program.h"
#include <assert.h>
#include <string.h>

#define TEXT(s) ((gilt_utf8){(const uint8_t *)(s), sizeof(s)-1})

int main(void) {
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
    gilt_utf8_release(&hit.storage);
    const gilt_utf8 sparse = TEXT("{\"active\":false,\"id\":\"0\",\"title\":null}");
    hit = (gilt_json_record_hit){0};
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
    gilt_utf8_release(&hit.storage);
    return 0;
}
