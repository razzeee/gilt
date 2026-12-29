@signed = private constant [6 x i8] c"%lld\0A\00"

define internal i64 @signed_argument(i128 %max) {
entry:
  br label %skip
skip:
  %first = call i32 @getchar()
  %white = call i1 @space(i32 %first)
  br i1 %white, label %skip, label %start
start:
  %negative = icmp eq i32 %first, 45
  %extra = zext i1 %negative to i128
  %limit = add i128 %max, %extra
  switch i32 %first, label %digit [i32 43, label %sign i32 45, label %sign]
sign:
  %after = call i32 @getchar()
  br label %digit
digit:
  %c = phi i32 [%first, %start], [%after, %sign], [%next, %read]
  %n = phi i128 [0, %start], [0, %sign], [%value, %read]
  %d = sub i32 %c, 48
  %invalid = icmp ugt i32 %d, 9
  %wide = zext i32 %d to i128
  %tens = mul i128 %n, 10
  %value = add i128 %tens, %wide
  %large = icmp ugt i128 %value, %limit
  %bad = or i1 %large, %invalid
  br i1 %bad, label %fail, label %read
read:
  %next = call i32 @getchar()
  %eof = icmp eq i32 %next, -1
  %separator = call i1 @space(i32 %next)
  %done = or i1 %eof, %separator
  br i1 %done, label %return, label %digit
return:
  %negated = sub i128 0, %value
  %result = select i1 %negative, i128 %negated, i128 %value
  %bits = trunc i128 %result to i64
  ret i64 %bits
fail:
  call void @exit(i32 4)
  unreachable
}
