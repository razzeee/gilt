declare i32 @getchar()
declare i32 @ferror(ptr)
declare i32 @printf(ptr, ...)
declare i32 @fflush(ptr)
declare void @exit(i32) noreturn
@format = private constant [6 x i8] c"%llu\0A\00"

define internal i1 @space(i32 %c) {
  %blank = icmp eq i32 %c, 32
  %offset = sub i32 %c, 9
  %control = icmp ult i32 %offset, 5
  %yes = or i1 %blank, %control
  ret i1 %yes
}

define internal i128 @number() {
entry:
  br label %skip
skip:
  %first = call i32 @getchar()
  %white = call i1 @space(i32 %first)
  br i1 %white, label %skip, label %start
start:
  switch i32 %first, label %digit [i32 -1, label %end i32 43, label %plus]
end:
  ret i128 -1
plus:
  %after = call i32 @getchar()
  br label %digit
digit:
  %c = phi i32 [%first, %start], [%after, %plus], [%next, %read]
  %n = phi i128 [0, %start], [0, %plus], [%value, %read]
  %d = sub i32 %c, 48
  %invalid = icmp ugt i32 %d, 9
  %wide = zext i32 %d to i128
  %tens = mul i128 %n, 10
  %value = add i128 %tens, %wide
  %large = icmp ugt i128 %value, 18446744073709551615
  %bad = or i1 %large, %invalid
  br i1 %bad, label %fail, label %read
read:
  %next = call i32 @getchar()
  %eof = icmp eq i32 %next, -1
  %separator = call i1 @space(i32 %next)
  %done = or i1 %eof, %separator
  br i1 %done, label %return, label %digit
return:
  ret i128 %value
fail:
  call void @exit(i32 4)
  unreachable
}

define internal i64 @argument(i128 %max) {
  %x = call i128 @number()
  %bad = icmp ugt i128 %x, %max
  br i1 %bad, label %invalid, label %valid
invalid:
  call void @exit(i32 4)
  unreachable
valid:
  %value = trunc i128 %x to i64
  ret i64 %value
}
