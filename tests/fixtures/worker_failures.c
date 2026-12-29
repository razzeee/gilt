#include <pthread.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>

static pthread_barrier_t gate;
static atomic_uint writers;
static unsigned released[256];

static void setup(void) {
    if(pthread_barrier_init(&gate,NULL,2)) abort();
}

int __wrap_fprintf(FILE *sink,const char *format,...) {
    va_list args;
    va_start(args,format);
    if(sink==stdout) {
        static pthread_once_t once=PTHREAD_ONCE_INIT;
        pthread_once(&once,setup);
        unsigned long long value=va_arg(args,unsigned long long);
        va_end(args);
        unsigned bit=value==51?1:value==74?2:0;
        if(!bit || (atomic_fetch_or(&writers,bit)&bit)) abort();
        pthread_barrier_wait(&gate);
#ifdef GILT_TEST_INDEX_FAILURE
        return 2;
#else
        return -1;
#endif
    }
    if(writers!=3 || released[17]!=1 || released[93]!=1 ||
       released[51]!=1 || released[74]!=1) abort();
    int result=vfprintf(sink,format,args);
    va_end(args);
    return result;
}

void __real_free(void *);
void __wrap_free(void *p) {
    if(p) {
        if(writers!=3 || released[*(unsigned char *)p]++) abort();
    }
    __real_free(p);
}
