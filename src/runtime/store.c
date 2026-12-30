#ifdef GILT_STREAM_MEMFD
#include <fcntl.h>
#include <sys/mman.h>
#include <unistd.h>
#endif
typedef struct StoreData {
    struct StoreData *next;
    U capacity,count,sealed;
    U buffer_size,pending;
    int fd;
    uint8_t bytes[];
} StoreData;
typedef struct {
    StoreData *data;
    U t_ok,t_size_limit,t_host_error;
} Store;
typedef struct {
    U t_ok,t_count,t_invalid_state,t_size_limit,t_host_error;
} StoreResult;
static StoreData *live_stores;
static void store_drop(StoreData **link) {
    StoreData *data=*link;
    *link=data->next;
#ifdef GILT_STREAM_MEMFD
    if(data->fd>=0) close(data->fd);
#endif
    release_resources((IoCost){1,1,data->capacity+data->buffer_size});
    free(data);
}
static void store_shutdown(void) {
    while(live_stores) store_drop(&live_stores);
}
static Store store_allocate(U capacity,U buffer_size) {
    static int registered;
    IoCost cost={1,1,capacity+buffer_size};
    U bytes=buffer_size?buffer_size:capacity;
    if(bytes>SIZE_MAX-sizeof(StoreData) || !reserve_resources(cost))
        return (Store){.t_size_limit=1};
    if(!registered) registered=atexit(store_shutdown)==0;
    StoreData *data=registered?malloc(sizeof(StoreData)+bytes):NULL;
    if(!data) {
        release_resources(cost);
        return (Store){.t_host_error=1};
    }
    *data=(StoreData){.next=live_stores,.capacity=capacity,.buffer_size=buffer_size,.fd=-1};
    live_stores=data;
    return (Store){.data=data,.t_ok=1};
}
static Store store_create(U capacity) {
    return store_allocate(capacity,0);
}
#ifdef GILT_STREAM_MEMFD
static Store store_memfd(U capacity) {
    if((off_t)capacity<0 || (U)(off_t)capacity!=capacity) return (Store){.t_size_limit=1};
    Store owner=store_allocate(capacity,capacity<65536?capacity:65536);
    if(!owner.data) return owner;
    owner.data->fd=memfd_create("gilt",MFD_CLOEXEC|MFD_ALLOW_SEALING);
    if(owner.data->fd<0) {
        store_drop(&live_stores);
        return (Store){.t_host_error=1};
    }
    return owner;
}
static int store_flush(StoreData *data) {
    U offset=data->count-data->pending;
    U written=0;
    while(written<data->pending) {
        ssize_t n=pwrite(data->fd,data->bytes+written,data->pending-written,offset+written);
        if(n<0 && errno==EINTR) continue;
        if(n<=0) return 0;
        written+=n;
    }
    data->pending=0;
    return 1;
}
static ssize_t store_read(StoreData *data,U offset,U size) {
    return pread(data->fd,data->bytes,size<data->buffer_size?size:data->buffer_size,offset);
}
#endif
static StoreResult store_release(Store *owner) {
    if(!owner->data) return (StoreResult){.t_invalid_state=1};
    U count=owner->data->count;
    StoreData **link=&live_stores;
    while(*link!=owner->data) link=&(*link)->next;
    store_drop(link);
    owner->data=NULL;
    return (StoreResult){.t_ok=1,.t_count=count};
}
static void store_cleanup(Store *owner) {
    store_release(owner);
}
static StoreResult store_invalid_state(const StoreData *data) {
    return (StoreResult){.t_invalid_state=1,.t_count=data?data->count:0};
}
static StoreResult store_seal(Store *owner) {
    StoreData *data=owner->data;
    if(!data || data->sealed) return store_invalid_state(data);
#ifdef GILT_STREAM_MEMFD
    if(data->fd>=0) {
        int reserved=reserve_io((IoCost){0});
        int sealed=reserved && store_flush(data) &&
            fcntl(data->fd,F_ADD_SEALS,F_SEAL_WRITE|F_SEAL_GROW|F_SEAL_SHRINK|F_SEAL_SEAL)==0;
        if(reserved) release_io((IoCost){0});
        if(!sealed) {
            StoreResult failure={.t_host_error=reserved,.t_size_limit=!reserved,.t_count=data->count};
            store_release(owner);
            return failure;
        }
    }
#endif
    data->sealed=1;
    return (StoreResult){.t_ok=1,.t_count=data->count};
}
static StoreResult store_append(Store *owner,const uint8_t *src,U capacity,U start,U size) {
    StoreData *data=owner->data;
    if(!data || data->sealed) return store_invalid_state(data);
    if(start>capacity || size>capacity-start || size>data->capacity-data->count)
        return (StoreResult){.t_size_limit=1,.t_count=data->count};
#ifdef GILT_STREAM_MEMFD
    if(data->fd>=0) {
        if(size>data->buffer_size) return (StoreResult){.t_size_limit=1,.t_count=data->count};
        if(size>data->buffer_size-data->pending) {
            if(!reserve_io((IoCost){0})) return (StoreResult){.t_size_limit=1,.t_count=data->count};
            int ok=store_flush(data);
            release_io((IoCost){0});
            if(!ok) return (StoreResult){.t_host_error=1,.t_count=data->count};
        }
        memcpy(data->bytes+data->pending,src+start,size);
        data->pending+=size;
    } else
#endif
    if(size) memcpy(data->bytes+data->count,src+start,size);
    data->count+=size;
    return (StoreResult){.t_ok=1,.t_count=data->count};
}
static StoreResult store_decimal(Store *owner,U value) {
    uint8_t digits[20];
    U start=sizeof digits;
    do {
        digits[--start]='0'+value%10;
        value/=10;
    } while(value);
    return store_append(owner,digits,sizeof digits,start,sizeof digits-start);
}
static StoreResult store_hex(Store *owner,U value) {
    static const char digits[]="0123456789abcdef";
    if(value>255) {
        StoreData *data=owner->data;
        if(!data || data->sealed) return store_invalid_state(data);
        return (StoreResult){.t_size_limit=1,.t_count=data->count};
    }
    uint8_t pair[]={digits[value>>4],digits[value&15]};
    return store_append(owner,pair,sizeof pair,0,sizeof pair);
}
static int store_range(const Store *owner,U start,U size) {
    const StoreData *data=owner->data;
    return data && data->sealed && start<=data->count && size<=data->count-start;
}
#ifdef GILT_STREAM_OUTPUT
#ifdef GILT_STREAM_MEMFD
static Transfer store_copy(FILE *stream,StoreData *data,U start,U size) {
    Transfer result=stream_transfer(stream,data->bytes,0,0,0);
    result.t_offset=start;
    while(result.t_ok && result.t_count<size) {
        ssize_t n=store_read(data,result.t_offset,size-result.t_count);
        if(n<0 && errno==EINTR) continue;
        if(n<=0) {
            result.t_ok=0;
            result.t_host_error=1;
            break;
        }
        Transfer part=stream_transfer(stream,data->bytes,n,0,n);
        part.t_count+=result.t_count;
        part.t_offset=start+part.t_count;
        result=part;
    }
    return result;
}
#endif
static Transfer store_write(FILE *stream,const Store *owner,U start,U size) {
    IoCost cost={0,0,size};
    if(!store_range(owner,start,size) || !reserve_io(cost)) {
        Transfer result=stream_result(stream);
        result.t_write=1;
        result.t_invalid_state=!owner->data || !owner->data->sealed;
        result.t_size_limit=!result.t_invalid_state;
        result.t_offset=start;
        return result;
    }
    Transfer result;
#ifdef GILT_STREAM_MEMFD
    if(owner->data->fd>=0) result=store_copy(stream,owner->data,start,size);
    else
#endif
    result=stream_transfer(stream,owner->data->bytes,owner->data->count,start,size);
    release_io(cost);
    return result;
}
#endif
