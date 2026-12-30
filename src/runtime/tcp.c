#include <arpa/inet.h>
#include <poll.h>
#include <sys/socket.h>
#include <unistd.h>
#ifdef GILT_STREAM_MEMFD
#include <signal.h>
#include <sys/sendfile.h>
#endif

typedef struct TcpResult {
    struct TcpResult *next;
    int fd;
    U t_ok,t_count,t_invalid_data,t_closed,t_refused,t_reset,t_timeout;
    U t_zero_progress,t_host_error,t_size_limit,t_sendfile_count;
} TcpResult;

static TcpResult *live_connections;
static void tcp_shutdown(void);

static TcpResult tcp_failure(int error,U count) {
    TcpResult result={.fd=-1,.t_count=count};
    switch(error) {
        case ETIMEDOUT: result.t_timeout=1; break;
        case ECONNREFUSED: result.t_refused=1; break;
        case EPIPE: case ECONNRESET: case ENOTCONN: result.t_reset=1; break;
        default: result.t_host_error=1;
    }
    return result;
}

static int tcp_wait(int fd,U end) {
    struct pollfd event={.fd=fd,.events=POLLOUT};
    for(;;) {
        U ns=remaining_ns(end);
        if(!ns) return ETIMEDOUT;
        struct timespec limit={ns/1000000000,ns%1000000000};
        int ready=ppoll(&event,1,&limit,NULL);
        if(ready>0) return remaining_ns(end)?0:ETIMEDOUT;
        if(!ready) return ETIMEDOUT;
        if(errno!=EINTR) return errno;
    }
}

static int tcp_open(int fd,const struct sockaddr *address,socklen_t length,U end) {
    if(!remaining_ns(end)) return ETIMEDOUT;
    if(!connect(fd,address,length)) return 0;
    if(errno!=EINPROGRESS && errno!=EINTR) return errno;
    int error=tcp_wait(fd,end);
    if(error) return error;
    socklen_t size=sizeof error;
    while(getsockopt(fd,SOL_SOCKET,SO_ERROR,&error,&size)) {
        if(errno!=EINTR) return errno;
        if(!remaining_ns(end)) return ETIMEDOUT;
    }
    return error;
}

static TcpResult tcp_connect(U index,U port,U end) {
    static int registered;
    TcpResult invalid={.fd=-1,.t_invalid_data=1};
    if(!index || index>=nargs || !port || port>65535) return invalid;
    struct sockaddr_in v4={.sin_family=AF_INET,.sin_port=htons(port)};
    struct sockaddr_in6 v6={.sin6_family=AF_INET6,.sin6_port=htons(port)};
    const struct sockaddr *address;
    socklen_t length;
    if(inet_pton(AF_INET,args[index],&v4.sin_addr)==1) {
        address=(const struct sockaddr *)&v4;
        length=sizeof v4;
    } else if(inet_pton(AF_INET6,args[index],&v6.sin6_addr)==1) {
        address=(const struct sockaddr *)&v6;
        length=sizeof v6;
    } else return invalid;
    IoCost cost={.handles=1};
    if(!reserve_io(cost)) return (TcpResult){.fd=-1,.t_size_limit=1};
    if(!registered) registered=atexit(tcp_shutdown)==0;
    if(!registered) {
        release_io(cost);
        return (TcpResult){.fd=-1,.t_host_error=1};
    }
    int fd=socket(address->sa_family,SOCK_STREAM|SOCK_CLOEXEC|SOCK_NONBLOCK,0);
    int error=fd<0?errno:tcp_open(fd,address,length,end);
    if(!error && !remaining_ns(end)) error=ETIMEDOUT;
    if(error) {
        if(fd>=0) close(fd);
        release_io(cost);
        return tcp_failure(error,0);
    }
    release_io((IoCost){0});
    return (TcpResult){.fd=fd,.t_ok=1};
}

static TcpResult tcp_progress(int fd,ssize_t n,U *sent,U end) {
    if(n>0) *sent+=n;
    else if(!n) return (TcpResult){.t_count=*sent,.t_zero_progress=1};
    else if(errno==EAGAIN || errno==EWOULDBLOCK) {
        int error=tcp_wait(fd,end);
        if(error) return tcp_failure(error,*sent);
    } else if(errno!=EINTR) return tcp_failure(errno,*sent);
    return (TcpResult){.t_ok=1,.t_count=*sent};
}

