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
#include <fts.h>
#define line_number(i) line_no
#include <unistd.h>
#ifdef __SSE2__
#include <emmintrin.h>
#endif
static char *line, *buffer;
static size_t capacity, width, start, end;
static U length;
static FTS *walk(U i) {
    char *roots[]={args[checked(i,nargs)],NULL};
    FTS *tree=fts_open(roots,FTS_PHYSICAL|FTS_NOCHDIR,NULL);
    if(!tree) fail("cannot traverse input");
    return tree;
}
static FTSENT *regular(FTS *tree) {
    for(;;) {
        errno=0;
        FTSENT *f=fts_read(tree);
        if(!f) { if(errno) fail("directory read failed"); return NULL; }
        if(f->fts_info==FTS_F) return f;
        if(f->fts_info==FTS_DNR || f->fts_info==FTS_ERR || f->fts_info==FTS_NS) fail("unreadable path");
    }
}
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
static pcre2_code *pattern;
static pcre2_match_data *data;
static U previous;
static const char *literal;
static int bulk;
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
        bulk=*s && line_local(s);
        if(!literal) {
            pattern=pcre2_compile((PCRE2_SPTR)s,PCRE2_ZERO_TERMINATED,
                                  PCRE2_NEVER_UTF,&error,&offset,NULL);
            if(!pattern) fail("invalid regular expression");
            uint32_t minimum=0,newline=0;
            pcre2_pattern_info(pattern,PCRE2_INFO_MINLENGTH,&minimum);
            pcre2_pattern_info(pattern,PCRE2_INFO_NEWLINE,&newline);
            bulk=bulk && minimum && newline==PCRE2_NEWLINE_LF;
            pcre2_jit_compile(pattern,PCRE2_JIT_COMPLETE);
            data=pcre2_match_data_create(1,NULL);
            if(!data) fail("out of memory");
        }
    }
}
static U match_offset(void) {
    if(literal) return *literal ? find(0,literal) : 0;
    int rc=pcre2_match(pattern,(PCRE2_SPTR)line,length,0,0,data,NULL);
    if(rc<0 && rc!=PCRE2_ERROR_NOMATCH) fail("regex matching failed");
    return rc<0 ? length+1 : pcre2_get_ovector_pointer(data)[0];
}
static U matches(U index) {
    prepare(index);
    if(literal) return !*literal || find(0,literal)<length;
    return match_offset()<=length;
}
static U count_lf(const char *s,size_t n) {
    U total=0;
#ifdef __SSE2__
    while(n>=16) {
        __m128i block=_mm_loadu_si128((const __m128i*)s);
        total+=__builtin_popcount(_mm_movemask_epi8(_mm_cmpeq_epi8(block,_mm_set1_epi8('\n'))));
        s+=16;
        n-=16;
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
static inline __attribute__((always_inline)) U find(U i,const char *s) {
    if(i>=length) return length;
    size_t n=strlen(s);
    if(!n) return i;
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
int main(int argc,char **argv) {
    args=argv;
    nargs=argc;
