#ifndef GILT_APPLICATION_SCOPE
#define _GNU_SOURCE
#include <stdint.h>
#include <inttypes.h>
#include <stdio.h>
#include <stdarg.h>
#include <stdlib.h>
#include <string.h>
#include <errno.h>
#if defined(GILT_STREAM_STDOUT) || defined(GILT_STREAM_STDERR)
#define GILT_STREAM_OUTPUT
#include <signal.h>
#endif
#if defined(GILT_STREAM_FILE_CREATE) || defined(GILT_STREAM_FILE_REPLACE)
#define GILT_FILE_OUTPUT
#endif
#if defined(GILT_STDOUT) || defined(GILT_LIST_STDIN) || defined(GILT_STREAM_STDIN) || defined(GILT_STREAM_OUTPUT) || defined(GILT_STREAM_FILE_READ) || defined(GILT_FILE_OUTPUT)
#include <fcntl.h>
#include <unistd.h>
#endif
typedef uint64_t U;
#if defined(GILT_STREAM_STDIN) || defined(GILT_STREAM_OUTPUT) || defined(GILT_STREAM_FILE_READ) || defined(GILT_FILE_OUTPUT)
typedef struct {
    U t_count,t_offset;
#ifdef GILT_STREAM_STORE
    U t_invalid_state;
#endif
#ifdef GILT_STREAM_UTF8
    U t_scalars,t_invalid_data,t_truncated;
#endif
    U t_open,t_missing,t_read,t_write,t_flush,t_close,t_closed,t_stdin,t_stdout,t_stderr;
    U t_commit,t_exists,t_uncertain,t_published;
    U t_ok,t_eof,t_interrupted,t_permission_denied,t_timeout,t_host_error,t_size_limit,t_zero_progress;
} Transfer;
static Transfer stream_failure(Transfer result) {
    switch(errno) {
        case EINTR: result.t_interrupted=1; break;
        case EACCES: case EPERM: result.t_permission_denied=1; break;
        case ETIMEDOUT: result.t_timeout=1; break;
        default: result.t_host_error=1;
    }
    return result;
}
static Transfer transfer_bytes(Transfer result,int fd,uint8_t *data,U size) {
    while(result.t_count<size) {
        uint8_t *next=data+result.t_offset;
        U remaining=size-result.t_count;
        ssize_t n=result.t_read?read(fd,next,remaining):write(fd,next,remaining);
        if(n<0) return stream_failure(result);
        if(!n) {
            result.t_eof=result.t_read;
            result.t_zero_progress=result.t_write;
            return result;
        }
        result.t_count+=n;
        result.t_offset+=n;
    }
    result.t_ok=1;
    return result;
}
#endif
#if defined(GILT_STREAM_STDIN) || defined(GILT_STREAM_OUTPUT)
static int stream_fds[3]={-1,-1,-1};
static int release_streams(void) {
    int failed=0;
    for(int i=0;i<3;i++) {
        int fd=stream_fds[i];
        stream_fds[i]=-1;
        if(fd>=0 && close(fd)) failed=1;
    }
    return failed;
}
static Transfer stream_result(FILE *stream) {
    return (Transfer){.t_stdin=stream==stdin,.t_stdout=stream==stdout,.t_stderr=stream==stderr,
                      .t_closed=stream_fds[fileno(stream)]<0};
}
static Transfer stream_flush(FILE *stream) {
    Transfer result=stream_result(stream);
    result.t_flush=1;
    if(result.t_closed) return result;
    if(fflush(stream)) return stream_failure(result);
    result.t_ok=1;
    return result;
}
static Transfer stream_close(FILE *stream) {
    Transfer result=stream_result(stream);
    result.t_close=1;
    if(result.t_closed) return result;
    int index=fileno(stream), fd=stream_fds[index];
    stream_fds[index]=-1;
    if(!result.t_stdin && fflush(stream)) {
        result.t_close=0;
        result.t_flush=1;
        result=stream_failure(result);
        close(fd);
        return result;
    }
    if(close(fd)) return stream_failure(result);
    result.t_ok=1;
    return result;
}
static Transfer stream_transfer(FILE *stream,uint8_t *data,U capacity,U start,U size) {
    Transfer result=stream_result(stream);
    result.t_offset=start;
    result.t_read=result.t_stdin;
    result.t_write=!result.t_read;
    if(result.t_closed) return result;
    if(start>capacity || size>capacity-start) {
        result.t_size_limit=1;
        return result;
    }
    if(size && result.t_write && fflush(stream)) {
        result.t_write=0;
        result.t_flush=1;
        return stream_failure(result);
    }
    return transfer_bytes(result,stream_fds[fileno(stream)],data,size);
}
#ifdef GILT_STREAM_UTF8
static Transfer stream_read_utf8(U *points,U capacity,U limit) {
    static U offset,start,scalar,remaining,invalid,truncated;
    static uint8_t low,high;
    Transfer result=stream_result(stdin);
    result.t_read=1;
    result.t_offset=offset;
    if(result.t_closed) return result;
    if(invalid) goto malformed;
    if(limit>capacity || limit>UINT64_MAX-offset) {
        result.t_size_limit=1;
        return result;
    }
    if(!limit) {
        result.t_ok=1;
        return result;
    }
    uint8_t bytes[4096];
    ssize_t n=read(stream_fds[STDIN_FILENO],bytes,limit<sizeof bytes?limit:sizeof bytes);
    if(n<0) return stream_failure(result);
    if(!n) {
        if(remaining) {
            truncated=1;
            goto malformed;
        }
        result.t_eof=1;
        return result;
    }
    result.t_count=n;
    for(ssize_t i=0;i<n;i++) {
        uint8_t b=bytes[i];
        if(remaining) {
            if(b<low || b>high) goto malformed;
            low=0x80;
            high=0xbf;
            scalar=(scalar<<6)|(b&63);
            remaining--;
        } else if(b<0x80) {
            scalar=b;
        } else {
            start=offset+i;
            if(b<0xc2 || b>0xf4) goto malformed;
            low=b==0xe0?0xa0:b==0xf0?0x90:0x80;
            high=b==0xed?0x9f:b==0xf4?0x8f:0xbf;
            remaining=b<0xe0?1:b<0xf0?2:3;
            scalar=b&(63>>remaining);
        }
        if(!remaining) points[result.t_scalars++]=scalar;
    }
    offset+=n;
    result.t_offset=offset;
    result.t_ok=1;
    return result;
malformed:
    invalid=1;
    result.t_invalid_data=1;
    result.t_truncated=truncated;
    result.t_offset=start;
    return result;
}
#endif
#endif
static char **args;
static U nargs;
#if defined(GILT_STREAM_FILE_READ) || defined(GILT_FILE_OUTPUT) || defined(GILT_STREAM_HTTP) || defined(GILT_STREAM_STORE) || defined(GILT_STREAM_TCP) || defined(GILT_STREAM_NATIVE)
#ifndef GILT_IO_HANDLES
#define GILT_IO_HANDLES 2
#endif
#ifndef GILT_IO_ALLOCATIONS
#define GILT_IO_ALLOCATIONS 1
#endif
#ifndef GILT_IO_PENDING_BYTES
#define GILT_IO_PENDING_BYTES UINT64_MAX
#endif
#ifndef GILT_IO_TRANSFERS
#define GILT_IO_TRANSFERS 1
#endif
typedef struct {
    U handles,allocations,bytes;
} IoCost;
static IoCost io_available={GILT_IO_HANDLES,GILT_IO_ALLOCATIONS,GILT_IO_PENDING_BYTES};
static U io_transfers=GILT_IO_TRANSFERS;
static int reserve_resources(IoCost cost) {
    if(cost.handles>io_available.handles ||
       cost.allocations>io_available.allocations || cost.bytes>io_available.bytes) return 0;
    io_available.handles-=cost.handles;
    io_available.allocations-=cost.allocations;
    io_available.bytes-=cost.bytes;
    return 1;
}
static void release_resources(IoCost cost) {
    io_available.bytes+=cost.bytes;
    io_available.allocations+=cost.allocations;
    io_available.handles+=cost.handles;
}
static int reserve_io(IoCost cost) {
    if(!io_transfers || !reserve_resources(cost)) return 0;
    io_transfers--;
    return 1;
}
static void release_io(IoCost cost) {
    release_resources(cost);
    io_transfers++;
}
#endif
#ifdef GILT_FILE_OUTPUT
static Transfer file_failure(Transfer result) {
    if(errno==ENOENT || errno==ENOTDIR) result.t_missing=1;
    else if(errno==EEXIST) result.t_exists=1;
    else return stream_failure(result);
    return result;
}
static Transfer publish_file(const char *path,char *stage,int dir,uint8_t *data,U size,int replace) {
    int fd=mkstemp(stage);
    if(fd<0) return file_failure((Transfer){.t_open=1});
    Transfer result=transfer_bytes((Transfer){.t_write=1},fd,data,size);
    if(result.t_ok && fsync(fd))
        result=stream_failure((Transfer){.t_flush=1,.t_count=size,.t_offset=size});
    if(close(fd) && result.t_ok)
        result=stream_failure((Transfer){.t_close=1,.t_count=size,.t_offset=size});
    if(!result.t_ok) {
        unlink(stage);
        return result;
    }
    Transfer commit={.t_commit=1,.t_count=size,.t_offset=size};
    if(replace?rename(stage,path):link(stage,path)) {
        commit.t_uncertain=replace && errno==EIO;
        result=file_failure(commit);
        unlink(stage);
        return result;
    }
    commit.t_published=1;
    if((!replace && unlink(stage)) || fsync(dir)) {
        commit.t_uncertain=1;
        return stream_failure(commit);
    }
    result.t_published=1;
    return result;
}
static Transfer file_output(U index,uint8_t *data,U capacity,U size,int replace) {
    if(size>capacity) return (Transfer){.t_write=1,.t_size_limit=1};
    if(index>=nargs || !*args[index]) return (Transfer){.t_open=1,.t_missing=1};
    const char *path=args[index], *slash=strrchr(path,'/');
    size_t prefix=slash?(size_t)(slash-path)+1:0;
    IoCost cost={2,1,size};
    if(!reserve_io(cost)) return (Transfer){.t_write=1,.t_size_limit=1};
    char *stage=malloc(prefix+sizeof ".gilt-XXXXXX");
    if(!stage) {
        release_io(cost);
        return (Transfer){.t_open=1,.t_host_error=1};
    }
    memcpy(stage,path,prefix);
    stage[prefix]=0;
    int dir=open(prefix?stage:".",O_RDONLY|O_DIRECTORY|O_CLOEXEC);
    Transfer result;
    if(dir<0) result=file_failure((Transfer){.t_open=1});
    else {
        strcpy(stage+prefix,path[prefix]=='.'?"gilt-XXXXXX":".gilt-XXXXXX");
        result=publish_file(path,stage,dir,data,size,replace);
        if(close(dir) && result.t_ok)
            result=stream_failure((Transfer){.t_close=1,.t_uncertain=1,.t_published=1,.t_count=size,.t_offset=size});
    }
    free(stage);
    release_io(cost);
    return result;
}
#endif
#ifdef GILT_STREAM_FILE_READ
#include <sys/stat.h>
static Transfer read_regular_file(U index,uint8_t *data,U start,U limit,int whole) {
    int fd=open(args[index],O_RDONLY|O_CLOEXEC|O_NONBLOCK|O_NOCTTY);
    if(fd<0) {
        if(errno==ENOENT || errno==ENOTDIR) return (Transfer){.t_open=1,.t_missing=1};
        return stream_failure((Transfer){.t_open=1});
    }
    struct stat st;
    Transfer result={.t_read=1};
    if(fstat(fd,&st)) result=stream_failure(result);
    else if(!S_ISREG(st.st_mode)) result.t_host_error=1;
    else if(start && lseek(fd,(off_t)start,SEEK_SET)<0) result=stream_failure(result);
    else {
        result=transfer_bytes(result,fd,data,limit);
        if(result.t_eof) {
            result.t_eof=0;
            result.t_ok=1;
        } else if(whole && result.t_ok) {
            uint8_t extra;
            ssize_t n=read(fd,&extra,1);
            if(n!=0) {
                result.t_ok=0;
                if(n<0) result=stream_failure(result);
                else result.t_size_limit=1;
            }
        }
    }
    result.t_offset+=start;
    if(close(fd) && result.t_ok)
        return stream_failure((Transfer){.t_close=1,.t_count=result.t_count,.t_offset=result.t_offset});
    return result;
}
static Transfer file_input(U index,uint8_t *data,U capacity,U start,U limit,int whole) {
    if(limit>capacity || start>INT64_MAX || (U)(off_t)start!=start || (off_t)start<0)
        return (Transfer){.t_read=1,.t_size_limit=1};
    if(index>=nargs) return (Transfer){.t_open=1,.t_missing=1};
    IoCost cost={1,0,limit};
    if(!reserve_io(cost)) return (Transfer){.t_read=1,.t_size_limit=1};
    Transfer result=read_regular_file(index,data,start,limit,whole);
    release_io(cost);
    return result;
}
static Transfer file_read(U index,uint8_t *data,U capacity,U limit) {
    return file_input(index,data,capacity,0,limit,1);
}
#endif
typedef struct RangeInputs {
    const struct RangeInputs *parent;
    U local[2], *positions;
    size_t count, capacity;
} RangeInputs;
static void release_inputs(RangeInputs *inputs) {
    free(inputs->positions);
}
typedef struct {
    const char *name, *root;
    U start, end, borrow, index, length;
    RangeInputs inputs;
} AccessFailure;
static _Noreturn void report_access(AccessFailure *access,const RangeInputs *view);
#if defined(GILT_TASKS) || defined(GILT_TASK_TRACE)
#include <signal.h>
#include <sys/time.h>
static void bound_failure_output(int status);
#endif
#ifdef GILT_TASKS
#ifndef GILT_TASK_LIMIT
#define GILT_TASK_LIMIT 64
#endif
_Static_assert((GILT_TASK_LIMIT)>=1 && (GILT_TASK_LIMIT)<=64,"invalid live task limit");
#ifndef GILT_TASK_DEPTH
#define GILT_TASK_DEPTH 64
#endif
_Static_assert((GILT_TASK_DEPTH)>=1 && (GILT_TASK_DEPTH)<=64,"invalid task depth limit");
#ifndef GILT_TASK_QUEUE
#define GILT_TASK_QUEUE 64
#endif
_Static_assert((GILT_TASK_QUEUE)>=1 && (GILT_TASK_QUEUE)<=64,"invalid task queue limit");
#ifndef GILT_TASK_BYTES
#define GILT_TASK_BYTES UINT64_MAX
#endif
_Static_assert((GILT_TASK_BYTES)>=0,"invalid task byte limit");
#ifndef GILT_TASK_BATCH
#define GILT_TASK_BATCH 64
#endif
_Static_assert((GILT_TASK_BATCH)>0,"invalid task batch size");
#ifndef GILT_TASK_WORKERS
#define GILT_TASK_WORKERS 1
#endif
_Static_assert((GILT_TASK_WORKERS)>=1 && (GILT_TASK_WORKERS)<=64,"invalid task worker count");
typedef enum { PENDING, RUNNING, SUCCEEDED, FAILED, CANCELLED, EXPIRED } TaskState;
typedef struct {
    uint8_t *data;
    U len, cap, *budget, scalar;
} TaskInput;
typedef enum { SEND_PENDING, SENT, CHANNEL_CLOSED, SEND_CANCELLED, SEND_FAILED } SendResult;
typedef struct { size_t capacity, count; int closed; U id; } Channel;
static Channel new_channel(size_t capacity) {
    Channel channel={.capacity=capacity};
#ifdef GILT_TASK_TRACE
    static U next_channel_id;
    channel.id=next_channel_id++;
#endif
    return channel;
}
typedef struct Task {
    U (*run)(struct Task *);
    TaskInput *inputs;
    size_t count;
    U result;
    TaskState state;
    const char *assertion;
    struct RangeInputs *arguments;
    Channel *channel;
#ifdef GILT_STREAM_HTTP
    struct HostGet *host;
    int unjoined_get;
#endif
} Task;
#ifdef GILT_STREAM_HTTP
static void cancel_get(Task *task);
static void request_get_stop(Task *task);
static void finish_get(Task *task);
static void drain_get(Task *task);
static int get_ready(Task *task);
static void check_get_failures(void);
#endif
#endif
#endif
#if defined(GILT_TASKS) || defined(GILT_APPLICATION_SCOPE)
typedef struct TaskScope {
    struct TaskScope *parent;
    size_t base, depth;
    int timed;
    U deadline;
} TaskScope;
static TaskScope new_scope(TaskScope *parent,size_t base,int timed,U deadline) {
    if(parent && parent->timed && parent->deadline<deadline)
        deadline=parent->deadline;
    return (TaskScope){parent,base,parent?parent->depth+1:1,timed,deadline};
}
#endif
#ifndef GILT_APPLICATION_SCOPE
#ifdef GILT_TASKS
static _Thread_local TaskScope *task_scope;
static _Thread_local Task tasks[64];
static _Thread_local size_t task_count;
static _Thread_local Task *active_task;
static void release_input(Task *task) {
#ifdef GILT_STREAM_HTTP
    if(task->host) return;
#endif
    while(task->count) {
        TaskInput *input=&task->inputs[--task->count];
        if(input->budget) {
            free(input->data);
            *input->budget+=input->cap;
        }
    }
}
#endif
#ifdef GILT_TASK_TRACE
static _Noreturn void trace_error(const char *message) {
#ifdef GILT_TASKS
    for(size_t i=0;i<task_count;i++) {
#ifdef GILT_STREAM_HTTP
        tasks[i].host=NULL;
#endif
        release_input(&tasks[i]);
    }
#endif
    bound_failure_output(3);
    fprintf(stderr,"gilt: %s\n",message);
    _Exit(3);
}
#endif
#ifdef GILT_TASKS
#ifdef GILT_TASK_TRACE
_Static_assert(GILT_TASK_TRACE>0,"task trace capacity must be positive");
static char events[GILT_TASK_TRACE][64];
static size_t event_count, cursor;
static FILE *recording;
static int replaying;
#ifdef GILT_STREAM_HTTP
static const char *http_script;
#endif
static U task_ids[64], next_task_id;
static int event_value(const char *line,const char *kind,U limit,U *result) {
    size_t n=strlen(kind);
    if(strncmp(line,kind,n) || line[n]!=' ') return 0;
    const char *digits=line+n+1;
    if(*digits<'0' || *digits>'9' || (*digits=='0' && digits[1])) return 0;
    char *end;
    errno=0;
    *result=strtoull(digits,&end,10);
    return !errno && !*end && *result<=limit;
}
static const char *expected_event(void) {
    if(cursor==event_count) return "end";
    const char *line=events[cursor];
    if(!strncmp(line,"failure ",8)) return "a recorded failure";
    static const char *const kinds[]={
        "spawn","run","yield","wake","failed","cancelled","expired","succeeded",
        "deadline","tick","wall","wait","sent","received","close","closed","withdrawn",
        "ready","timeout","transport","limit","ack"
    };
    static const char *const completions[]={"stdout","number","hex","byte","text","flush"};
    U value;
    for(size_t i=0;i<sizeof kinds/sizeof *kinds;i++)
        if(event_value(line,kinds[i],UINT64_MAX,&value)) return line;
    for(size_t i=0;i<sizeof completions/sizeof *completions;i++)
        if(event_value(line,completions[i],1,&value)) return line;
    if(event_value(line,"tick-error",2,&value) || event_value(line,"wall-error",2,&value))
        return line;
    return "invalid event";
}
static _Noreturn void diverged(const char *actual) {
    char message[192];
    snprintf(message,sizeof message,"task trace diverged at event %zu: expected %s, got %s",
             cursor+1,expected_event(),actual);
    trace_error(message);
}
static void finish_trace(void) {
#ifdef GILT_STREAM_HTTP
    if(http_script && *http_script) trace_error("unused HTTP script events");
#endif
    if(replaying) {
        if(cursor<event_count) diverged("end");
        return;
    }
    if(!recording) return;
    for(size_t i=0;i<event_count;i++)
        if(fprintf(recording,"%s\n",events[i])<0) trace_error("task trace write failed");
    if(fputs(event_count==GILT_TASK_TRACE?"incomplete\n":"complete\n",recording)==EOF ||
       fclose(recording)) trace_error("task trace write failed");
}
static void start_trace(const char *path,const char *script) {
    if(script) {
        if(path) trace_error("choose task recording or replay");
        FILE *input=fopen(script,"r");
        if(!input) trace_error("task trace read failed");
        while(event_count<GILT_TASK_TRACE) {
            char *line=events[event_count];
            if(!fgets(line,sizeof events[0],input) || !strcmp(line,"incomplete\n"))
                trace_error("incomplete task trace");
            if(!strcmp(line,"complete\n")) {
                if(fgetc(input)!=EOF || ferror(input) || fclose(input))
                    trace_error("invalid task trace");
                replaying=1;
                break;
            }
            char *end=strchr(line,'\n');
            if(!end) trace_error("invalid task trace");
            *end=0;
            event_count++;
        }
        if(!replaying) trace_error("incomplete task trace");
    } else if(path) {
        if(signal(SIGPIPE,SIG_IGN)==SIG_ERR) trace_error("task trace setup failed");
        recording=fopen(path,"wx");
        if(!recording) trace_error("task trace creation failed");
        if(fileno(recording)==fileno(stdout) || fileno(recording)==fileno(stderr)) {
            fclose(recording);
            trace_error("task recording requires open stdout and stderr");
        }
    }
}
static void trace_line(const char *line) {
    if(replaying) {
        if(cursor==event_count || strcmp(events[cursor],line)) diverged(line);
        cursor++;
    } else if(recording && event_count<GILT_TASK_TRACE) strcpy(events[event_count++],line);
}
static void trace_event(const char *kind,U value) {
    if(!replaying && (!recording || event_count==GILT_TASK_TRACE)) return;
    char line[sizeof events[0]];
    snprintf(line,sizeof line,"%s %" PRIu64,kind,value);
    trace_line(line);
}
static U scripted_value(const char *kind,U limit) {
    U result;
    if(cursor==event_count || !event_value(events[cursor],kind,limit,&result)) diverged(kind);
    cursor++;
    return result;
}
static int record_completion(const char *kind,int failed) {
    trace_event(kind,failed);
    return failed;
}
#define host_failed(kind,expr) (replaying?scripted_value(kind,1):record_completion(kind,(expr)))
#define diagnostic_id(i) task_ids[i]
#else
#define diagnostic_id(i) ((U)(i))
#define trace_event(kind,value) ((void)0)
#define finish_trace() ((void)0)
#endif
static void check_deadline(void);
static _Noreturn void fail(const char *msg);
static void offer_buffer(Task *task);
#if (GILT_TASK_WORKERS)>1
#include <pthread.h>
#include <setjmp.h>
typedef struct {
    pthread_mutex_t lock;
    TaskScope *scope, *expired;
    Task *slots;
    Channel *receiving;
    size_t next, end;
    char failure[96];
    AccessFailure access;
} TaskPool;
static _Thread_local TaskPool *pool;
static _Thread_local jmp_buf worker_exit;
typedef struct WorkerIndex {
    RangeInputs inputs;
    struct WorkerIndex *previous;
} WorkerIndex;
static _Thread_local WorkerIndex *worker_index;
static void release_index(WorkerIndex *index) {
    worker_index=index->previous;
    release_inputs(&index->inputs);
}
static _Noreturn void stop_worker(const char *message,TaskScope *expired,AccessFailure *access) {
    pthread_mutex_lock(&pool->lock);
    if(!pool->failure[0]) {
        snprintf(pool->failure,sizeof pool->failure,"%s",message);
        pool->expired=expired;
        if(access) {
            pool->access=*access;
            worker_index->inputs.positions=NULL;
        }
        if(!expired && active_task) active_task->state=FAILED;
#ifdef GILT_STREAM_HTTP
        for(size_t i=0;i<pool->end;i++)
            if(pool->slots[i].host) request_get_stop(&pool->slots[i]);
#endif
    }
    pthread_mutex_unlock(&pool->lock);
    while(worker_index) release_index(worker_index);
    longjmp(worker_exit,1);
}
static void lock_worker(void) {
    pthread_mutex_lock(&pool->lock);
    if(pool->failure[0]) {
        pthread_mutex_unlock(&pool->lock);
        longjmp(worker_exit,1);
    }
}
static int help_pool(void) {
    lock_worker();
    while(pool->next<pool->end) {
        Task *task=&pool->slots[pool->next++];
        if(task->state!=PENDING) continue;
        if(pool->receiving && task->channel!=pool->receiving) continue;
        task->state=RUNNING;
        pthread_mutex_unlock(&pool->lock);
        Task *parent=active_task;
        active_task=task;
        check_deadline();
        if(task->channel) {
            lock_worker();
            offer_buffer(task);
        } else {
            U result=task->run(task);
            check_deadline();
            lock_worker();
            task->result=result;
            task->state=SUCCEEDED;
        }
        pthread_mutex_unlock(&pool->lock);
        active_task=parent;
        return 1;
    }
    pthread_mutex_unlock(&pool->lock);
    return 0;
}
static void *work(void *context) {
    pool=context;
    task_scope=pool->scope;
    if(!setjmp(worker_exit)) while(help_pool()) {}
    active_task=NULL;
    pool=NULL;
    return NULL;
}
static void run_pool(Channel *receiving) {
#ifdef GILT_TASK_TRACE
    if(recording || replaying) return;
#endif
    size_t pending=0;
    for(size_t i=task_scope->base;i<task_count;i++)
        if(tasks[i].state==PENDING && (!receiving || tasks[i].channel==receiving)) pending++;
    if(pending<2) return;
#ifdef GILT_STREAM_HTTP
    if(receiving) check_get_failures();
#endif
    TaskPool batch={.lock=PTHREAD_MUTEX_INITIALIZER,.scope=task_scope,
                    .slots=tasks,.next=task_scope->base,.end=task_count,.receiving=receiving};
    pthread_t workers[(GILT_TASK_WORKERS)-1];
    size_t started=0;
    pthread_mutex_lock(&batch.lock);
    while(started+1<pending && started+1<(GILT_TASK_WORKERS)) {
        if(pthread_create(&workers[started],NULL,work,&batch)) {
            strcpy(batch.failure,"task worker creation failed");
            break;
        }
        started++;
    }
    pthread_mutex_unlock(&batch.lock);
    work(&batch);
    for(size_t i=0;i<started;i++) pthread_join(workers[i],NULL);
    pthread_mutex_destroy(&batch.lock);
    if(batch.expired)
        for(size_t i=batch.expired->base;i<task_count;i++)
            if(tasks[i].state==PENDING || tasks[i].state==RUNNING) tasks[i].state=EXPIRED;
    if(batch.access.name) report_access(&batch.access,NULL);
    if(batch.failure[0]) fail(batch.failure);
    if(receiving) return;
    for(size_t i=task_scope->base;i<task_count;i++)
        if(!tasks[i].channel) release_input(&tasks[i]);
}
#endif
static void begin_scope(TaskScope *scope,int timed,U deadline) {
    *scope=new_scope(task_scope,task_count,timed,deadline);
    if(scope->depth>(GILT_TASK_DEPTH)) fail("task depth limit exceeded");
    task_scope=scope;
    if(timed) trace_event("deadline",scope->deadline);
    check_deadline();
}
static int charge_inputs(const Task *task,U *remaining) {
    for(size_t i=0;i<task->count;i++) {
        const TaskInput *input=&task->inputs[i];
        if(!input->budget) continue;
        if(input->cap>*remaining) return 0;
        *remaining-=input->cap;
    }
    return 1;
}
static const char *admission_error(const Task *candidate,int queued) {
    size_t live=0, waiting=0;
    U remaining=GILT_TASK_BYTES;
    for(size_t i=0;i<task_count;i++) {
        Task *task=&tasks[i];
        if(task->state==PENDING || task->state==RUNNING
#ifdef GILT_STREAM_HTTP
           || task->host
#endif
        ) {
            live++;
            if(task->state==PENDING || task->channel) waiting++;
        }
        if(task->channel && task->result!=SENT && task->result!=SEND_PENDING) continue;
        if(!charge_inputs(task,&remaining)) return "task byte limit exceeded";
    }
    if(live>=(GILT_TASK_LIMIT)) return "live task limit exceeded";
    if(queued && waiting>=(GILT_TASK_QUEUE)) return "task queue limit exceeded";
    if(!charge_inputs(candidate,&remaining)) return "task byte limit exceeded";
    return NULL;
}
static void register_task(Task task) {
    tasks[task_count++]=task;
#ifdef GILT_TASK_TRACE
    task_ids[task_count-1]=recording || replaying ? next_task_id++ : task_count-1;
    trace_event("spawn",task_ids[task_count-1]);
#endif
}
static void spawn_task(Task task) {
    const char *error=admission_error(&task,1);
    if(error) {
        release_input(&task);
        fail(error);
    }
    register_task(task);
}
static void decide_send(Task *task,SendResult result) {
    task->result=result;
    if(result==SEND_CANCELLED) {
        task->state=CANCELLED;
        trace_event("cancelled",task_ids[task-tasks]);
        return;
    }
    if(task->state==RUNNING) trace_event("wake",task_ids[task-tasks]);
    task->state=SUCCEEDED;
    if(result==SENT) task->channel->count++;
    trace_event(result==SENT?"sent":result==CHANNEL_CLOSED?"closed":"withdrawn",task_ids[task-tasks]);
    trace_event("succeeded",task_ids[task-tasks]);
}
static void offer_buffer(Task *task) {
    Channel *channel=task->channel;
    if(channel->closed) decide_send(task,CHANNEL_CLOSED);
    else if(channel->count<channel->capacity) decide_send(task,SENT);
    else {
        task->state=RUNNING;
#if (GILT_TASK_WORKERS)>1
        if(pool) return;
#endif
        trace_event("wait",task_ids[task-tasks]);
    }
}
static int waiting_sender(Task *task) {
    return task->state==RUNNING || task->state==PENDING;
}
static void send_buffer(Channel *channel,TaskInput *input) {
    check_deadline();
    int full=channel->count==channel->capacity;
    Task sender={.channel=channel,.inputs=input,.count=1};
    const char *error=admission_error(&sender,full);
    register_task(sender);
    Task *task=&tasks[task_count-1];
    trace_event("run",task_ids[task_count-1]);
    if(channel->closed) decide_send(task,CHANNEL_CLOSED);
    else if(error) decide_send(task,SEND_FAILED);
    else {
#if (GILT_TASK_WORKERS)>1
        if(full
#ifdef GILT_TASK_TRACE
           && !recording && !replaying
#endif
        ) return;
#endif
        offer_buffer(task);
    }
}
static U poll_send(size_t slot) {
    check_deadline();
    return tasks[slot].result;
}
static void close_channel(Channel *channel) {
    check_deadline();
    if(channel->closed) return;
    trace_event("close",channel->id);
    channel->closed=1;
    for(size_t i=task_scope->base;i<task_count;i++)
        if(tasks[i].channel==channel && waiting_sender(&tasks[i]))
            decide_send(&tasks[i],CHANNEL_CLOSED);
}
static void take_buffer(Task *task,uint8_t **data,U *len,U *cap) {
    TaskInput *input=&task->inputs[--task->count];
    free(*data);
    *input->budget+=*cap;
    *data=input->data;
    *len=input->len;
    *cap=input->cap;
}
static U join_send(size_t slot,uint8_t **data,U *len,U *cap) {
    check_deadline();
    Task *task=&tasks[slot];
    if(waiting_sender(task)) decide_send(task,SEND_FAILED);
    if(task->result!=SENT) take_buffer(task,data,len,cap);
    return task->result;
}
static U receive_buffer(Channel *channel,uint8_t **data,U *len,U *cap) {
    check_deadline();
#if (GILT_TASK_WORKERS)>1
    run_pool(channel);
    check_deadline();
#endif
    for(size_t i=task_scope->base;i<task_count;i++) {
        Task *task=&tasks[i];
        if(task->channel!=channel || task->result!=SENT || !task->count) continue;
        trace_event("received",task_ids[i]);
        channel->count--;
        for(size_t j=i+1;j<task_count;j++) {
            if(tasks[j].channel==channel && waiting_sender(&tasks[j])) {
                decide_send(&tasks[j],SENT);
                break;
            }
        }
        take_buffer(task,data,len,cap);
        return SENT;
    }
    return channel->closed?CHANNEL_CLOSED:SEND_PENDING;
}
static void cancel_task(size_t slot) {
    Task *task=&tasks[slot];
#ifdef GILT_STREAM_HTTP
    if(task->host) {
        cancel_get(task);
        return;
    }
#endif
    if(task->channel) {
        if(waiting_sender(task)) decide_send(task,SEND_CANCELLED);
        return;
    }
    if(task->state==PENDING || task->state==RUNNING) {
        task->state=CANCELLED;
        trace_event("cancelled",task_ids[slot]);
    }
    release_input(task);
}
static void run_task(size_t slot) {
    Task *task=&tasks[slot];
#ifdef GILT_STREAM_HTTP
    if(task->state==PENDING) check_get_failures();
#endif
#if (GILT_TASK_WORKERS)>1
    if(task->state==PENDING) run_pool(NULL);
#endif
    if(task->state==PENDING) {
        check_deadline();
        if(task->channel) {
            offer_buffer(task);
            return;
        }
        Task *parent=active_task;
        active_task=task;
        task->state=RUNNING;
        trace_event("run",task_ids[slot]);
        task->result=task->run(task);
        check_deadline();
        release_input(task);
        task->state=SUCCEEDED;
        trace_event("succeeded",task_ids[slot]);
        active_task=parent;
    }
}
static void yield_task(void) {
    check_deadline();
#if (GILT_TASK_WORKERS)>1
    if(pool) {
        help_pool();
        check_deadline();
        return;
    }
#endif
    trace_event("yield",task_ids[active_task-tasks]);
    for(size_t i=task_scope->base;i<task_count;i++) {
        if(tasks[i].state==PENDING) {
            run_task(i);
            check_deadline();
            break;
        }
    }
    trace_event("wake",task_ids[active_task-tasks]);
}
static void drain_tasks(void) {
#ifdef GILT_STREAM_HTTP
    for(size_t i=task_scope->base;i<task_count;i++)
        if(tasks[i].unjoined_get && get_ready(&tasks[i])) drain_get(&tasks[i]);
#endif
    for(size_t i=task_scope->base;i<task_count;i++) run_task(i);
    check_deadline();
    for(size_t i=task_scope->base;i<task_count;i++) {
        Task *task=&tasks[i];
        if(task->channel && task->state==RUNNING) decide_send(task,CHANNEL_CLOSED);
#ifdef GILT_STREAM_HTTP
        if(task->host) drain_get(task);
#endif
        release_input(task);
    }
    task_count=task_scope->base;
    task_scope=task_scope->parent;
}
#endif
#if defined(GILT_TASKS) || defined(GILT_TASK_TRACE)
static volatile sig_atomic_t reporting_status;
static void stop_reporting(int signum) {
    (void)signum;
    _Exit(reporting_status);
}
static void bound_failure_output(int status) {
    reporting_status=status;
    sigset_t alarms;
    sigemptyset(&alarms);
    sigaddset(&alarms,SIGALRM);
    struct itimerval limit={.it_value={.tv_usec=100000}};
    if(signal(SIGPIPE,SIG_IGN)==SIG_ERR ||
       signal(SIGALRM,stop_reporting)==SIG_ERR ||
       sigprocmask(SIG_UNBLOCK,&alarms,NULL) ||
       setitimer(ITIMER_REAL,&limit,NULL)) _Exit(status);
}
#endif
#ifndef host_failed
#define host_failed(kind,expr) (expr)
#endif
static const U *input_positions(const RangeInputs *inputs) {
    return inputs->positions ? inputs->positions : inputs->local;
}
static int derived_from(const RangeInputs *reader,const RangeInputs *ancestor) {
    for(;reader;reader=reader->parent)
        if(reader==ancestor) return 1;
    return 0;
}
static RangeInputs *const range_recording=NULL;
static void begin_failure(const char *msg) {
#if defined(GILT_TASKS) && (GILT_TASK_WORKERS)>1
    if(pool) stop_worker(msg,NULL,NULL);
#endif
#if defined(GILT_STREAM_STDIN) || defined(GILT_STREAM_OUTPUT)
    release_streams();
#endif
#ifdef GILT_TASKS
    if(active_task && active_task->state==RUNNING) {
        active_task->state=FAILED;
        trace_event("failed",task_ids[active_task-tasks]);
    }
    for(size_t i=0;i<task_count;i++) {
        cancel_task(i);
        if(tasks[i].channel) release_input(&tasks[i]);
    }
#ifdef GILT_STREAM_HTTP
    for(size_t i=0;i<task_count;i++) {
        if(!tasks[i].host) continue;
        finish_get(&tasks[i]);
        release_input(&tasks[i]);
    }
#endif
#ifdef GILT_TASK_TRACE
    char failure[sizeof events[0]];
    if(snprintf(failure,sizeof failure,"failure %s",msg)>=(int)sizeof failure)
        trace_error("task failure description too long");
    trace_line(failure);
#endif
    if(task_scope && task_scope->timed) bound_failure_output(2);
    finish_trace();
#endif
    fputs("gilt: ",stderr);
}
static _Noreturn void finish_failure(const RangeInputs *first,const RangeInputs *second,RangeInputs *owned) {
#ifdef GILT_TASKS
    for(size_t i=0;i<task_count;i++) {
        if(tasks[i].state!=FAILED || !tasks[i].assertion) continue;
        fprintf(stderr,": %s",tasks[i].assertion);
        first=tasks[i].arguments;
        break;
    }
#endif
    const RangeInputs *ranges[]={first,second};
    for(U last=0;;) {
        U next=nargs;
        for(size_t r=0;r<2;r++)
            for(const RangeInputs *p=ranges[r];p;p=p->parent)
                for(size_t j=0;j<p->count;j++) {
                    U index=input_positions(p)[j];
                    if(index>last && index<next) next=index;
                }
        if(next==nargs) break;
        fprintf(stderr," arg(%llu)=%s",(unsigned long long)next,args[next]);
        last=next;
    }
    if(owned) release_inputs(owned);
    fputc('\n',stderr);
#ifdef GILT_TASKS
    for(size_t i=0;i<task_count;i++) {
        Task *task=&tasks[i];
        const char *outcome;
        switch(task->state) {
            case SUCCEEDED: outcome="succeeded"; break;
            case FAILED: outcome="failed"; break;
            case CANCELLED: outcome="cancelled"; break;
            case EXPIRED: outcome="expired"; break;
            default:
                fprintf(stderr,"gilt: task %" PRIu64 " has no terminal outcome\n",diagnostic_id(i));
                exit(2);
        }
        fprintf(stderr,"task %" PRIu64 ": %s\n",diagnostic_id(i),outcome);
    }
#endif
    exit(2);
}
static _Noreturn void report_failure(const char *msg,const RangeInputs *first,const RangeInputs *second,const char *format,...) {
    begin_failure(msg);
    va_list values;
    va_start(values,format);
    if(format) vfprintf(stderr,format,values);
    else fputs(msg,stderr);
    va_end(values);
    finish_failure(first,second,NULL);
}
static _Noreturn void fail(const char *msg) { report_failure(msg,NULL,NULL,NULL); }
static void output_number(FILE *sink,U value,int hex) {
    if(host_failed(hex?"hex":"number",fprintf(sink,hex?"%016llx":"%llu",(unsigned long long)value)<0))
        fail("write failed");
}
static void output_text(FILE *sink,const char *text) {
    if(host_failed("text",fputs(text,sink)<0)) fail("write failed");
}
static void output_byte(FILE *sink,U value) {
    if(host_failed("byte",fputc(value,sink)==EOF)) fail("write failed");
}
static int flush_output(void) {
    int failed=host_failed("flush",fflush(stdout)!=0);
#if defined(GILT_STREAM_STDIN) || defined(GILT_STREAM_OUTPUT)
    failed|=release_streams();
#endif
#ifdef GILT_TASKS
    finish_trace();
#endif
    return failed;
}
#ifdef GILT_TASKS
static U join_task(size_t slot) {
    if(tasks[slot].state!=PENDING) check_deadline();
    run_task(slot);
    if(tasks[slot].state==CANCELLED) fail("task cancelled");
    return tasks[slot].result;
}
#endif
static U checked(U i,U n) { if(i>=n) fail("index out of range"); return i; }
static uint32_t external_u32(U value,const char *name,unsigned argument) {
    if(value>UINT32_MAX) {
        fprintf(stderr,"%s argument %u out of u32 range: %" PRIu64 "\n",name,argument,value);
        exit(2);
    }
    return (uint32_t)value;
}
static U checked_byte(U value,U at) {
    if(value>255) {
        char message[96];
        snprintf(message,sizeof message,"invalid byte %" PRIu64 " at offset %" PRIu64,value,at);
        fail(message);
    }
    return value;
}
static U list_field(const uint8_t *data,U offset,U width) {
    if(width==1) return data[offset];
    U value;
    memcpy(&value,data+offset,sizeof value);
    return value;
}
static U map_position(const uint8_t *data,U len,U stride,U offset,U width,U key) {
    U lo=0, hi=len;
    while(lo<hi) {
        U mid=lo+(hi-lo)/2;
        if(list_field(data,mid*stride+offset,width)<key) lo=mid+1;
        else hi=mid;
    }
    return lo;
}
static void remove_item(uint8_t *data,U index,U new_len,U width) {
    uint8_t *dest=data+index*width;
    memmove(dest,dest+width,(new_len-index)*width);
}
typedef enum { STORAGE_OK, STORAGE_RANGE, STORAGE_BUDGET, STORAGE_ALLOCATOR } StorageResult;
static StorageResult reserve_bytes(uint8_t **data,U len,U *cap,U extra,U *remaining) {
    if(extra>UINT64_MAX-len) return STORAGE_RANGE;
    U need=len+extra;
    if(need<=*cap) return STORAGE_OK;
    if(need>SIZE_MAX) return STORAGE_RANGE;
    if(need>*remaining) return STORAGE_BUDGET;
    uint8_t *next=calloc(need,1);
    if(!next) return STORAGE_ALLOCATOR;
    if(len) memcpy(next,*data,len);
    free(*data);
    *remaining=*remaining-need+*cap;
    *data=next;
    *cap=need;
    return STORAGE_OK;
}
#ifdef GILT_TABLES
typedef struct { U **pages; size_t count; } Table;
static U *cell(Table *table,U i) {
    size_t page=i/512;
    if(page>=table->count) {
        size_t count=table->count?table->count:1;
        while(count<=page) {
            if(count>SIZE_MAX/2/sizeof(U *)) fail("table storage exhausted");
            count*=2;
        }
        U **pages=realloc(table->pages,count*sizeof *pages);
        if(!pages) fail("table storage exhausted");
        memset(pages+table->count,0,(count-table->count)*sizeof *pages);
        table->pages=pages;
        table->count=count;
    }
    if(!table->pages[page]) {
        table->pages[page]=calloc(512,sizeof(U));
        if(!table->pages[page]) fail("table storage exhausted");
    }
    return &table->pages[page][i%512];
}
#endif
static U nonzero(U n) { if(!n) fail("division by zero"); return n; }
#endif
static U add(U a,U b) { U r; if(__builtin_add_overflow(a,b,&r)) fail("overflow"); return r; }
static U sub(U a,U b) { if(a<b) fail("underflow"); return a-b; }
static U mul(U a,U b) { U r; if(__builtin_mul_overflow(a,b,&r)) fail("overflow"); return r; }
#if defined(GILT_WALL_CLOCK) || defined(GILT_MONOTONIC_CLOCK)
#include <time.h>
static U clock_ns(clockid_t id) {
#if defined(GILT_TASKS) && defined(GILT_TASK_TRACE)
    const char *kind=id==CLOCK_MONOTONIC?"tick":"wall";
    const char *error=id==CLOCK_MONOTONIC?"tick-error":"wall-error";
    if(replaying) {
        if(cursor<event_count && !strncmp(events[cursor],error,strlen(error))) {
            U now=scripted_value(error,2);
            if(now==0) fail("clock read failed");
            if(now==1) fail("invalid clock reading");
            fail("overflow");
        }
        return scripted_value(kind,UINT64_MAX);
    }
#endif
    struct timespec t;
    if(clock_gettime(id,&t)) {
#ifdef GILT_TASKS
        trace_event(error,0);
#endif
        fail("clock read failed");
    }
    if(t.tv_sec<0 || t.tv_nsec<0 || t.tv_nsec>=1000000000) {
#ifdef GILT_TASKS
        trace_event(error,1);
#endif
        fail("invalid clock reading");
    }
#if defined(GILT_TASKS) && defined(GILT_TASK_TRACE)
    if((U)t.tv_sec>(UINT64_MAX-t.tv_nsec)/1000000000) trace_event(error,2);
#endif
    U now=add(mul((U)t.tv_sec,1000000000),t.tv_nsec);
#if defined(GILT_TASKS) && defined(GILT_TASK_TRACE)
    trace_event(kind,now);
#endif
    return now;
}
#endif
#ifdef GILT_MONOTONIC_CLOCK
static U deadline_ns(U duration) {
    U end;
    if(__builtin_add_overflow(clock_ns(CLOCK_MONOTONIC),duration,&end))
        fail("deadline overflow");
    return end;
}
static U remaining_ns(U end) {
    U now=clock_ns(CLOCK_MONOTONIC);
    return now<end ? end-now : 0;
}
#endif
#ifndef GILT_APPLICATION_SCOPE
#ifdef GILT_TASKS
static void check_deadline(void) {
#ifdef GILT_MONOTONIC_CLOCK
    if(!task_scope->timed) return;
    U now=clock_ns(CLOCK_MONOTONIC);
    if(now<task_scope->deadline) return;
    TaskScope *expired=task_scope;
    while(expired->parent && expired->parent->timed && now>=expired->parent->deadline)
        expired=expired->parent;
#if (GILT_TASK_WORKERS)>1
    if(pool) stop_worker("deadline expired",expired,NULL);
#endif
    for(size_t i=expired->base;i<task_count;i++)
        if(tasks[i].state==PENDING || tasks[i].state==RUNNING) {
            tasks[i].state=EXPIRED;
            trace_event("expired",task_ids[i]);
        }
    fail("deadline expired");
#endif
}
#endif
static U arg_is(U i,const char *s) { return !strcmp(args[checked(i,nargs)],s); }
static void record_input(RangeInputs *inputs,U index) {
    if(!inputs) return;
    for(size_t j=0;j<inputs->count;j++)
        if(input_positions(inputs)[j]==index) return;
    if(inputs->count<sizeof inputs->local/sizeof(U) && !inputs->positions) {
        inputs->local[inputs->count++]=index;
        return;
    }
    if(inputs->count>=inputs->capacity) {
        size_t capacity=inputs->count*2;
        U *positions=realloc(inputs->positions,capacity*sizeof(U));
        if(!positions) fail("cannot collect range inputs");
        if(!inputs->capacity) memcpy(positions,inputs->local,sizeof inputs->local);
        inputs->positions=positions;
        inputs->capacity=capacity;
    }
    inputs->positions[inputs->count++]=index;
}
static U scalar_input(RangeInputs *inputs,const RangeInputs *source,U value) {
    if(inputs)
        for(const RangeInputs *p=source;p;p=p->parent)
            for(size_t j=0;j<p->count;j++) record_input(inputs,input_positions(p)[j]);
    return value;
}
static _Noreturn void report_access(AccessFailure *access,const RangeInputs *view) {
#if defined(GILT_TASKS) && (GILT_TASK_WORKERS)>1
    if(pool) {
        scalar_input(&worker_index->inputs,view,0);
        access->inputs=worker_index->inputs;
        stop_worker("index out of range",NULL,access);
    }
#endif
    begin_failure("index out of range");
    fprintf(stderr,"index out of range at bytes %" PRIu64 "..%" PRIu64 ": `%s`",
            access->start,access->end,access->name);
    if(access->root) fprintf(stderr," (buffer `%s` borrowed at byte %" PRIu64 ")",access->root,access->borrow);
    fprintf(stderr," index=%" PRIu64 " length=%" PRIu64,access->index,access->length);
    finish_failure(&access->inputs,view,&access->inputs);
}
#if defined(GILT_TASKS) && (GILT_TASK_WORKERS)>1
#define INDEX_INPUTS \
    WorkerIndex frame __attribute__((cleanup(release_index)))={.previous=worker_index}; \
    worker_index=&frame; \
    RangeInputs *const range_recording=&frame.inputs
