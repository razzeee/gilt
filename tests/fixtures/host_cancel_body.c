    alarm(5);
    TaskScope scope;
    begin_scope(&scope,0,0);
    U budget=0, len=1, cap=1;
    uint8_t *out=malloc(1);
    *out=42;
    storage=malloc(1);
    U end=deadline_ns(3000000000ULL);
    if(argc==3 && !strcmp(argv[2],"fail")) cancel_requested=&gets_by_slot[0].cancelled;
    start_get(&(TaskInput){storage,1,1,&budget},1,1,256,500,end);
    held=gets_by_slot[0].curl;
    while(!atomic_load(&committed)) usleep(1000);
    if(argc==3 && !strcmp(argv[2],"queued")) {
        start_get(&(TaskInput){malloc(1),1,1,&budget},1,1,256,500,end);
        cancel_task(1);
        assert(join_get(1,&out,&len,&cap)==GET_CANCELLED);
        start_get(&(TaskInput){malloc(1),1,1,&budget},1,1,256,500,deadline_ns(100000000));
        assert(poll_get(2)==GET_PENDING);
        assert(join_get(2,&out,&len,&cap)==GET_TIMEOUT);
        assert(*out==42 && budget==2 && !cleanups && !releases);
        atomic_store(&acknowledge,1);
        drain_tasks();
        assert(releases==1 && cleanups==1 && budget==3 && io_transfers==2);
        free(out);
        return 0;
    }
    if(cancel_requested) {
        assert(!atexit(check_failure_cleanup));
        assert(!pthread_barrier_init(&workers,NULL,2));
        spawn_task((Task){.run=fail_together,.state=PENDING,.result=1});
        spawn_task((Task){.run=fail_together,.state=PENDING});
        drain_tasks();
        abort();
    }
    if(argc==3) {
        atomic_store(&acknowledge,1);
        while(!poll_get(0)) usleep(1000);
        assert(poll_get(0)==2 && *out==42);
        assert(join_get(0,&out,&len,&cap)==1);
        assert(*out=='X' && len==1 && budget==1);
        drain_tasks();
        assert(!releases && cleanups==1);
        free(out);
        assert(releases==1);
        return 0;
    }
    cancel_task(0);
    cancel_task(0);
    assert(poll_get(0)==3);
    assert(!releases && !cleanups && !budget);
    start_get(&(TaskInput){malloc(1),1,1,&budget},1,1,256,500,end);
    assert(join_get(1,&out,&len,&cap)==4);
    assert(*out==42 && budget==1);
    atomic_store(&acknowledge,1);
    if(argc==2) assert(join_get(0,&out,&len,&cap)==3);
    assert(*out==42 && len==1 && cap==1);
    drain_tasks();
    assert(releases==1 && cleanups==1 && budget==2);
    assert(io_transfers==1);
    free(out);
    return 0;
}
