# Blood on native Linux and WebAssembly

I compiled [one policy implementation](../benchmarks/blood/main.blood) with
[Blood 0.0.21](https://github.com/anomalyco/blood/releases/tag/v0.0.21).
Python called the Linux x86-64 shared library. Node instantiated the
`wasm32-unknown` module without imports and passed 64-bit integers as BigInt.
This tests the browser-compatible module. Browser rendering, network requests
and the [JavaScript UI host](https://github.com/anomalyco/blood/tree/3e3f76c1e9ff9e3f3b18a0621c4cfa2c085b8d62/pkg/ui/web)
remain untested.

| Check | Linux | WebAssembly |
|---|---:|---:|
| Publish a successful search | 262,144/262,144 | 262,144/262,144 |
| Keep a failed search pending | 262,144/262,144 | 262,144/262,144 |
| Transfer balance pairs | 250/250 | 250/250 |

The [search rules](frontend-search-matrix.md) use two byte-sized tickets and
two flags. I enumerated all values with flags restricted to zero and one.
The [transfer check](native-transfer-maintenance.md) uses five values for each
amount or balance, both authorization decisions and two output calls per case.
It checks the resulting balances only. It cannot distinguish an accepted
zero transfer from a rejected one.

In a separate build I added `&& ticket != 7` to both search decisions and
removed the recipient capacity check. Both targets compiled. Both suppressed
a matching success at epoch 7 and cleared a pending request at epoch 1 on a
stale failure for ticket 7. Both returned sender balance 0 instead of 1 for
an authorized transfer of 1 to a full recipient. These are seeded defects.
The ordinary build had no protected contract or model.

Blood's [verify library](https://github.com/anomalyco/blood/tree/3e3f76c1e9ff9e3f3b18a0621c4cfa2c085b8d62/pkg/verify)
can explore finite models, replay implementation transitions and check
liveness under stated fairness assumptions. It distinguishes completed proofs,
bounded searches and sampled tests. I used independent execution checks here.
The next useful comparison is to run cancellation, retry and stale completions
through a real controller, then measure the work to connect it to that model.
The [maintenance follow-up](blood-maintenance.md) covers agent trials and the
verification library.

## Reproduce

With the [target prerequisites](https://github.com/anomalyco/blood/blob/v0.0.21/docs/targets.md)
installed, run in `benchmarks/blood` and choose a fresh output directory:

```sh
out=$(mktemp -d)
blood build policies --emit cdylib -o "$out/native.so"
blood build policies --emit cdylib --target wasm32-unknown -o "$out/policies.wasm"
python3 check.py "$out"
```
