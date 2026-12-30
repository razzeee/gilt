#include <stdint.h>
#include <stdio.h>
typedef uint32_t GiltStatus;
enum {
    GILT_OK, GILT_INVALID, GILT_UNSUPPORTED, GILT_LIMIT, GILT_SHORT,
    GILT_CLOSED, GILT_HOST
};
typedef struct {
    GiltStatus status;
    uint64_t count,value;
} GiltResult;
GiltStatus gilt_open(void *,uint64_t);
GiltResult gilt_step(void *,uint32_t,const uint8_t *,uint64_t,uint8_t *,uint64_t);
void gilt_close(void *);
