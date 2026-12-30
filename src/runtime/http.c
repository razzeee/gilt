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
static int configure_url(CURL *curl,HttpRequest *request,const char *url,U connect_ms) {
    return curl &&
       !curl_easy_setopt(curl,CURLOPT_URL,url) &&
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
#ifndef GILT_APPLICATION_HTTP
static int configure_get(CURL *curl,HttpRequest *request,U index,U connect_ms) {
    return configure_url(curl,request,args[index],connect_ms);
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
    atomic_int cancelled,done;
    CURLcode code;
    long status;
#ifdef GILT_TASK_TRACE
    U payload,completion;
#endif
} HostGet;
static HostGet gets_by_slot[64];
enum { GET_PENDING, GET_OK, GET_READY, GET_CANCELLED, GET_LIMIT, GET_FAILED, GET_TIMEOUT };

static void get_outcome(Task *task) {
    task->state=task->result==GET_OK?SUCCEEDED:task->result==GET_TIMEOUT?EXPIRED:FAILED;
    trace_event(task->state==SUCCEEDED?"succeeded":task->state==EXPIRED?"expired":"failed",
                task_ids[task-tasks]);
}
#ifdef GILT_TASK_TRACE
static void advance_http(void) {
    char *next;
    if(*http_script<'0' || *http_script>'9') trace_error("missing HTTP script event");
    U id=strtoull(http_script,&next,10);
    size_t i=0;
    while(i<task_count && task_ids[i]!=id) i++;
    if(i==task_count || !tasks[i].host) trace_error("unknown HTTP script request");
    HostGet *get=tasks[i].host;
    if(get->done) trace_error("duplicate HTTP acknowledgement");
    if(*next=='a') {
        trace_event("ack",id);
        if(!get->completion && !get->cancelled) trace_error("premature HTTP acknowledgement");
        get->done=1;
    } else {
        if(get->completion) trace_error("duplicate HTTP completion");
        switch(*next) {
            case 's': trace_event("ready",id); get->completion=GET_OK; break;
            case 'f': trace_event("transport",id); get->completion=GET_FAILED; break;
            case 't': trace_event("timeout",id); get->completion=GET_TIMEOUT; break;
            case 'l': trace_event("limit",id); get->completion=GET_LIMIT; break;
            default: trace_error("invalid HTTP script event");
        }
        if(get->completion==GET_OK) {
            const char *payload=args[get->payload];
            size_t length=strlen(payload);
            if(length>get->request.body) trace_error("HTTP script payload exceeds body limit");
            memcpy(get->request.data,payload,length);
            get->request.result.t_count=length;
        }
    }
    http_script=next+1;
}
#endif

static int get_progress(void *user,curl_off_t total,curl_off_t now,curl_off_t up,curl_off_t sent) {
    HostGet *get=user;
    return atomic_load(&get->cancelled);
}
static void perform_get(HostGet *get) {
    struct timespec t;
    get->code=CURLE_FAILED_INIT;
    if(!clock_gettime(CLOCK_MONOTONIC,&t) && t.tv_sec>=0 &&
       (U)t.tv_sec<=(UINT64_MAX-t.tv_nsec)/1000000000) {
        U now=(U)t.tv_sec*1000000000+t.tv_nsec;
        U ms=now<get->end?(get->end-now)/1000000:0;
        if(!ms) get->code=CURLE_OPERATION_TIMEDOUT;
        else if(ms<=LONG_MAX && !curl_easy_setopt(get->curl,CURLOPT_TIMEOUT_MS,(long)ms) &&
                !atomic_load(&get->cancelled)) {
            get->code=curl_easy_perform(get->curl);
            curl_easy_getinfo(get->curl,CURLINFO_RESPONSE_CODE,&get->status);
        }
    }
}
static struct {
    pthread_mutex_t lock;
    pthread_cond_t ready,finished;
    pthread_t workers[GILT_TASK_WORKERS];
    HostGet *queue[GILT_TASK_QUEUE];
    size_t started,queued,live;
} get_pool={.lock=PTHREAD_MUTEX_INITIALIZER,.ready=PTHREAD_COND_INITIALIZER,
            .finished=PTHREAD_COND_INITIALIZER};

static HostGet *dequeue_get(size_t index) {
    HostGet *get=get_pool.queue[index];
    get_pool.queued--;
    memmove(get_pool.queue+index,get_pool.queue+index+1,(get_pool.queued-index)*sizeof get);
    return get;
}
static void withdraw_get(HostGet *get,CURLcode code) {
    for(size_t i=0;i<get_pool.queued;i++) {
        if(get_pool.queue[i]!=get) continue;
        dequeue_get(i);
        get->code=code;
        atomic_store(&get->done,1);
        break;
    }
}
static void *get_worker(void *unused) {
    pthread_mutex_lock(&get_pool.lock);
    for(;;) {
        while(!get_pool.queued && get_pool.live)
            pthread_cond_wait(&get_pool.ready,&get_pool.lock);
        if(!get_pool.live) break;
        HostGet *get=dequeue_get(0);
        pthread_mutex_unlock(&get_pool.lock);
        perform_get(get);
        pthread_mutex_lock(&get_pool.lock);
        atomic_store(&get->done,1);
        pthread_cond_signal(&get_pool.finished);
    }
    pthread_mutex_unlock(&get_pool.lock);
    return NULL;
}
static int dispatch_get(HostGet *get) {
    pthread_mutex_lock(&get_pool.lock);
    if(get_pool.queued==GILT_TASK_QUEUE) {
        pthread_mutex_unlock(&get_pool.lock);
        return GET_LIMIT;
    }
    if(get_pool.started<GILT_TASK_WORKERS && get_pool.started<=get_pool.live) {
        if(pthread_create(&get_pool.workers[get_pool.started],NULL,get_worker,NULL)) {
            pthread_mutex_unlock(&get_pool.lock);
            return GET_FAILED;
        }
        get_pool.started++;
    }
    get_pool.live++;
    get_pool.queue[get_pool.queued++]=get;
    pthread_cond_signal(&get_pool.ready);
    pthread_mutex_unlock(&get_pool.lock);
    return GET_PENDING;
}
static void request_get_stop(Task *task) {
    atomic_store(&task->host->cancelled,1);
    pthread_mutex_lock(&get_pool.lock);
    withdraw_get(task->host,CURLE_ABORTED_BY_CALLBACK);
    pthread_mutex_unlock(&get_pool.lock);
}
static void cancel_get(Task *task) {
    request_get_stop(task);
    task->result=GET_CANCELLED;
    if(task->state==RUNNING) {
        task->state=CANCELLED;
        trace_event("cancelled",task_ids[task-tasks]);
    }
}
static U completed_get_result(HostGet *get) {
#ifdef GILT_TASK_TRACE
    if(http_script) return get->completion;
#endif
    if(get->code==CURLE_OPERATION_TIMEDOUT || !remaining_ns(get->end)) return GET_TIMEOUT;
    if(get->request.result.t_size_limit) return GET_LIMIT;
    if(get->code!=CURLE_OK || get->status<200 || get->status>=300) return GET_FAILED;
    return GET_OK;
}
static void finish_get(Task *task) {
    HostGet *get=task->host;
#ifdef GILT_TASK_TRACE
    if(http_script) {
        while(!get->done) advance_http();
        release_io(get->cost);
        task->host=NULL;
        if(task->state==RUNNING) {
            check_deadline();
            task->result=get->completion;
            if(task->result==GET_OK) task->inputs->len=get->request.result.t_count;
            get_outcome(task);
        }
        return;
    }
#endif
    struct timespec end={get->end/1000000000,get->end%1000000000};
    pthread_mutex_lock(&get_pool.lock);
    while(!atomic_load(&get->done) && !atomic_load(&get->cancelled)) {
        int error=pthread_cond_clockwait(&get_pool.finished,&get_pool.lock,CLOCK_MONOTONIC,&end);
        if(error==ETIMEDOUT) {
            withdraw_get(get,CURLE_OPERATION_TIMEDOUT);
            break;
        }
        if(error) _Exit(2);
    }
    while(!atomic_load(&get->done))
        pthread_cond_wait(&get_pool.finished,&get_pool.lock);
    int last=--get_pool.live==0;
    if(last) pthread_cond_broadcast(&get_pool.ready);
    pthread_mutex_unlock(&get_pool.lock);
    if(last) {
        while(get_pool.started)
            if(pthread_join(get_pool.workers[--get_pool.started],NULL)) _Exit(2);
    }
    curl_easy_cleanup(get->curl);
    curl_global_cleanup();
    release_io(get->cost);
    task->host=NULL;
    if(task->state!=RUNNING) return;
    check_deadline();
    task->result=completed_get_result(get);
    if(task->result==GET_OK) task->inputs->len=get->request.result.t_count;
    get_outcome(task);
}
static int get_ready(Task *task) {
    if(!task->host) return 1;
#ifdef GILT_TASK_TRACE
    if(http_script) return task->host->completion!=0;
#endif
    return atomic_load(&task->host->done);
}
static void drain_get(Task *task) {
    if(task->host) finish_get(task);
    check_deadline();
    if(task->state==EXPIRED) fail("HTTP request timed out");
    if(task->state==FAILED)
        fail(task->result==GET_LIMIT?"HTTP request limit exceeded":"HTTP request failed");
}
static void check_get_failures(void) {
    for(size_t i=task_scope->base;i<task_count;i++) {
        Task *task=&tasks[i];
        if(!task->unjoined_get) continue;
        if(task->state==FAILED || task->state==EXPIRED ||
           (task->state==RUNNING && get_ready(task) && completed_get_result(task->host)!=GET_OK))
            drain_get(task);
    }
}
static U poll_get(size_t slot) {
    check_deadline();
    Task *task=&tasks[slot];
    if(task->result) return task->result;
#ifdef GILT_TASK_TRACE
    if(http_script) {
        if(!task->host->completion) advance_http();
        return task->host->completion?GET_READY:GET_PENDING;
    }
#endif
    if(!remaining_ns(task->host->end)) {
        pthread_mutex_lock(&get_pool.lock);
        withdraw_get(task->host,CURLE_OPERATION_TIMEDOUT);
        pthread_mutex_unlock(&get_pool.lock);
    }
    return get_ready(task)?GET_READY:GET_PENDING;
}
static U join_get(size_t slot,uint8_t **data,U *len,U *cap) {
    check_deadline();
    Task *task=&tasks[slot];
    if(task->host) finish_get(task);
    check_deadline();
    task->unjoined_get=0;
    if(task->result==GET_OK) take_buffer(task,data,len,cap);
    else release_input(task);
    return task->result;
}
static void start_get(TaskInput *input,U index,U body,U headers,U connect_ms,U end) {
    check_deadline();
    if(task_scope->timed && task_scope->deadline<end) end=task_scope->deadline;
    U ms=remaining_ns(end)/1000000;
    Task candidate={.inputs=input,.count=1,.state=FAILED,.result=GET_LIMIT,.unjoined_get=1};
    const char *error=admission_error(&candidate,0);
    HostGet *get=&gets_by_slot[task_count];
    register_task(candidate);
    Task *task=&tasks[task_count-1];
    IoCost cost={1,1,0};
    if(error || body>input->cap || connect_ms>LONG_MAX || ms>LONG_MAX ||
       __builtin_add_overflow(body,headers,&cost.bytes)) goto rejected;
    if(!ms || !connect_ms) {
        task->state=EXPIRED;
        task->result=GET_TIMEOUT;
        goto rejected;
    }
#ifdef GILT_TASK_TRACE
    if(http_script && index<nargs) {
        if(!reserve_io(cost)) goto rejected;
        *get=(HostGet){.request={.data=input->data,.body=body},.cost=cost,.end=end,.payload=index};
        task->host=get;
        task->result=GET_PENDING;
        task->state=RUNNING;
        trace_event("run",task_ids[task_count-1]);
        return;
    }
#endif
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
           (task->result=dispatch_get(get))==GET_PENDING) {
            task->host=get;
            task->state=RUNNING;
            return;
        }
        if(get->curl) curl_easy_cleanup(get->curl);
        curl_global_cleanup();
    }
#endif
    release_io(cost);
rejected:
    get_outcome(task);
    release_input(task);
}
#endif
#endif
