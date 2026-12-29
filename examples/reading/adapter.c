#include "program.h"
#include <string.h>

int decode_limit(const uint8_t *data, size_t size, uint64_t *limit) {
    gilt_json_record_config config = {0};
    if (gilt_json_decode_config((gilt_utf8){data, size}, &config).reason) return 0;
    *limit = config.field_limit.number;
    gilt_utf8_release(&config.storage);
    return 1;
}

size_t make_report(const uint8_t *data, size_t size, uint64_t limit,
                   uint8_t *output, size_t capacity) {
    gilt_json_record_reading reading = {0};
    if (gilt_json_decode_reading((gilt_utf8){data, size}, &reading).reason) return 0;
    gilt_json_record_report report = {
        .field_label = reading.field_label,
        .field_value = reading.field_value,
        .field_accepted = {.state = GILT_VALUE},
    };
    gilt_utf8 encoded = {0};
    size_t written = 0;
    if (reading.field_label.text.len &&
        !gilt_c_v1_accepts(reading.field_value.number, limit, &report.field_accepted.number) &&
        !gilt_json_encode_report(&report, &encoded).reason && encoded.len <= capacity) {
        memcpy(output, encoded.data, encoded.len);
        written = encoded.len;
    }
    gilt_utf8_release(&encoded);
    gilt_utf8_release(&reading.storage);
    return written;
}