#else
#define INDEX_INPUTS \
    RangeInputs index_inputs __attribute__((cleanup(release_inputs)))={0}; \
    RangeInputs *const range_recording=&index_inputs
#endif
#define checked_index(value,limit,name,start,end,root,borrow,view) __extension__ ({ \
    RangeInputs *outer_inputs=range_recording; \
    INDEX_INPUTS; \
    U position=(value); \
    U length=(limit); \
    if(position>=length) report_access(&(AccessFailure){name,root,start,end,borrow,position,length,*range_recording},view); \
    range_recording->parent=(view); \
    scalar_input(outer_inputs,range_recording,position); \
})
static U arg(U i,RangeInputs *inputs) {
    char *s=args[checked(i,nargs)], *end;
    errno=0;
    U n=strtoull(s,&end,10);
    if(errno || *s<'0' || *s>'9' || *end) fail("expected unsigned argument");
    record_input(inputs,i);
    return n;
}
#ifdef GILT_FILES
#ifdef GILT_PARALLEL
#define LOCAL _Thread_local
#else
#define LOCAL
#endif
#include <fcntl.h>
#include <dirent.h>
#include <sys/stat.h>
#define line_number(i) line_no
#include <unistd.h>
#ifdef __SSE2__
#include <emmintrin.h>
typedef char Block32 __attribute__((vector_size(32)));
#endif
static LOCAL char *line, *buffer;
static LOCAL size_t capacity, width, start, end;
static LOCAL U length;
typedef struct Directory {
    struct Directory *parent;
    DIR *stream;
    size_t length;
    dev_t device;
    ino_t inode;
} Directory;
typedef struct {
    Directory *dir;
    char *path;
    size_t allocated;
    int single;
} Walk;
static void descend(Walk *tree) {
    DIR *stream=opendir(tree->path);
    struct stat st;
    if(!stream || fstat(dirfd(stream),&st)) fail("cannot traverse input");
    for(Directory *p=tree->dir;p;p=p->parent) {
        if(p->device==st.st_dev && p->inode==st.st_ino) {
            if(closedir(stream)) fail("close failed");
            return;
        }
    }
    Directory *child=malloc(sizeof *child);
    if(!child) fail("out of memory");
    *child=(Directory){tree->dir,stream,strlen(tree->path),st.st_dev,st.st_ino};
    tree->dir=child;
}
static unsigned entry_type(const char *path) {
    struct stat st;
    if(lstat(path,&st)) fail("unreadable path");
    return S_ISREG(st.st_mode)?DT_REG:S_ISDIR(st.st_mode)?DT_DIR:DT_UNKNOWN;
}
static Walk walk(U i) {
    Walk tree={.path=strdup(args[checked(i,nargs)])};
    if(!tree.path) fail("out of memory");
    unsigned type=entry_type(tree.path);
    tree.single=type==DT_REG;
    if(type==DT_DIR) descend(&tree);
    return tree;
}
static const char *regular(Walk *tree) {
    if(tree->single) {tree->single=0; return tree->path;}
    while(tree->dir) {
        Directory *d=tree->dir;
        errno=0;
        struct dirent *entry=readdir(d->stream);
        if(!entry) {
            if(errno) fail("directory read failed");
            if(closedir(d->stream)) fail("close failed");
            tree->dir=d->parent;
            free(d);
            continue;
        }
        const char *name=entry->d_name;
        if(!strcmp(name,".") || !strcmp(name,"..")) continue;
        size_t n=strlen(name),offset=d->length;
        if(offset>SIZE_MAX-n-2) fail("path too long");
        if(tree->allocated<offset+n+2) {
            tree->allocated=offset+n+2;
            tree->path=realloc(tree->path,tree->allocated);
            if(!tree->path) fail("out of memory");
        }
        if(tree->path[offset-1]!='/') tree->path[offset++]='/';
        memcpy(tree->path+offset,name,n+1);
        unsigned type=entry->d_type==DT_UNKNOWN?entry_type(tree->path):entry->d_type;
        if(type==DT_REG) return tree->path;
        if(type==DT_DIR) descend(tree);
    }
    free(tree->path);
    tree->path=NULL;
    return NULL;
}
#ifdef GILT_PARALLEL
static size_t batch(Walk *tree,char **paths) {
    size_t n=0;
    #pragma omp critical
    {
        const char *path;
        while(n<16 && (path=regular(tree))) {
            paths[n]=strdup(path);
            if(!paths[n++]) fail("out of memory");
        }
    }
    return n;
}
#endif
static int open_input(const char *path) {
    int fd=open(path,O_RDONLY);
    if(fd<0) fail("cannot open input");
    start=end=0;
    return fd;
}
static int next_line(int fd) {
    size_t scan=start;
    for(;;) {
        if(scan<end) {
            line=buffer+start;
            char *newline=memchr(buffer+scan,'\n',end-scan);
            if(newline) {
                length=newline-line;
                width=length+1;
                start+=width;
                return 1;
            }
            if(start) memmove(buffer,line,end-start);
        }
        end-=start;
        start=0;
        if(end==capacity) {
            if(capacity>SIZE_MAX/2) fail("line too long");
            capacity=capacity ? capacity*2 : 65536;
            buffer=realloc(buffer,capacity);
            if(!buffer) fail("out of memory");
        }
        ssize_t n;
        do n=read(fd,buffer+end,capacity-end); while(n<0 && errno==EINTR);
        if(n<0) fail("read failed");
        if(!n) {
            line=buffer;
            length=width=end;
            start=end;
            return width!=0;
        }
        scan=end;
        end+=n;
    }
}
static U byte(U i) { return (unsigned char)line[checked(i,length)]; }
static inline __attribute__((always_inline)) U find(U i,const char *s);
#ifdef GILT_REGEX
#define PCRE2_CODE_UNIT_WIDTH 8
#include <pcre2.h>
static LOCAL pcre2_code *pattern;
static LOCAL pcre2_match_data *data;
static LOCAL U previous;
static LOCAL const char *literal;
static LOCAL int bulk;
static LOCAL const char *required;
static LOCAL size_t required_length;
static LOCAL unsigned char following[256];
static void filter_pattern(const char *s) {
    required=NULL;
    int depth=0;
    const char *suffix=NULL;
    for(;*s;s++) {
        if(*s=='[') {
            while(*++s!=']') if(!*s) return;
        } else if(*s=='(') ++depth;
        else if(*s==')') --depth;
        else if(!depth && *s=='|') return;
        else if(!depth && *s=='.' && s[1]=='*') suffix=s+2;
    }
    if(!suffix) return;
    size_t n=strcspn(suffix,"^$.*+?()[]{}|\\");
    if(n<2 || n>32 || suffix[n]!='[') return;
    const char *p=suffix+n+1;
    memset(following,0,sizeof following);
    for(;*p!=']';p++) {
        if(*p<' ' || *p=='-' || *p=='^') return;
        following[(unsigned char)*p]=1;
    }
    if(p[1] && strchr("*?{",p[1])) return;
    required=suffix;
    required_length=n;
}
static int line_local(const char *s) {
    for(;*s;s++) {
        if(*s=='[') {
            if(s[1]==']' || s[1]=='^') return 0;
            while(*++s!=']') if(*s<' ' || *s=='[' || *s=='\\') return 0;
        } else if(*s<' ' || strchr("^$\\",*s) || (*s=='(' && (s[1]=='?' || s[1]=='*'))) return 0;
    }
    return 1;
}
static void prepare(U index) {
    if((!pattern && !literal) || previous!=index) {
        int error;
        PCRE2_SIZE offset;
        pcre2_match_data_free(data);
        pcre2_code_free(pattern);
        pattern=NULL;
        data=NULL;
        previous=index;
        const char *s=args[checked(index,nargs)];
        literal=strpbrk(s,"^$.*+?()[]{}|\\") ? NULL : s;
        required=NULL;
        bulk=*s && line_local(s);
        if(!literal) {
            pattern=pcre2_compile((PCRE2_SPTR)s,PCRE2_ZERO_TERMINATED,
                                  PCRE2_NEVER_UTF,&error,&offset,NULL);
            if(!pattern) fail("invalid regular expression");
            uint32_t minimum=0,newline=0;
            pcre2_pattern_info(pattern,PCRE2_INFO_MINLENGTH,&minimum);
            pcre2_pattern_info(pattern,PCRE2_INFO_NEWLINE,&newline);
            bulk=bulk && minimum && newline==PCRE2_NEWLINE_LF;
            if(bulk) filter_pattern(s);
            pcre2_jit_compile(pattern,PCRE2_JIT_COMPLETE);
            data=pcre2_match_data_create(1,NULL);
            if(!data) fail("out of memory");
        }
    }
}
static U match_offset(void) {
    if(literal) return *literal ? find(0,literal) : 0;
    if(required) {
        size_t i=0,n=required_length;
        while(length-i>n) {
#ifdef __SSE2__
            if(length-i>=n+16) {
                __m128i a=_mm_loadu_si128((const __m128i *)(line+i));
                __m128i b=_mm_loadu_si128((const __m128i *)(line+i+n-1));
                unsigned hits=_mm_movemask_epi8(_mm_and_si128(_mm_cmpeq_epi8(a,_mm_set1_epi8(required[0])),_mm_cmpeq_epi8(b,_mm_set1_epi8(required[n-1]))));
                if(!hits) {i+=16;continue;}
                i+=__builtin_ctz(hits);
            }
#endif
            if(following[(unsigned char)line[i+n]] && !memcmp(line+i,required,n)) {
                const char *prev=memrchr(line,'\n',i);
                size_t start_at=prev?(size_t)(prev-line)+1:0;
                const char *end_at=memchr(line+i,'\n',length-i);
                size_t stop=end_at?(size_t)(end_at-line):length;
                int rc=pcre2_match(pattern,(PCRE2_SPTR)(line+start_at),stop-start_at,0,0,data,NULL);
                if(rc>=0) return start_at+pcre2_get_ovector_pointer(data)[0];
                if(rc!=PCRE2_ERROR_NOMATCH) fail("regex matching failed");
                if(!end_at) break;
                i=stop+1;
            } else ++i;
        }
        return length+1;
    }
    int rc=pcre2_match(pattern,(PCRE2_SPTR)line,length,0,0,data,NULL);
    if(rc<0 && rc!=PCRE2_ERROR_NOMATCH) fail("regex matching failed");
    return rc<0 ? length+1 : pcre2_get_ovector_pointer(data)[0];
}
static U matches(U index) {
    prepare(index);
    if(literal) return !*literal || find(0,literal)<length;
    int rc=pcre2_match(pattern,(PCRE2_SPTR)line,length,0,0,data,NULL);
    if(rc<0 && rc!=PCRE2_ERROR_NOMATCH) fail("regex matching failed");
    return rc>=0;
}
#ifdef __SSE2__
__attribute__((target("avx2,popcnt")))
static U count_lf_avx2(const char *s,size_t n) {
    U total=0;
    while(n>=32) {
        Block32 block;
        memcpy(&block,s,32);
        total+=__builtin_popcount(__builtin_ia32_pmovmskb256((Block32)(block=='\n')));
        s+=32;
        n-=32;
    }
    while(n--) total+=*s++=='\n';
    return total;
}
#endif
static U count_lf(const char *s,size_t n) {
    U total=0;
#ifdef __SSE2__
    if(n>=256 && __builtin_cpu_supports("avx2") && __builtin_cpu_supports("popcnt")) return count_lf_avx2(s,n);
    while(n>=16) {
        size_t blocks=n/16>255?255:n/16;
        __m128i counts=_mm_setzero_si128();
        n-=blocks*16;
        do {
            __m128i block=_mm_loadu_si128((const __m128i*)s);
            counts=_mm_sub_epi8(counts,_mm_cmpeq_epi8(block,_mm_set1_epi8('\n')));
            s+=16;
        } while(--blocks);
        __m128i sums=_mm_sad_epu8(counts,_mm_setzero_si128());
        total+=_mm_cvtsi128_si32(sums)+_mm_cvtsi128_si32(_mm_srli_si128(sums,8));
    }
#endif
    while(n--) total+=*s++=='\n';
    return total;
}
static int matching(int fd,U index,U *number) {
    prepare(index);
    while(next_line(fd)) {
        ++*number;
        if(!bulk || start==end) {
            if(matches(index)) return 1;
            continue;
        }
        char *last=memrchr(buffer+start-1,'\n',end-start+1);
        length=last-line;
        U pos=match_offset();
        if(pos>=length) {
            *number+=count_lf(line,length);
            start=last-buffer+1;
            continue;
        }
        *number+=count_lf(line,pos);
        char *prev=memrchr(line,'\n',pos);
        char *next=memchr(line+pos,'\n',length-pos+1);
        if(prev) line=prev+1;
        length=next-line;
        width=length+1;
        start=next-buffer+1;
        return 1;
    }
    return 0;
}
#endif
#ifdef __SSE2__
__attribute__((target("avx2")))
static U find_avx2(U i,const char *s,size_t n) {
    size_t probe=n-1;
    if(n>2 && length-i>=n+31) {
        Block32 a,b;
        memcpy(&a,line+i,32);
        memcpy(&b,line+i+probe,32);
        unsigned hits=__builtin_ia32_pmovmskb256((Block32)((a==s[0])&(b==s[probe])));
        if(hits&(hits-1)) {
            U pos=i+__builtin_ctz(hits);
            probe=1;
            while(probe<n && line[pos+probe]==s[probe]) ++probe;
            if(probe==n) return pos;
            i=pos+1;
        } else if(n>32) {
            char *p=memmem(line+i,length-i,s,n);
            return p?(U)(p-line):length;
        } else if(!hits) i+=32;
    }
    while(length-i>=n+31) {
        Block32 a,b;
        memcpy(&a,line+i,32);
        memcpy(&b,line+i+probe,32);
        unsigned mask=__builtin_ia32_pmovmskb256((Block32)((a==s[0])&(b==s[probe])));
        while(mask) {
            U pos=i+__builtin_ctz(mask);
            if(!memcmp(line+pos,s,n)) return pos;
            mask&=mask-1;
        }
        i+=32;
    }
    char *tail=memmem(line+i,length-i,s,n);
    return tail?(U)(tail-line):length;
}
#endif
static inline __attribute__((always_inline)) U find(U i,const char *s) {
    if(i>=length) return length;
    size_t n=strlen(s);
    if(!n) return i;
#ifdef __SSE2__
    if(n>1 && n<=256 && length-i>=256 && __builtin_cpu_supports("avx2")) return find_avx2(i,s,n);
#endif
    if(n>32 || n==1) {
        char *p=memmem(line+i,length-i,s,n);
        return p ? (U)(p-line) : length;
    }
#ifdef __SSE2__
    __m128i first=_mm_set1_epi8(s[0]), last=_mm_set1_epi8(s[n-1]);
    while(length-i>=n+15) {
        __m128i a=_mm_loadu_si128((const __m128i *)(line+i));
        __m128i b=_mm_loadu_si128((const __m128i *)(line+i+n-1));
        unsigned mask=_mm_movemask_epi8(_mm_and_si128(_mm_cmpeq_epi8(a,first),_mm_cmpeq_epi8(b,last)));
        while(mask) {
            U pos=i+__builtin_ctz(mask);
            if(!memcmp(line+pos,s,n)) return pos;
            mask&=mask-1;
        }
        i+=16;
    }
#endif
    while(length-i>=n) {
        char *p=memchr(line+i,*s,length-i-n+1);
        if(!p) break;
        if(!memcmp(p,s,n)) return p-line;
        i=(p-line)+1;
    }
    return length;
}
#endif
#if defined(GILT_STDOUT) || defined(GILT_LIST_STDIN) || defined(GILT_STREAM_STDIN) || defined(GILT_STREAM_OUTPUT)
static int stream_unavailable(int fd) {
    int flags=fcntl(fd,F_GETFL);
    int mode=flags&O_ACCMODE;
    int required=fd==STDIN_FILENO?O_RDONLY:O_WRONLY;
    return flags<0 || (mode!=required && mode!=O_RDWR);
}
#endif
#if defined(GILT_STREAM_STDIN) || defined(GILT_STREAM_OUTPUT)
static void open_stream(int fd,const char *message) {
    if(stream_unavailable(fd)) fail(message);
    stream_fds[fd]=fcntl(fd,F_DUPFD_CLOEXEC,3);
    if(stream_fds[fd]<0) fail("cannot acquire standard stream");
}
#endif
int main(int argc,char **argv) {
#ifdef GILT_TASK_TRACE
    const char *path=getenv("GILT_TASK_RECORD"), *script=getenv("GILT_TASK_REPLAY");
    if(path || script) {
#if defined(GILT_STREAM_STORE)
        trace_error("task tracing does not support std.v1.store");
#elif defined(GILT_STREAM_TCP)
        trace_error("task tracing does not support std.v1.tcp");
#elif defined(GILT_STREAM_HTTP) && (defined(GILT_SERIAL_HTTP) || !defined(GILT_TASKS))
        trace_error("task tracing does not support std.v1.http");
#elif defined(GILT_STREAM_STDIN) || defined(GILT_STREAM_OUTPUT)
        trace_error("task tracing does not support std.v1.stream");
#elif defined(GILT_FILE_OUTPUT)
        trace_error("task tracing does not support file output");
#elif defined(GILT_FILES) || defined(GILT_DOCUMENT) || defined(GILT_STREAM_FILE_READ)
        trace_error("task tracing does not support file input");
#elif defined(GILT_LIST_IO)
        trace_error("task tracing does not support list exchange");
#elif defined(GILT_TASKS)
#ifdef GILT_STREAM_HTTP
        http_script=getenv("GILT_TASK_HTTP");
        if(!http_script) trace_error("task tracing does not support std.v1.http");
#endif
        start_trace(path,script);
#else
        trace_error("task tracing requires a task scope");
#endif
    }
#endif
#ifdef GILT_STREAM_STDIN
    open_stream(STDIN_FILENO,"std.v1.stream requires readable stdin");
#ifdef GILT_LIST_IO
    if(setvbuf(stdin,NULL,_IONBF,0)) fail("cannot disable stdin buffering");
#endif
#elif defined(GILT_LIST_STDIN)
    if(stream_unavailable(STDIN_FILENO)) fail("read_lists requires readable stdin");
#endif
#if defined(GILT_STREAM_OUTPUT) || defined(GILT_TASKS) || (defined(GILT_STREAM_MEMFD) && defined(GILT_STREAM_TCP))
    if(signal(SIGPIPE,SIG_IGN)==SIG_ERR) fail("cannot handle broken pipes");
#endif
#ifdef GILT_STREAM_STDOUT
    open_stream(STDOUT_FILENO,"std.v1.stream requires writable stdout");
#endif
#ifdef GILT_STREAM_STDERR
    open_stream(STDERR_FILENO,"std.v1.stream requires writable stderr");
#endif
#ifdef GILT_WALL_CLOCK
    clock_ns(CLOCK_REALTIME);
#endif
#ifdef GILT_MONOTONIC_CLOCK
    clock_ns(CLOCK_MONOTONIC);
#endif
#ifdef GILT_STDOUT
    if(host_failed("stdout",stream_unavailable(fileno(stdout)))) fail("std.v1.output requires writable stdout");
#endif
    FILE *sink=stdout;
    args=argv;
    nargs=argc;
#endif
