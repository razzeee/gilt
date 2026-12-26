import Base
import ./LAWS.bend as Laws

law swap:
  for +b: Bool
  for +x: U32
  for +y: U32
  {Bool.pick(U32, Bool.not(b), y, x) == Bool.pick(U32, b, x, y) : U32}

def swap(b, x, y):
  match b:
    case True{}:
      {==}
    case False{}:
      {==}

def Laws.epoch_out(epoch, active, payload, kind, ticket, value, retry):
  swap(U32.is_eq(kind, 0), ticket, epoch)

def Laws.active_out(epoch, active, payload, kind, ticket, value, retry):
  {==}

def Laws.payload_out(epoch, active, payload, kind, ticket, value, retry):
  {==}
