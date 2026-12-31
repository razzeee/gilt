    sub sp, sp, #16
    mov x6, #10
entry:
    mov x5, #0
number:
    mov x3, #0
    mov x4, #0
read:
    mov x1, sp
    mov x2, #1
    mov x0, #0
    mov x8, #63
    svc #0
    cmp x0, #1
    b.hi error
    b.lo delimiter
    ldrb w7, [sp]
    cmp x7, #32
    b.eq delimiter
    cmp x7, #9
    b.lo error
    cmp x7, #13
    b.ls delimiter
    cmp x7, #43
    b.ne digit
    cbnz x4, error
    mov x4, #1
    b read
digit:
    sub x7, x7, #48
    cmp x7, #9
    b.hi error
    madd x3, x3, x6, x7
    cmp x3, #255
    b.hi error
    mov x4, #2
    b read
delimiter:
    cmp x4, #1
    b.eq error
    b.hi dispatch
    cbnz x0, read
    cbnz x5, error
    mov x0, #0
    mov x8, #93
    svc #0
error:
    mov x0, #4
    mov x8, #93
    svc #0
dispatch:
    cbnz x5, answer
    cbnz x3, error
    mov x5, #1
    b number
answer:
    mov x10, x3
    mov x3, #255
    str x3, [sp, #-16]!
    mov x3, x10
    ldr x11, [sp], #16
    sub x3, x11, x3
    cmp x3, #255
    b.hi error
    str x3, [sp, #-16]!
    mov x3, #2
    ldr x11, [sp], #16
    cmp x3, #0
    b.eq error
    udiv x3, x11, x3
    str x3, [sp, #-16]!
    mov x3, #2
    ldr x11, [sp], #16
    mul x3, x11, x3
    cmp x3, #255
    b.hi error
    str x3, [sp, #-16]!
    mov x3, x10
    str x3, [sp, #-16]!
    mov x3, #2
    ldr x11, [sp], #16
    cmp x3, #0
    b.eq error
    udiv x9, x11, x3
    msub x3, x9, x3, x11
    ldr x11, [sp], #16
    add x3, x11, x3
    cmp x3, #255
    b.hi error
    add x1, sp, #15
    strb w6, [x1]
    mov x2, #1
decimal:
    udiv x9, x3, x6
    msub x7, x9, x6, x3
    add x7, x7, #48
    strb w7, [x1, #-1]!
    add x2, x2, #1
    mov x3, x9
    cbnz x3, decimal
    mov x0, #1
    mov x8, #64
    svc #0
    cmp x0, x2
    b.ne error
    b entry