static TcpResult tcp_complete(U sent,U end) {
    if(!remaining_ns(end)) return tcp_failure(ETIMEDOUT,sent);
    return (TcpResult){.t_ok=1,.t_count=sent};
}

static TcpResult tcp_send(int fd,const uint8_t *data,U size,U end) {
    U sent=0;
    while(sent<size) {
        if(!remaining_ns(end)) return tcp_failure(ETIMEDOUT,sent);
        ssize_t n=send(fd,data+sent,size-sent,MSG_NOSIGNAL);
        TcpResult progress=tcp_progress(fd,n,&sent,end);
        if(!progress.t_ok) return progress;
    }
    return tcp_complete(sent,end);
}

static TcpResult tcp_write(const TcpResult *peer,const uint8_t *data,U size,U end,IoCost cost) {
    if(peer->fd<0) return (TcpResult){.t_closed=1};
    if(!data) return (TcpResult){.t_invalid_data=1};
    if(!reserve_io(cost)) return (TcpResult){.t_size_limit=1};
    TcpResult result=tcp_send(peer->fd,data,size,end);
    release_io(cost);
    return result;
}

static TcpResult tcp_write_array(const TcpResult *peer,const uint8_t *data,U capacity,U start,U size,U end) {
    const uint8_t *range=start<=capacity && size<=capacity-start?data+start:NULL;
    return tcp_write(peer,range,size,end,(IoCost){.bytes=size});
}

#ifdef GILT_STREAM_STORE
#ifdef GILT_STREAM_MEMFD
static TcpResult tcp_send_file(int fd,StoreData *data,U start,U size,U end,U *fast) {
    U sent=0;
#ifndef GILT_DISABLE_SENDFILE
    while(sent<size) {
        if(!remaining_ns(end)) return tcp_failure(ETIMEDOUT,sent);
        off_t offset=start+sent;
        ssize_t n=sendfile(fd,data->fd,&offset,size-sent);
        if(n<0 && (errno==EINVAL || errno==ENOSYS || errno==EOPNOTSUPP)) break;
        TcpResult progress=tcp_progress(fd,n,&sent,end);
        if(!progress.t_ok) return progress;
        *fast=sent;
    }
#endif
    while(sent<size) {
        if(!remaining_ns(end)) return tcp_failure(ETIMEDOUT,sent);
        ssize_t n=store_read(data,start+sent,size-sent);
        if(n<0 && errno==EINTR) continue;
        if(n<=0) return (TcpResult){.t_count=sent,.t_host_error=1};
        TcpResult part=tcp_send(fd,data->bytes,n,end);
        sent+=part.t_count;
        if(!part.t_ok) {
            part.t_count=sent;
            return part;
        }
    }
    return tcp_complete(sent,end);
}
#endif
static TcpResult tcp_write_store(const TcpResult *peer,const Store *owner,U start,U size,U end) {
    if(peer->fd<0) return (TcpResult){.t_closed=1};
    if(!store_range(owner,start,size)) return (TcpResult){.t_invalid_data=1};
#ifdef GILT_STREAM_MEMFD
    if(owner->data->fd>=0) {
        if(!reserve_io((IoCost){0})) return (TcpResult){.t_size_limit=1};
        U fast=0;
        TcpResult result=tcp_send_file(peer->fd,owner->data,start,size,end,&fast);
        result.t_sendfile_count=fast;
        release_io((IoCost){0});
        return result;
    }
#endif
    return tcp_write(peer,owner->data->bytes+start,size,end,(IoCost){0});
}
#endif

static void tcp_track(TcpResult *peer) {
    if(peer->fd<0) return;
    peer->next=live_connections;
    live_connections=peer;
}

static TcpResult tcp_close(TcpResult *peer) {
    if(peer->fd<0) return (TcpResult){.t_closed=1};
    TcpResult **link=&live_connections;
    while(*link!=peer) link=&(*link)->next;
    *link=peer->next;
    int fd=peer->fd;
    peer->fd=-1;
    io_available.handles++;
    if(close(fd)) return tcp_failure(errno,0);
    return (TcpResult){.t_ok=1};
}

static void tcp_release(TcpResult *peer) {
    tcp_close(peer);
}

static void tcp_shutdown(void) {
    while(live_connections) tcp_release(live_connections);
}
