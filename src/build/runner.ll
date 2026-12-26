declare i32 @getchar()
declare i32 @printf(ptr, ...)
declare i32 @fflush(ptr)
declare void @exit(i32) noreturn
@format = private constant [4 x i8] c"%u\0A\00"

define internal i1 @space(i32 %c) {
  %blank = icmp eq i32 %c, 32
  %offset = sub i32 %c, 9
  %control = icmp ult i32 %offset, 5
  %yes = or i1 %blank, %control
  ret i1 %yes
}

define internal i32 @number() {
entry:
  br label %skip
skip:
  %first = call i32 @getchar()
  %white = call i1 @space(i32 %first)
  br i1 %white, label %skip, label %start
start:
  switch i32 %first, label %digit [i32 -1, label %end i32 43, label %plus]
end:
  ret i32 -1
plus:
  %after = call i32 @getchar()
  br label %digit
digit:
  %c = phi i32 [%first, %start], [%after, %plus], [%next, %read]
  %n = phi i32 [0, %start], [0, %plus], [%value, %read]
  %d = sub i32 %c, 48
  %invalid = icmp ugt i32 %d, 9
  %tens = mul i32 %n, 10
  %value = add i32 %tens, %d
  %large = icmp ugt i32 %value, 255
  %bad = or i1 %large, %invalid
  br i1 %bad, label %fail, label %read
read:
  %next = call i32 @getchar()
  %eof = icmp eq i32 %next, -1
  %separator = call i1 @space(i32 %next)
  %done = or i1 %eof, %separator
  br i1 %done, label %return, label %digit
return:
  ret i32 %value
fail:
  call void @exit(i32 4)
  unreachable
}

define i32 @main() {
entry:
  br label %loop
loop:
  %index = call i32 @number()
  switch i32 %index, label %invalid [i32 -1, label %finish i32 0, label %argument]
argument:
  %x = call i32 @number()
  %missing = icmp eq i32 %x, -1
  br i1 %missing, label %invalid, label %run
run:
  %result = call i32 @evaluate(i32 %x)
  %written = call i32 (ptr, ...) @printf(ptr @format, i32 %result)
  %error = icmp slt i32 %written, 0
  br i1 %error, label %failed, label %loop
failed:
  ret i32 1
invalid:
  ret i32 4
finish:
  %status = call i32 @fflush(ptr null)
  ret i32 %status
}
