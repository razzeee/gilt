# 05: Consume a local gilt package

**What to build:** Build and run an application that imports a public function from a separately maintained local gilt package without network access.

**Blocked by:** None (can start immediately)

**Status:** done

**Requirements:** REQ-package, REQ-host

- [x] Check, build and run a consumer with a transitive dependency. Repeat after moving the tree and compare graph identities and results.
- [x] Diagnose missing, duplicate, private, cyclic and undeclared dependencies at the responsible declaration. Keep existing projects working.
- [x] Change a transitive source and confirm checks invalidate and the prior review rejects the build. Preserve the earlier artifact and reviewed inputs. Run no package scripts.
