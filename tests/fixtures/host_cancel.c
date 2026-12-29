#define _GNU_SOURCE
#include <assert.h>
#include <curl/curl.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <unistd.h>

static atomic_int committed, acknowledge;
static atomic_int *cancel_requested;
static int releases, cleanups;
static void *storage;
static CURL *held;

static CURLcode delayed_get(CURL *curl) {
    CURLcode result=curl_easy_perform(curl);
    assert(result==CURLE_OK);
    atomic_store(&committed,1);
    if(cancel_requested) {
        while(!atomic_load(cancel_requested)) usleep(1000);
    } else {
        while(!atomic_load(&acknowledge)) usleep(1000);
    }
    assert(*(unsigned char *)storage=='X');
    atomic_store(&acknowledge,1);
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
    if(curl==held) {
        assert(atomic_load(&acknowledge));
        cleanups++;
    }
    curl_easy_cleanup(curl);
}
#define curl_easy_perform delayed_get
#define curl_easy_cleanup checked_cleanup
#define free checked_free
