typedef struct {
    char path[256];
    const char *reason;
} gilt_json_error;

typedef enum { GILT_MISSING, GILT_NULL, GILT_VALUE } gilt_json_state;
typedef struct {
    gilt_json_state state;
    uint64_t number;
    gilt_utf8 text;
} gilt_json_field;
