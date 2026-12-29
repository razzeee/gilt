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
    if(!curl ||
       curl_easy_setopt(curl,CURLOPT_URL,args[index]) ||
       curl_easy_setopt(curl,CURLOPT_PROXY,"") ||
       curl_easy_setopt(curl,CURLOPT_FOLLOWLOCATION,0L) ||
       curl_easy_setopt(curl,CURLOPT_SSL_VERIFYPEER,1L) ||
       curl_easy_setopt(curl,CURLOPT_SSL_VERIFYHOST,2L) ||
       curl_easy_setopt(curl,CURLOPT_HTTP_VERSION,(long)CURL_HTTP_VERSION_1_1) ||
       curl_easy_setopt(curl,CURLOPT_ACCEPT_ENCODING,"gzip") ||
       curl_easy_setopt(curl,CURLOPT_CONNECTTIMEOUT_MS,(long)connect_ms) ||
       curl_easy_setopt(curl,CURLOPT_HEADERFUNCTION,http_header) ||
       curl_easy_setopt(curl,CURLOPT_HEADERDATA,&request) ||
       curl_easy_setopt(curl,CURLOPT_WRITEFUNCTION,http_body) ||
       curl_easy_setopt(curl,CURLOPT_WRITEDATA,&request)) {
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
