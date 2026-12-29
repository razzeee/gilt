#include <curl/curl.h>
#include <limits.h>

typedef struct {
    U t_ok,t_status,t_count,t_size_limit,t_timeout,t_host_error,t_invalid_data,t_missing;
    U t_transport_error,t_status_error;
} HttpResult;
typedef struct {
    HttpResult result;
    uint8_t *data;
    U body,headers;
} HttpRequest;

static size_t http_header(char *ptr,size_t size,size_t n,void *user) {
    HttpRequest *request=user;
    size_t bytes=size*n;
    if(bytes>request->headers) {
        request->result.t_size_limit=1;
        return 0;
    }
    request->headers-=bytes;
    return bytes;
}
static size_t http_body(char *ptr,size_t size,size_t n,void *user) {
    HttpRequest *request=user;
    size_t bytes=size*n;
    if(bytes>request->body) {
        request->result.t_size_limit=1;
        bytes=request->body;
    }
    memcpy(request->data+request->result.t_count,ptr,bytes);
    request->result.t_count+=bytes;
    request->body-=bytes;
    return bytes;
}
static int http_destination_allowed(const char *url) {
    const char https[]="https://";
    if(!strncmp(url,https,sizeof https-1)) {
        const char *authority=url+sizeof https-1;
        size_t length=strcspn(authority,"/?#");
        return length && !memchr(authority,'@',length);
    }
    const char prefix[]="http://127.0.0.1:";
    if(strncmp(url,prefix,sizeof prefix-1)) return 0;
    const char *p=url+sizeof prefix-1;
    size_t digits=strspn(p,"0123456789");
    if(!digits || digits>5 || p[digits]!='/') return 0;
    int port=atoi(p);
    return port>0 && port<=65535;
}
static int configure_get(CURL *curl,HttpRequest *request,U index,U connect_ms) {
    return curl &&
       !curl_easy_setopt(curl,CURLOPT_URL,args[index]) &&
       !curl_easy_setopt(curl,CURLOPT_PROXY,"") &&
       !curl_easy_setopt(curl,CURLOPT_FOLLOWLOCATION,0L) &&
       !curl_easy_setopt(curl,CURLOPT_SSL_VERIFYPEER,1L) &&
       !curl_easy_setopt(curl,CURLOPT_SSL_VERIFYHOST,2L) &&
       !curl_easy_setopt(curl,CURLOPT_HTTP_VERSION,(long)CURL_HTTP_VERSION_1_1) &&
       !curl_easy_setopt(curl,CURLOPT_ACCEPT_ENCODING,"gzip") &&
       !curl_easy_setopt(curl,CURLOPT_CONNECTTIMEOUT_MS,(long)connect_ms) &&
       !curl_easy_setopt(curl,CURLOPT_HEADERFUNCTION,http_header) &&
       !curl_easy_setopt(curl,CURLOPT_HEADERDATA,request) &&
       !curl_easy_setopt(curl,CURLOPT_WRITEFUNCTION,http_body) &&
       !curl_easy_setopt(curl,CURLOPT_WRITEDATA,request);
}
static HttpResult http_get(U index,uint8_t *data,U capacity,U body,U headers,U connect_ms,U end) {
    if(index>=nargs) return (HttpResult){.t_missing=1};
    if(!http_destination_allowed(args[index])) return (HttpResult){.t_invalid_data=1};
    if(body>capacity || connect_ms>LONG_MAX) return (HttpResult){.t_size_limit=1};
    if(!connect_ms || !remaining_ns(end)) return (HttpResult){.t_timeout=1};
    IoCost cost={1,1,0};
    if(__builtin_add_overflow(body,headers,&cost.bytes) || !reserve_io(cost))
        return (HttpResult){.t_size_limit=1};
    HttpRequest request={.data=data,.body=body,.headers=headers};
    if(curl_global_init(CURL_GLOBAL_DEFAULT)) {
        release_io(cost);
        return (HttpResult){.t_host_error=1};
    }
    CURL *curl=curl_easy_init();
    HttpResult *r=&request.result;
    if(!configure_get(curl,&request,index,connect_ms)) {
        r->t_host_error=1;
    } else {
        U ms=remaining_ns(end)/1000000;
        if(!ms) r->t_timeout=1;
        else if(ms>LONG_MAX || curl_easy_setopt(curl,CURLOPT_TIMEOUT_MS,(long)ms)) r->t_host_error=1;
        else {
            CURLcode code=curl_easy_perform(curl);
            long status=0;
            curl_easy_getinfo(curl,CURLINFO_RESPONSE_CODE,&status);
            r->t_status=status;
            if(code==CURLE_OPERATION_TIMEDOUT) r->t_timeout=1;
            else if(code==CURLE_OUT_OF_MEMORY || code==CURLE_FAILED_INIT) r->t_host_error=1;
            else if(code==CURLE_BAD_CONTENT_ENCODING || code==CURLE_WEIRD_SERVER_REPLY ||
                    code==CURLE_UNSUPPORTED_PROTOCOL || code==CURLE_URL_MALFORMAT) r->t_invalid_data=1;
            else if(code!=CURLE_OK) r->t_transport_error=!r->t_size_limit;
            else if(status<200 || status>=300) r->t_status_error=1;
            else r->t_ok=1;
        }
    }
    if(curl) curl_easy_cleanup(curl);
    curl_global_cleanup();
    release_io(cost);
    if(!remaining_ns(end)) return (HttpResult){.t_timeout=1,.t_count=r->t_count,.t_status=r->t_status};
    return *r;
}

