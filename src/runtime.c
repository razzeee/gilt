#define _GNU_SOURCE
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <errno.h>
typedef uint64_t U;
static char **args;
static U nargs;
static _Noreturn void fail(const char *msg) { fprintf(stderr,"gilt: %s\n",msg); exit(2); }
static U checked(U i,U n) { if(i>=n) fail("index out of range"); return i; }
static U nonzero(U n) { if(!n) fail("division by zero"); return n; }
static U add(U a,U b) { U r; if(__builtin_add_overflow(a,b,&r)) fail("overflow"); return r; }
static U sub(U a,U b) { if(a<b) fail("underflow"); return a-b; }
static U mul(U a,U b) { U r; if(__builtin_mul_overflow(a,b,&r)) fail("overflow"); return r; }
static U arg_is(U i,const char *s) { return !strcmp(args[checked(i,nargs)],s); }
static U arg(U i) {
    char *s=args[checked(i,nargs)], *end;
    errno=0;
    U n=strtoull(s,&end,10);
    if(errno || *s<'0' || *s>'9' || *end) fail("expected unsigned argument");
    return n;
}
#ifdef GILT_FILES
#include <fcntl.h>
#include <unistd.h>
#ifdef __SSE2__
#include <emmintrin.h>
#endif
static char *line, *buffer;
static size_t capacity, width, start, end;
static U length;
static int open_input(U i) {
    int fd=open(args[checked(i,nargs)],O_RDONLY);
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
static inline __attribute__((always_inline)) U find(U i,const char *s) {
    if(i>=length) return length;
    size_t n=strlen(s);
    if(!n) return i;
    if(n>8 || n==1) {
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
int main(int argc,char **argv) {
    args=argv;
    nargs=argc;
