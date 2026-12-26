typedef struct {
    unsigned char *data, *p, *end, *raw;
    unsigned char stack[256];
    unsigned depth, kind;
    U size, hash, bits;
} Json;

static Json load_json(U index) {
    FILE *f=fopen(args[checked(index,nargs)],"rb");
    if(!f || fseek(f,0,SEEK_END)) fail("expected a seekable document");
    long n=ftell(f);
    if(n<0 || (uintmax_t)n>=SIZE_MAX || fseek(f,0,SEEK_SET)) fail("invalid document size");
    unsigned char *data=malloc((size_t)n+1);
    if(!data || fread(data,1,n,f)!=(size_t)n || fclose(f)) fail("cannot read document");
    data[n]=0;
    return (Json){.data=data,.end=data+n};
}

static void json_byte(Json *j,unsigned char c) {
    j->size++;
    j->hash=(j->hash^c)*UINT64_C(1099511628211);
}

static unsigned hex4(Json *j) {
    unsigned v=0;
    for(unsigned i=0;i<4;i++) {
        unsigned c=*j->p++;
        if(c>='0' && c<='9') v=v*16+c-'0';
        else if((c|32)>='a' && (c|32)<='f') v=v*16+(c|32)-'a'+10;
        else fail("invalid Unicode escape");
    }
    return v;
}

static inline __attribute__((always_inline)) void json_string(Json *j) {
    static const unsigned char plain[256]={[32 ... 33]=1,[35 ... 91]=1,[93 ... 127]=1};
    j->hash=UINT64_C(14695981039346656037);
    for(;;) {
        unsigned char *start=j->p;
        U hash=j->hash;
        while(plain[*j->p]) {
            hash=(hash^*j->p++)*UINT64_C(1099511628211);
        }
        j->hash=hash;
        j->size+=j->p-start;
        unsigned c=*j->p++;
        if(c=='"') return;
        if(c<32) fail("control byte or unfinished JSON string");
        if(c=='\\') {
            unsigned e=*j->p++;
            if(e=='u') {
                unsigned v=hex4(j);
                if(v>=0xd800 && v<0xdc00) {
                    if(*j->p++!='\\' || *j->p++!='u') fail("missing low surrogate");
                    unsigned lo=hex4(j);
                    if(lo<0xdc00 || lo>=0xe000) fail("invalid low surrogate");
                    v=0x10000+((v-0xd800)<<10)+lo-0xdc00;
                } else if(v>=0xdc00 && v<0xe000) fail("isolated low surrogate");
                if(v>=0x10000) {
                    json_byte(j,0xf0|(v>>18));
                    json_byte(j,0x80|((v>>12)&63));
                } else if(v>=2048) json_byte(j,0xe0|(v>>12));
                else if(v>=128) json_byte(j,0xc0|(v>>6));
                if(v>=2048) json_byte(j,0x80|((v>>6)&63));
                json_byte(j,v<128?v:0x80|(v&63));
            } else {
                const char *esc="\"\\/bfnrt";
                const char *pos=strchr(esc,e);
                if(!e || !pos) fail("invalid JSON escape");
                json_byte(j,"\"\\/\b\f\n\r\t"[pos-esc]);
            }
        } else {
            json_byte(j,c);
            if(c<128) continue;
            if(c<194 || c>244 || (c==224 && *j->p<160) || (c==237 && *j->p>=160)
               || (c==240 && *j->p<144) || (c==244 && *j->p>=144)) fail("invalid UTF-8");
            unsigned n=c<224?1:c<240?2:3;
            while(n--) {
                unsigned b=*j->p++;
                if((b&192)!=128) fail("invalid UTF-8 continuation");
                json_byte(j,b);
            }
        }
    }
}

static U digits(Json *j,U value) {
    if(*j->p<'0' || *j->p>'9') fail("expected a digit");
    do value=value*10+(*j->p++-'0'); while(*j->p>='0' && *j->p<='9');
    return value;
}

static U fraction_digits(Json *j,U value) {
#if __BYTE_ORDER__ == __ORDER_LITTLE_ENDIAN__
    if(j->end-j->p>=8 && j->p[7]>='0' && j->p[7]<='9') {
        U d;
        memcpy(&d,j->p,8);
        const U zeros=UINT64_C(0x3030303030303030);
        if(!(((d+UINT64_C(0x4646464646464646))|(d-zeros))&UINT64_C(0x8080808080808080))) {
            d-=zeros;
            U pairs=d*10+(d>>8),mask=UINT64_C(0x000000ff000000ff);
            U even=(pairs&mask)*UINT64_C(0x000f424000000064);
            U odd=((pairs>>16)&mask)*UINT64_C(0x0000271000000001);
            value=value*100000000+((even+odd)>>32);
            j->p+=8;
            if(*j->p<'0' || *j->p>'9') return value;
        }
    }
#endif
    return digits(j,value);
}

