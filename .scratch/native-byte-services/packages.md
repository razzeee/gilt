# Local packages and restricted native dependencies

An application author can consume a separately maintained gilt package
offline. A package author can wrap a trusted native library without giving
every application access to arbitrary C calls. The package system must work
for an ordinary gilt dependency before the first native binding ships.

## Local dependency resolution

REQ-package is delivered by ticket 05. A consumer explicitly names each
direct dependency and its local root relative to the declaring manifest.
Resolve imports against declared names and public exports. Reject undeclared
imports, duplicate names, cycles and missing sources with the dependency
chain and offending declaration. Preserve the behavior of existing projects
without dependencies.

Record a deterministic dependency graph with package identities, declared
interfaces and source digests. Relocating the same project tree must preserve
its identity. Changing a transitive dependency must invalidate affected checks
and fail a build against the old review. Never update reviewed inputs during
a build. Resolution must neither fetch code nor run package scripts.

## Native package boundary

REQ-native is delivered by ticket 06. Allow only explicit, reviewed bindings
to named libraries in trusted packages. Start with fixed-width unsigned
scalars, borrowed byte ranges, opaque owned handles and typed status results.
The runtime checks lengths, output capacity and handle lifetime. A borrowed
range expires when the call returns. Close live handles on failure and exit.

The package declares the supported target, required host services, library
identity, adapter identity and callable signatures. Include these in review
evidence. Fail before publication when a dependency is missing, incompatible
or changed under review. Programs that omit the package need no native
dependency. Reject raw pointers in gilt, arbitrary symbol lookup, variadic
calls, callbacks and user supplied compiler or linker commands.

The adapter and native library run with the process's privileges. They are
trusted code. The checked interface cannot establish their memory safety or
prove that they obey declared effects. Keep these calls out of pure code
and verified execution. Test a small fixture library independently of PNG.

## Scope

The first consumers are a gilt protocol encoder and an external libpng
adapter. No registry, downloads, version solver, general foreign function
interface or PNG-specific compiler behavior is required.
