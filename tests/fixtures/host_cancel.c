#define _GNU_SOURCE
#include <assert.h>
#include <curl/curl.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <unistd.h>

static atomic_int committed, acknowledge;
static int releases, cleanups;
static void *storage;

static CURLcode delayed_get(CURL *curl) {
    CURLcode result=curl_easy_perform(curl);
    assert(result==CURLE_OK);
    atomic_store(&committed,1);
    while(!atomic_load(&acknowledge)) usleep(1000);
    assert(*(unsigned char *)storage=='X');
    return result;
}
static void checked_free(void *ptr) {
    if(ptr && ptr==storage) {
        assert(cleanups==1);
        releases++;
    }
    free(ptr);
}
static void checked_cleanup(CURL *curl) {
    assert(atomic_load(&acknowledge));
    curl_easy_cleanup(curl);
    cleanups++;
}
#define curl_easy_perform delayed_get
#define curl_easy_cleanup checked_cleanup
#define free checked_free
