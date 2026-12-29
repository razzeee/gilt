#include <pthread.h>
#include <stdlib.h>
#include <time.h>

static pthread_barrier_t gate;
static int started;

int __real_pthread_create(pthread_t *,const pthread_attr_t *,void *(*)(void *),void *);
int __wrap_pthread_create(pthread_t *thread,const pthread_attr_t *attr,
                          void *(*run)(void *),void *arg) {
    if(started || pthread_barrier_init(&gate,NULL,2)) abort();
    started=1;
    return __real_pthread_create(thread,attr,run,arg);
}

int __wrap_clock_gettime(clockid_t id,struct timespec *out) {
    static _Thread_local int entered;
    if(id!=CLOCK_MONOTONIC) abort();
    *out=(struct timespec){0,entered?10:0};
    if(started && !entered) {
        entered=1;
        pthread_barrier_wait(&gate);
    }
    return 0;
}
