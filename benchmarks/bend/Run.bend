import Base
import ./Policy.bend as P

def sample(+i: U32) -> U32:
  Bool.pick(U32, U32.is_eq(i, 2), 7, Bool.pick(U32, U32.is_eq(i, 3), 128, Bool.pick(U32, U32.is_eq(i, 4), 255, i)))

def event(+i: U32) -> U32:
  Bool.pick(U32, U32.is_eq(i, 5), 255, i)

def digit(i: U32, d: U32, m: U32) -> U32:
  U32.mod(U32.div(i, d), m)

def row(+i: U32) -> U32:
  +e = sample(digit(i, 3000, 5))
  +a = U32.is_eq(digit(i, 1500, 2), 1)
  +p = sample(digit(i, 300, 5))
  +k = event(digit(i, 50, 6))
  +t = sample(digit(i, 10, 5))
  +v = sample(digit(i, 2, 5))
  +r = U32.is_eq(digit(i, 1, 2), 1)
  x = P.epoch_out(e, a, p, k, t, v, r)
  y = P.active_out(e, a, p, k, t, v, r)
  z = P.payload_out(e, a, p, k, t, v, r)
  (x * 512 + Bool.to_u32(y) * 256 + z : U32)

def rows(n: Nat, +i: U32) -> List<U32>:
  match n:
    case 0n:
      []
    case 1n+p:
      row(i) <> rows(p, (i + 1 : U32))

def main() -> List<U32>:
  rows(15000n, 0)
