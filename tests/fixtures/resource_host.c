#define _GNU_SOURCE
#include <assert.h>
#include <curl/curl.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <unistd.h>

static int step,fail_at,global,options,probe;
static int file=-1,stage=-1;
static void *allocation;
static CURL *easy;
static int initial_fds;
enum Failure { NONE, FILE_CLOSE, STAGE_SYNC, STAGE_CLOSE, PUBLISH, DIR_SYNC, DIR_CLOSE };
static enum Failure failure;

static int fail_operation(enum Failure operation) {
    if(failure!=operation) return 0;
    failure=NONE;
    errno=EIO;
    return 1;
}

static int descriptors(void) {
    DIR *dir=opendir("/proc/self/fd");
    assert(dir);
    int count=0;
    while(readdir(dir)) count++;
    assert(!closedir(dir));
    return count;
}

static int fault(void) {
    if(++step!=fail_at) return 0;
    errno=EIO;
    return 1;
}
static void *host_malloc(size_t size) {
    assert(!allocation);
    if(fault()) return NULL;
    return allocation=malloc(size);
}
static void host_free(void *ptr) {
    assert(allocation && ptr==allocation);
    allocation=NULL;
    free(ptr);
}
static void nested_read(void);
static int host_open(const char *path,int flags) {
    assert(file==-1);
    if(fault()) return -1;
    file=open(path,flags);
    assert(file>=0);
    if(probe) nested_read();
    return file;
}
static int host_mkstemp(char *path) {
    assert(file>=0 && stage==-1);
    if(fault()) return -1;
    stage=mkstemp(path);
    assert(stage>=0);
    return stage;
}
static int host_close(int fd) {
    assert(fd>=0);
    enum Failure operation=fd==stage?STAGE_CLOSE:allocation?DIR_CLOSE:FILE_CLOSE;
    if(fd==stage) stage=-1;
    else {
        assert(fd==file);
        file=-1;
    }
    assert(!close(fd));
    return fail_operation(operation)?-1:0;
}
static int host_fsync(int fd) {
    assert(fd==stage || fd==file);
    return fail_operation(fd==stage?STAGE_SYNC:DIR_SYNC)?-1:fsync(fd);
}
static int host_rename(const char *src,const char *dst) {
    return fail_operation(PUBLISH)?-1:rename(src,dst);
}
static int host_fstat(int fd,struct stat *st) {
    return fault()?-1:fstat(fd,st);
}
static ssize_t host_read(int fd,void *data,size_t size) {
    return fault()?-1:read(fd,data,size>2?2:size);
}
static ssize_t host_write(int fd,const void *data,size_t size) {
    return fault()?-1:write(fd,data,size>2?2:size);
}
static CURLcode host_init(long flags) {
    assert(!global);
    if(fault()) return CURLE_FAILED_INIT;
    CURLcode code=curl_global_init(flags);
    global=code==CURLE_OK;
    return code;
}
static CURL *host_easy(void) {
    assert(global && !easy);
    if(fault()) return NULL;
    return easy=curl_easy_init();
}
static void host_cleanup(CURL *handle) {
    assert(easy && handle==easy);
    curl_easy_cleanup(handle);
    easy=NULL;
}
static void host_global_cleanup(void) {
    assert(global && !easy);
    curl_global_cleanup();
    global=0;
}
static CURLcode host_perform(CURL *handle) {
    assert(handle && handle==easy);
    options=step;
    if(fault()) return CURLE_OUT_OF_MEMORY;
    return curl_easy_perform(handle);
}

#define malloc host_malloc
#define free host_free
#define open host_open
#define mkstemp host_mkstemp
#define close host_close
#define fsync host_fsync
#define rename host_rename
#define fstat host_fstat
#define read host_read
#define write host_write
#define curl_global_init host_init
#define curl_easy_init host_easy
#undef curl_easy_setopt
#define curl_easy_setopt(...) (fault()?CURLE_OUT_OF_MEMORY:curl_easy_setopt(__VA_ARGS__))
#define curl_easy_perform host_perform
#define curl_easy_cleanup host_cleanup
#define curl_global_cleanup host_global_cleanup
