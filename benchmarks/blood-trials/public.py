import ctypes
import sys

lib = ctypes.CDLL(sys.argv[1])
lib.search.argtypes = [ctypes.c_uint8] * 5
lib.search.restype = ctypes.c_uint8
failed = int(sys.argv[2] == "pending")
for active, epoch, ticket, retry in [(0,1,1,0), (1,1,1,0), (1,2,1,0), (1,2,2,1)]:
    expected = active and (epoch != ticket or retry if failed else epoch == ticket)
    row = (active, epoch, ticket, retry, failed)
    if lib.search(*row) != expected or lib.blood_last_trap_code():
        print(row, "expected", int(expected))
        sys.exit(1)
