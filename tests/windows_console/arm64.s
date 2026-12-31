.text
mov x22,10
entry:
mov x20,0
number:
mov x19,0
mov x21,0
read:
ldr x16,getchar
blr x16
cmn w0,1
b.eq delimiter
cmp w0,32
b.eq delimiter
cmp w0,9
b.lo error
cmp w0,13
b.ls delimiter
cmp w0,43
b.ne digit
cbnz x21,error
mov x21,1
b read
digit:
sub w0,w0,48
cmp w0,9
b.hi error
umulh x1,x19,x22
cbnz x1,error
mul x19,x19,x22
adds x19,x19,x0
b.cs error
mov x21,2
b read
delimiter:
cmp x21,1
b.eq error
b.hi dispatch
cmn w0,1
b.ne read
cbnz x20,error
mov w0,0
ldr x16,exit
blr x16
error:
mov w0,4
ldr x16,exit
blr x16
dispatch:
cbnz x20,answer
cbnz x19,error
mov x20,1
b number
answer:
ldr x2,limit
cmp x19,x2
b.hi error
ldr x2,constant
ldr x1,value
cmp x2,0
csel x1,x19,x1,eq
adr x0,format
ldr x16,printf
blr x16
cmp w0,0
b.ge entry
b error
.org 0x1048
getchar: .quad 0
printf: .quad 0
exit: .quad 0
.org 0x10c0
format: .quad 0
limit: .quad 0
constant: .quad 0
value: .quad 0
