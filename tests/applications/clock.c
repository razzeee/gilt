#include <time.h>
#include <unistd.h>

int __real_clock_gettime(clockid_t, struct timespec *);

int __wrap_clock_gettime(clockid_t id, struct timespec *time) {
    int result = __real_clock_gettime(id, time);
    if (!result && id == CLOCK_MONOTONIC && !access("advance", F_OK))
        time->tv_sec += 5;
    return result;
}
