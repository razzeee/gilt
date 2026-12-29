# 05: Consume a local gilt package

**What to build:** Build and run an application that imports a public function from a separately maintained local gilt package without network access.

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

**Requirements:** REQ-package, REQ-host

- [ ] Check, build and run a consumer with a transitive dependency. Repeat after moving the tree and compare graph identities and results.
- [ ] Diagnose missing, duplicate, private, cyclic and undeclared dependencies at the responsible declaration. Keep existing projects working.
- [ ] Change a transitive source and confirm checks invalidate and the prior review rejects the build. Preserve the earlier artifact and reviewed inputs. Run no package scripts.
