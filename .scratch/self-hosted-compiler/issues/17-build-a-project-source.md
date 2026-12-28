# 17: Build a project source

**What to build:** Let users select one project program for publication after verifying the entire project.

**Requirements:** REQ-targets, REQ-trust, REQ-driver

**Blocked by:** 13: Verify a reviewed project; 15: Build a native executable

**Status:** ready-for-agent

- [ ] Build by exact project source ID and check recorded digests for the manifest, contracts, trusted examples and selected sources.
- [ ] Break an unselected source and confirm the project build fails without publication.
- [ ] Reject an unlisted source and changed trusted inputs. Restore the project and run the output.