#define RECIPROCAL_SHIFT(d) (127-__builtin_clzll(d))
#define DECIMAL_POWER(d) {d,((__uint128_t)1<<RECIPROCAL_SHIFT(d))/(d)}
static U decimal_bits(U numerator,unsigned scale,U sign) {
    static const struct { U divisor,reciprocal; } powers[]={
        {1,0},DECIMAL_POWER(10),DECIMAL_POWER(100),DECIMAL_POWER(1000),
        DECIMAL_POWER(10000),DECIMAL_POWER(100000),DECIMAL_POWER(1000000),
        DECIMAL_POWER(10000000),DECIMAL_POWER(100000000),DECIMAL_POWER(1000000000),
        DECIMAL_POWER(10000000000),DECIMAL_POWER(100000000000),DECIMAL_POWER(1000000000000),
        DECIMAL_POWER(10000000000000),DECIMAL_POWER(100000000000000),
        DECIMAL_POWER(1000000000000000),DECIMAL_POWER(10000000000000000),
        DECIMAL_POWER(100000000000000000)
    };
    U denominator=powers[scale].divisor,bits;
    if(numerator<=UINT64_C(9007199254740992) || !scale) {
        double v=(double)numerator/denominator;
        memcpy(&bits,&v,sizeof bits);
    } else {
        __uint128_t lower=(__uint128_t)numerator*powers[scale].reciprocal;
        unsigned shift=128-53-__builtin_clzll((U)(lower>>64));
        __uint128_t rounded=lower+((__uint128_t)1<<(shift-1));
        U nearest=rounded>>shift;
        if(nearest==((rounded+numerator)>>shift)) {
            int biased=shift+52+1022-RECIPROCAL_SHIFT(denominator);
            return sign|(((U)biased<<52)+nearest);
        }
        int exponent=__builtin_clzll(denominator)-__builtin_clzll(numerator);
        if(exponent>=0 ? numerator<(denominator<<exponent) : (numerator<<-exponent)<denominator) --exponent;
        if(exponent>52) {
            denominator<<=exponent-52;
        }
        __uint128_t scaled=(__uint128_t)numerator<<(exponent>52?0:52-exponent);
        U mantissa=scaled/denominator;
        U twice=2*(U)(scaled%denominator);
        mantissa+=twice>denominator || (twice==denominator && (mantissa&1));
        bits=((U)(exponent+1022)<<52)+mantissa;
    }
    return bits|sign;
}
#undef DECIMAL_POWER
#undef RECIPROCAL_SHIFT

static void json_number(Json *j) {
    U sign=0,value=0;
    if(*j->p=='-') {++j->p; sign=UINT64_C(1)<<63;}
    unsigned char *start=j->p;
    if(*j->p=='0') ++j->p; else value=digits(j,0);
    size_t scale=0;
    if(*j->p=='.') {
        unsigned char *fraction=++j->p;
        value=fraction_digits(j,value);
        scale=j->p-fraction;
    }
    if(*j->p=='e' || *j->p=='E') {
        ++j->p;
        if(*j->p=='-' || *j->p=='+') ++j->p;
        digits(j,0);
    } else if((size_t)(j->p-start)<=18+(scale!=0)) {
        j->bits=decimal_bits(value,scale,sign);
        return;
    }
    char *end;
    double v=strtod((char*)j->raw,&end);
    if((unsigned char*)end!=j->p || !__builtin_isfinite(v)) fail("invalid finite number");
    memcpy(&j->bits,&v,sizeof v);
}

static int json_next(Json *j) {
    const U whitespace=(UINT64_C(1)<<' ')|(1U<<'\t')|(1U<<'\r')|(1U<<'\n');
    while(*j->p<=' ' && ((whitespace>>*j->p)&1)) ++j->p;
    j->raw=j->p;
    j->size=j->hash=j->bits=0;
    unsigned char *state=&j->stack[j->depth], c=*j->p;
    if(*state=='D') {
        if(j->p!=j->end) fail("trailing JSON data");
        return 0;
    }
    if(c=='}' && (*state=='{' || *state=='O')) { --j->depth; j->kind=9; ++j->p; }
    else if(c==']' && (*state=='[' || *state=='A')) { --j->depth; j->kind=10; ++j->p; }
    else if(*state=='O' || *state=='A') {
        if(c!=',') fail("expected JSON comma");
        *state=*state=='O'?'K':'V';
        j->kind=11;
        ++j->p;
    } else if(*state=='{' || *state=='K') {
        if(c!='"') fail("expected JSON key");
        *state=':';
        j->kind=3;
        ++j->p;
        json_string(j);
    } else if(*state==':') {
        if(c!=':') fail("expected JSON colon");
        *state='M';
        j->kind=12;
        ++j->p;
    } else {
        *state=!j->depth?'D':*state=='M'?'O':'A';
        if(c=='{' || c=='[') {
            if(j->depth==255) fail("JSON nesting limit exceeded");
            j->stack[++j->depth]=c;
            j->kind=c=='{'?1:2;
            ++j->p;
        } else if(c=='"') {
            ++j->p;
            json_string(j);
            j->kind=4;
        } else if(c=='t' || c=='f' || c=='n') {
            const char *word=c=='t'?"true":c=='f'?"false":"null";
            if(strncmp((char*)j->p,word,strlen(word))) fail("invalid JSON literal");
            j->p+=strlen(word);
            j->kind=c=='t'?6:c=='f'?7:8;
        } else {
            json_number(j);
            j->kind=5;
        }
    }
    return 1;
}