#ifdef GILT_TASKS
#include <pthread.h>
#include <stdatomic.h>
typedef struct HostGet {
    HttpRequest request;
    CURL *curl;
    IoCost cost;
    U end;
    pthread_t thread;
    atomic_int cancelled,done;
    CURLcode code;
} HostGet;
static HostGet gets_by_slot[64];
enum { GET_PENDING, GET_OK, GET_READY, GET_CANCELLED, GET_LIMIT, GET_FAILED, GET_TIMEOUT };

static int get_progress(void *user,curl_off_t total,curl_off_t now,curl_off_t up,curl_off_t sent) {
    HostGet *get=user;
    return atomic_load(&get->cancelled);
}
static void *perform_get(void *user) {
    HostGet *get=user;
    struct timespec t;
    get->code=CURLE_FAILED_INIT;
    if(!clock_gettime(CLOCK_MONOTONIC,&t) && t.tv_sec>=0 &&
       (U)t.tv_sec<=(UINT64_MAX-t.tv_nsec)/1000000000) {
        U now=(U)t.tv_sec*1000000000+t.tv_nsec;
        U ms=now<get->end?(get->end-now)/1000000:0;
        if(!ms) get->code=CURLE_OPERATION_TIMEDOUT;
        else if(ms<=LONG_MAX && !curl_easy_setopt(get->curl,CURLOPT_TIMEOUT_MS,(long)ms) &&
                !atomic_load(&get->cancelled)) get->code=curl_easy_perform(get->curl);
    }
    atomic_store(&get->done,1);
    return NULL;
}
static void cancel_get(Task *task) {
    atomic_store(&task->host->cancelled,1);
    task->result=GET_CANCELLED;
    if(task->state==RUNNING) task->state=CANCELLED;
}
static void finish_get(Task *task) {
    HostGet *get=task->host;
    if(pthread_join(get->thread,NULL)) _Exit(2);
    long status=0;
    curl_easy_getinfo(get->curl,CURLINFO_RESPONSE_CODE,&status);
    curl_easy_cleanup(get->curl);
    curl_global_cleanup();
    release_io(get->cost);
    task->host=NULL;
    if(task->state!=RUNNING) return;
    check_deadline();
    if(get->code==CURLE_OPERATION_TIMEDOUT || !remaining_ns(get->end))
        task->result=GET_TIMEOUT;
    else if(get->request.result.t_size_limit) task->result=GET_LIMIT;
    else if(get->code!=CURLE_OK || status<200 || status>=300) task->result=GET_FAILED;
    else {
        task->inputs->len=get->request.result.t_count;
        task->result=GET_OK;
    }
    task->state=SUCCEEDED;
}
static U poll_get(size_t slot) {
    check_deadline();
    Task *task=&tasks[slot];
    if(task->result) return task->result;
    return atomic_load(&task->host->done)?GET_READY:GET_PENDING;
}
static U join_get(size_t slot,uint8_t **data,U *len,U *cap) {
    check_deadline();
    Task *task=&tasks[slot];
    if(task->host) finish_get(task);
    check_deadline();
    if(task->result==GET_OK) take_buffer(task,data,len,cap);
    else release_input(task);
    return task->result;
}
static void start_get(TaskInput *input,U index,U body,U headers,U connect_ms,U end) {
    check_deadline();
    if(task_scope->timed && task_scope->deadline<end) end=task_scope->deadline;
    U ms=remaining_ns(end)/1000000;
    Task candidate={.inputs=input,.count=1,.state=SUCCEEDED,.result=GET_LIMIT};
    const char *error=admission_error(&candidate,0);
    HostGet *get=&gets_by_slot[task_count];
    register_task(candidate);
    Task *task=&tasks[task_count-1];
    IoCost cost={1,1,0};
    if(error || body>input->cap || connect_ms>LONG_MAX || ms>LONG_MAX ||
       __builtin_add_overflow(body,headers,&cost.bytes)) goto rejected;
    if(!ms || !connect_ms) {
        task->result=GET_TIMEOUT;
        goto rejected;
    }
    if(index>=nargs || !http_destination_allowed(args[index])) {
        task->result=GET_FAILED;
        goto rejected;
    }
    if(!reserve_io(cost)) goto rejected;
    task->result=GET_FAILED;
#ifdef CURL_VERSION_THREADSAFE
    int required=CURL_VERSION_ASYNCHDNS|CURL_VERSION_THREADSAFE;
    if((curl_version_info(CURLVERSION_NOW)->features&required)!=required) {
        release_io(cost);
        goto rejected;
    }
    if(!curl_global_init(CURL_GLOBAL_DEFAULT)) {
        *get=(HostGet){.request={.data=input->data,.body=body,.headers=headers},
                       .cost=cost,.end=end,.curl=curl_easy_init()};
        if(configure_get(get->curl,&get->request,index,connect_ms) &&
           !curl_easy_setopt(get->curl,CURLOPT_NOSIGNAL,1L) &&
           !curl_easy_setopt(get->curl,CURLOPT_NOPROGRESS,0L) &&
           !curl_easy_setopt(get->curl,CURLOPT_XFERINFOFUNCTION,get_progress) &&
           !curl_easy_setopt(get->curl,CURLOPT_XFERINFODATA,get) &&
           !pthread_create(&get->thread,NULL,perform_get,get)) {
            task->host=get;
            task->state=RUNNING;
            task->result=GET_PENDING;
            return;
        }
        if(get->curl) curl_easy_cleanup(get->curl);
        curl_global_cleanup();
    }
#endif
    release_io(cost);
rejected:
    release_input(task);
}
#endif
