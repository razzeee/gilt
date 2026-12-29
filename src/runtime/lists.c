typedef struct {
    uint8_t **data;
    U *length, *capacity, limit;
    uint8_t *next;
    U count;
} ListRow;

static int read_unsigned(U *value,unsigned width) {
    *value=0;
    for(unsigned i=0;i<width;i++) {
        int byte=getchar();
        if(byte==EOF) return 0;
        *value|=(U)byte<<(8*i);
    }
    return 1;
}

static int read_lists(const char *header,const uint8_t *widths,U stride,
                      ListRow *rows,size_t n,U *remaining) {
    for(;*header;header++)
        if(getchar()!=(unsigned char)*header) return 0;
    U count, available=*remaining;
    if(!read_unsigned(&count,8) || count!=n) return 0;
    for(size_t i=0;i<n;i++) {
        ListRow *r=&rows[i];
        if(!read_unsigned(&r->count,8) || r->count>r->limit ||
           r->count>SIZE_MAX/stride || r->count>available/stride) return 0;
        available-=r->count*stride;
    }
    for(size_t i=0;i<n;i++) {
        ListRow *r=&rows[i];
        if(!r->count) continue;
        r->next=calloc(r->count,stride);
        if(!r->next) goto refused;
        for(U j=0;j<r->count;j++) {
            uint8_t *dest=r->next+j*stride;
            for(U k=0,offset=0;offset<stride;k++) {
                U value;
                if(!read_unsigned(&value,widths[k])) goto refused;
                if(widths[k]==1) dest[offset]=value;
                else memcpy(dest+offset,&value,8);
                offset+=widths[k];
            }
        }
    }
    if(getchar()!=EOF || ferror(stdin)) goto refused;
    for(size_t i=0;i<n;i++) {
        ListRow *r=&rows[i];
        free(*r->data);
        available+=*r->capacity;
        *r->data=r->next;
        *r->length=r->count;
        *r->capacity=r->count*stride;
    }
    *remaining=available;
    return 1;
refused:
    for(size_t i=0;i<n;i++) free(rows[i].next);
    return 0;
}

static void write_unsigned(FILE *sink,U value,unsigned width) {
    for(unsigned i=0;i<width;i++)
        if(fputc((uint8_t)(value>>(8*i)),sink)==EOF) fail("write failed");
}

static void write_lists(const char *header,const uint8_t *widths,U stride,
                        const ListRow *rows,size_t n,FILE *sink) {
    if(fputs(header,sink)==EOF) fail("write failed");
    write_unsigned(sink,n,8);
    for(size_t i=0;i<n;i++) write_unsigned(sink,*rows[i].length,8);
    for(size_t i=0;i<n;i++) {
        for(U j=0;j<*rows[i].length;j++) {
            const uint8_t *item=*rows[i].data+j*stride;
            for(U k=0,offset=0;offset<stride;k++) {
                write_unsigned(sink,list_field(item,offset,widths[k]),widths[k]);
                offset+=widths[k];
            }
        }
    }
}
