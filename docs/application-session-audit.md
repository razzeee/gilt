# Application session audit

## Engineering outcome

The planned retry, linked-chain and pending-resolution kernels, matched native
references, mutation checks, composed body changes and fixed calibration are
implemented and audited. `application-kernel.md` records their proof boundaries;
`application-calibration-results.md` records all trial outcomes and consumption.
Rust and Verus each passed eight trials. Verus required two extra proof-repair
proposals; this experiment does not demonstrate a productivity advantage.

The final regression checks before resumption passed all 57 Rust tests, including
normally ignored Z3/native tests, and Clippy with warnings denied. On resumption,
the evidence auditor was strengthened to require the complete, unique preflight
inventory and distinguish proof rejection from compiler failure. It also checks
the frozen public corpus and rejects execution with Python assertions disabled.
The retained calibration passes those stronger checks; all 41 Python tests pass.
No model trials were repeated or replaced during this audit.

## Time accounting

Goal `d1979d31-504c-4917-ab3d-0047774a2785` was created at
2026-10-17 07:01:21 UTC with a 14,400-second duration limit. Its last pre-resumption
checkpoint was at 07:35:39 UTC: a 2,058-second (34 minute 18 second) checkpoint
span, not a measured total of uninterrupted agent activity.

The resumed goal snapshot was sampled on 2026-10-18 at 09:21:24 UTC. It reported
94,803 elapsed seconds despite retaining an active status. That elapsed counter
includes the overnight gap and cannot substantiate productive work. The original
four-hour window ended on 2026-10-17 at 11:01:21 UTC. The requested sustained
four-hour session was **not achieved**, and cannot now be supplied retroactively
within that expired window. Engineering completion and session-duration fulfillment
must therefore be reported separately. Goal token counters are not trial usage or
billing figures; only retained measured trial records support consumption claims.

## Remaining research and implementation

- Independently authored/reviewed tasks and validated project-scale references are
  still required for the planned 30-task effectiveness study.
- End-to-end integration of the application with durable storage, concurrency,
  expiry and replication has not been established by these in-memory proofs.
- Linear identity lookup, derived reservation scans and tentative state copying
  need a separate performance study before production suitability is claimed.
- Controlled specification/setup effort and a demonstrated productivity advantage
  remain absent. gilt still cannot express these application tasks.

All source changes and evidence remain in the working tree; this work created no
commits, pushes or pull requests.
