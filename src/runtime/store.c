typedef struct StoreData {
    struct StoreData *next;
    U capacity,count,sealed;
    uint8_t bytes[];
} StoreData;
typedef struct {
    StoreData *data;
    U t_ok,t_size_limit,t_host_error;
} Store;
typedef struct {
    U t_ok,t_count,t_invalid_state,t_size_limit;
} StoreResult;
static StoreData *live_stores;
static void store_drop(StoreData **link) {
    StoreData *data=*link;
    *link=data->next;
    release_resources((IoCost){1,1,data->capacity});
    free(data);
}
static void store_shutdown(void) {
    while(live_stores) store_drop(&live_stores);
}
static Store store_create(U capacity) {
    static int registered;
    IoCost cost={1,1,capacity};
    if(capacity>SIZE_MAX-sizeof(StoreData) || !reserve_resources(cost))
        return (Store){.t_size_limit=1};
    if(!registered) registered=atexit(store_shutdown)==0;
    StoreData *data=registered?malloc(sizeof(StoreData)+capacity):NULL;
    if(!data) {
        release_resources(cost);
        return (Store){.t_host_error=1};
    }
    *data=(StoreData){.next=live_stores,.capacity=capacity};
    live_stores=data;
    return (Store){.data=data,.t_ok=1};
}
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
    data->sealed=1;
    return (StoreResult){.t_ok=1,.t_count=data->count};
}
static StoreResult store_append(Store *owner,const uint8_t *src,U capacity,U start,U size) {
    StoreData *data=owner->data;
    if(!data || data->sealed) return store_invalid_state(data);
    if(start>capacity || size>capacity-start || size>data->capacity-data->count)
        return (StoreResult){.t_size_limit=1,.t_count=data->count};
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
static const uint8_t *store_range(const Store *owner,U start,U size) {
    const StoreData *data=owner->data;
    if(!data || !data->sealed || start>data->count || size>data->count-start) return NULL;
    return data->bytes+start;
}
#ifdef GILT_STREAM_OUTPUT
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
    Transfer result=stream_transfer(stream,owner->data->bytes,owner->data->count,start,size);
    release_io(cost);
    return result;
}
#endif
