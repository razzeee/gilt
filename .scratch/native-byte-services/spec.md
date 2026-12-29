# Send prepared bytes from a native gilt application

The first application sends a static PNG to a Pixelflut server in one
process. The standard library provides outbound TCP and reusable byte
buffers. External packages decode PNGs and encode Pixelflut commands.
The application chooses the destination, placement and number of passes.

Start with the Cargo compiler's Linux native C runtime. Keep the existing
Python client for hostnames, other image formats and performance comparisons.
The [local package specification](packages.md) defines the contracts for
tickets 05 and 06. Both specifications share this ticket list and requirement
index so the tracker can check every dependency.

## Requirements

- [REQ-host] Record imports, required services, dependencies and limits in build and review evidence. Reject unsupported targets, proof modes, task tracing and compiler paths before publication. Preserve the HTTP destination policy.
- [REQ-life] Account for live handles, allocations and pending transfers under existing budgets. Reject invalid ownership and ranges. Release resources on failure, early exit and normal close. Keep unused dependencies out of unrelated builds.
- [REQ-tcp] Connect to a caller supplied numeric IPv4 or IPv6 address and port over explicit plaintext TCP. Support writes and close. Apply a monotonic deadline per connect or write operation. Report typed failures with the exact prefix accepted locally. Never reconnect automatically.
- [REQ-store] Provide bounded append operations for byte ranges, unsigned decimal integers and lowercase hexadecimal bytes. Preserve the previous contents on failure. Allow reading the sealed contents, reject mutation after sealing and release the storage explicitly.
- [REQ-replay] Send sealed ranges repeatedly without rebuilding or copying a whole frame. Start each call at its requested offset. Preserve the original deadline and progress across short writes.
- [REQ-transfer] Support a bounded memory file with buffered appends and Linux sendfile. Provide a buffered fallback with identical range, error and deadline semantics.
- [REQ-package] Resolve explicitly declared local gilt dependencies offline. Record reproducible identities and detect changes to reviewed inputs as specified in the local package specification.
- [REQ-native] Permit a trusted external package to call a declared native dependency through the restricted interface in the local package specification.
- [REQ-png] Decode bounded static PNG input with optional libpng in an external package. Expose dimensions and sequential blocks of straight RGBA8 pixels. Distinguish invalid data, unsupported encodings and exceeded limits.
- [REQ-protocol] Encode rectangular RGBA input into a sealed Pixelflut frame in a reusable gilt package. Validate dimensions, coordinates and input length. Preserve straight alpha for partially transparent pixels.
- [REQ-client] Validate the entire image and seal its commands before connecting. Skip empty frames. Support offsets, finite and continuous passes on one connection without Python at runtime.
- [REQ-evidence] Test against independent bytes and a loopback receiver. Measure cold preparation, repeated sends, peak memory and CPU separately. Document supported configurations, limitations and runtime checks.

## Acceptance boundary

Each ticket includes its own tests and user documentation. For new runtime
services, check the production and installed compiler paths, including
explicit diagnostics where unsupported. Keep host calls outside pure proofs.
Local socket acceptance says nothing about whether a server drew a pixel.
DNS, TLS, inbound sockets, animation and image resizing are outside this work.
