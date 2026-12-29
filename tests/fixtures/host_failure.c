static pthread_barrier_t workers;

static U fail_together(Task *task) {
    pthread_barrier_wait(&workers);
    fail("worker failure");
}

static void check_failure_cleanup(void) {
    assert(acknowledge && cleanups==1 && releases==1);
    assert(io_transfers==1);
}
