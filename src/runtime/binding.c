typedef struct {
    void *arena;
    U t_ok,t_status;
} NativeOwner;
typedef struct {
    U t_ok,t_status,t_count,t_value;
} NativeResult;
static void *native_arena;
static U native_size;
static void native_shutdown(void) {
    if(!native_arena) return;
    gilt_close(native_arena);
    free(native_arena);
    native_arena=NULL;
    release_resources((IoCost){1,1,native_size});
}
static NativeOwner native_open(U size) {
    static int registered;
    IoCost cost={1,1,size};
    if(native_arena || !size || size>NATIVE_LIMIT || size>SIZE_MAX || !reserve_resources(cost))
        return (NativeOwner){.t_status=GILT_LIMIT};
    if(!registered) registered=atexit(native_shutdown)==0;
    native_arena=registered?calloc(1,size):NULL;
    if(!native_arena) {
        release_resources(cost);
        return (NativeOwner){.t_status=GILT_HOST};
    }
    native_size=size;
    GiltStatus status=gilt_open(native_arena,size);
    if(status) {
        native_shutdown();
        return (NativeOwner){.t_status=status<=GILT_HOST?status:GILT_HOST};
    }
    return (NativeOwner){.arena=native_arena,.t_ok=1};
}
static NativeResult native_close(NativeOwner *owner) {
    if(!owner->arena) return (NativeResult){.t_status=GILT_CLOSED};
    native_shutdown();
    owner->arena=NULL;
    return (NativeResult){.t_ok=1};
}
static void native_cleanup(NativeOwner *owner) {
    native_close(owner);
}
static NativeResult native_step(NativeOwner *owner,U op,const uint8_t *input,U in_size,U start,U n,
                                uint8_t *output,U out_size,U offset,U cap) {
    if(!owner->arena) return (NativeResult){.t_status=GILT_CLOSED};
    GiltStatus status=GILT_LIMIT;
    if(op<=UINT32_MAX && start<=in_size && n<=in_size-start && offset<=out_size && cap<=out_size-offset) {
        IoCost cost={0,0,n+cap};
        if(reserve_io(cost)) {
            GiltResult r=gilt_step(owner->arena,op,input+start,n,output+offset,cap);
            release_io(cost);
            if(r.count>cap || r.status>GILT_HOST) status=GILT_HOST;
            else if(r.status) status=r.status;
            else return (NativeResult){.t_ok=1,.t_count=r.count,.t_value=r.value};
        }
    }
    native_close(owner);
    return (NativeResult){.t_status=status};
}
