static void nested_read(void) {
    uint8_t data[1]={0};
    Transfer r=file_read(1,data,1,1);
    assert(!r.t_ok && r.t_size_limit && !r.t_count && !data[0]);
}

static void recovered(int live) {
    assert(failure==NONE);
    assert(io_available.handles==GILT_IO_HANDLES);
    assert(io_available.allocations==GILT_IO_ALLOCATIONS);
    assert(io_available.bytes==GILT_IO_PENDING_BYTES);
    assert(io_transfers==GILT_IO_TRANSFERS);
    assert(!allocation && file==-1 && stage==-1 && !global && !easy);
    assert(descriptors()==initial_fds);
    char ch;
    assert(pread(live,&ch,1,0)==1 && ch=='a');
    assert(!fail_at || step==fail_at);
    step=fail_at=0;
}

static int exercise(void) {
    uint8_t data[43]={0};
    int live=openat(AT_FDCWD,"input",O_RDONLY);
    assert(live>=0);
    initial_fds=descriptors();
    for(int i=0;i<4;i++) {
        if(GILT_IO_TRANSFERS==2) {
            IoCost reservations[]={{1,0,4},{0,1,4},{1,0,39}};
            for(int n=0;n<3;n++) {
                IoCost held=reservations[n];
                assert(reserve_io(held));
                Transfer blocked=n==2?file_read(1,data,sizeof data,4):
                    file_output(2,data,sizeof data,4,1);
                assert(blocked.t_size_limit && !blocked.t_ok && !blocked.t_count && !step);
                assert(io_available.handles==2-held.handles);
                assert(io_available.allocations==1-held.allocations);
                assert(io_available.bytes==42-held.bytes && io_transfers==1);
                release_io(held);
                recovered(live);
            }
            continue;
        }
        if(GILT_IO_HANDLES<2 || !GILT_IO_ALLOCATIONS) {
            Transfer out=file_output(2,data,sizeof data,4,1);
            assert(out.t_size_limit && !out.t_ok && !step);
            recovered(live);
            if(!GILT_IO_HANDLES || !GILT_IO_ALLOCATIONS) {
                HttpResult h=http_get(3,data,sizeof data,4,38,500,deadline_ns(1000000000));
                assert(h.t_size_limit && !h.t_ok && !step);
                recovered(live);
            }
            Transfer in=file_read(1,data,sizeof data,4);
            if(!GILT_IO_HANDLES) assert(in.t_size_limit && !in.t_ok && !step);
            else assert(in.t_ok && in.t_count==4);
            recovered(live);
            continue;
        }
        for(int n=1;n<=4;n++) {
            fail_at=n;
            Transfer failed=file_read(1,data,sizeof data,42);
            assert(!failed.t_ok && failed.t_host_error && failed.t_count==(n==4?2:0));
            recovered(live);
        }
        for(int n=1;n<=5;n++) {
            fail_at=n;
            Transfer failed=file_output(2,data,sizeof data,42,1);
            assert(!failed.t_ok && failed.t_host_error && failed.t_count==(n==5?2:0));
            recovered(live);
        }
        failure=FILE_CLOSE;
        Transfer closed=file_read(1,data,sizeof data,4);
        assert(!closed.t_ok && closed.t_host_error && closed.t_close && closed.t_count==4);
        recovered(live);
        for(enum Failure op=STAGE_SYNC;op<=DIR_CLOSE;op++) {
            failure=op;
            Transfer failed=file_output(2,data,sizeof data,4,1);
            assert(!failed.t_ok && failed.t_host_error && failed.t_count==4);
            assert(failed.t_flush==(op==STAGE_SYNC));
            assert(failed.t_close==(op==STAGE_CLOSE || op==DIR_CLOSE));
            assert(failed.t_commit==(op==PUBLISH || op==DIR_SYNC));
            assert(failed.t_published==(op==DIR_SYNC || op==DIR_CLOSE));
            assert(failed.t_uncertain==(op==PUBLISH || op==DIR_SYNC || op==DIR_CLOSE));
            recovered(live);
        }
        Transfer r=file_read(1,data,sizeof data,43);
        assert(r.t_size_limit && !r.t_ok && !r.t_count);
        assert(!step);
        recovered(live);
        probe=1;
        r=file_read(1,data,sizeof data,4);
        probe=0;
        assert(r.t_ok && r.t_count==4 && !memcmp(data,"abcd",4));
        recovered(live);
        r=file_output(2,data,sizeof data,43,1);
        assert(r.t_size_limit && !r.t_ok && !r.t_count && !step);
        recovered(live);
        r=file_output(2,data,sizeof data,42,1);
        assert(r.t_ok && r.t_count==42);
        recovered(live);
        U end=deadline_ns(5000000000);
        HttpResult h=http_get(3,data,sizeof data,4,39,500,end);
        assert(h.t_size_limit && !h.t_count && !step);
        recovered(live);
        h=http_get(3,data,sizeof data,4,UINT64_MAX,500,end);
        assert(h.t_size_limit && !h.t_count);
        assert(!step);
        recovered(live);
        h=http_get(3,data,sizeof data,4,38,500,end);
        assert(h.t_transport_error && h.t_count==1 && data[0]=='X');
        recovered(live);
        assert(options>2);
        for(int n=1;n<=options+1;n++) {
            fail_at=n;
            h=http_get(3,data,sizeof data,4,38,500,end);
            assert(h.t_host_error && !h.t_count && !h.t_ok);
            recovered(live);
        }
        h=http_get(3,data,sizeof data,4,38,500,end);
        assert(h.t_ok && h.t_count==4 && !memcmp(data,"abcd",4));
        recovered(live);
    }
#undef close
    assert(!close(live));
    return 0;
}
