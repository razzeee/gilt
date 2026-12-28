# 15: Compile the bootstrap compiler directly

**What to build:** Use an installed stage to build the imperative compiler without external native tools. Run the result on its own source and compare generated C with the reviewed seed.

**Blocked by:** 14: Read compiler inputs without a C runtime

**Status:** done

- [x] The installed stage builds the imperative compiler without external native build tools.
- [x] The resulting compiler translates its own source to bytes identical to the reviewed seed.
