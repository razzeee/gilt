#include <assert.h>

static int started, workers, cleaned[2], released[2];

int __real_pthread_create(pthread_t *,const pthread_attr_t *,void *(*)(void *),void *);
int __wrap_pthread_create(pthread_t *thread,const pthread_attr_t *attr,
                          void *(*run)(void *),void *arg) {
    if(run==perform_get) started++;
    if(run==work) workers++;
    return __real_pthread_create(thread,attr,run,arg);
}

void __real_curl_easy_cleanup(CURL *);
void __wrap_curl_easy_cleanup(CURL *curl) {
    assert(started==2);
    int i=curl==gets_by_slot[0].curl?0:1;
    assert(curl==gets_by_slot[i].curl && gets_by_slot[i].done);
    __real_curl_easy_cleanup(curl);
    cleaned[i]++;
}

void __real_free(void *);
void __wrap_free(void *ptr) {
    for(int i=0;i<2;i++) {
        if(ptr && ptr==gets_by_slot[i].request.data) {
            assert(cleaned[i]==1);
            released[i]++;
        }
    }
    __real_free(ptr);
}

__attribute__((destructor)) static void check_search_cleanup(void) {
    assert(io_transfers==2 && io_available.handles==2);
    assert(io_available.allocations==2 && io_available.bytes==1026);
    for(int i=0;i<2;i++) assert(cleaned[i]==1 && released[i]==1);
    assert(workers==arg_is(3,"success"));
    if(arg_is(3,"timeout")) {
        assert(gets_by_slot[0].code==CURLE_OPERATION_TIMEDOUT);
        assert(tasks[0].state==SUCCEEDED && tasks[0].result==GET_TIMEOUT);
    }
    if(arg_is(3,"cancel")) assert(tasks[0].state==CANCELLED && tasks[0].result==GET_CANCELLED);
    assert(tasks[1].state==SUCCEEDED);
    assert(gets_by_slot[0].cancelled==arg_is(3,"cancel"));
}
