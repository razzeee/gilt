.intel_syntax noprefix
.text
sub rsp,40
xor ebx,ebx
token:
xor esi,esi
skip:
call [rip+getchar]
cmp eax,-1
jne space
test ebx,ebx
jne error
xor ecx,ecx
call [rip+exit]
space:
cmp eax,32
je skip
lea ecx,[rax-9]
cmp ecx,4
jbe skip
cmp eax,43
jne first
call [rip+getchar]
first:
sub eax,48
cmp eax,9
ja error
digit:
mov edi,eax
mov rax,rsi
mov ecx,10
mul rcx
jo error
add rax,rdi
jc error
mov rsi,rax
call [rip+getchar]
sub eax,48
cmp eax,9
jbe digit
add eax,48
cmp eax,-1
je dispatch
cmp eax,32
je dispatch
sub eax,9
cmp eax,4
ja error
dispatch:
xor ebx,1
jz answer
test rsi,rsi
jnz error
jmp token
answer:
cmp rsi,[rip+limit]
ja error
mov rdx,rsi
cmp byte ptr [rip+constant],0
cmovne rdx,[rip+value]
lea rcx,[rip+format]
call [rip+printf]
test eax,eax
jns token
error:
mov ecx,4
call [rip+exit]
.org 0x1048
getchar: .quad 0
printf: .quad 0
exit: .quad 0
.org 0x10c0
format: .quad 0
limit: .quad 0
constant: .quad 0
value: .quad 0
