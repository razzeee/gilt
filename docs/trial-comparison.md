# Compare both installed trial stages

Use a trusted checkout at the full candidate commit. Verify the signed
GNU/Linux x86-64 archive and its adjacent `.json` manifest before constructing
the stages. Keep the historical [production binary and digest](development.md#compare-an-installed-stage)
separate from the candidate's `gilt`.

The trusted build job must record which backend produced each stage from
that archive. After relocation, have the job write a JSON receipt with:

- `host` set to `x86_64-unknown-linux-gnu`, `revision` set to the candidate
  commit, and `archive_sha256` and `manifest_sha256` for the verified files.
- `stages` with keys `c` and `direct`. Each value contains `backend` equal
  to its key, `driver` with the resolved absolute path to `gilt-driver`,
  and `stage_sha256` from `installed_builds.stage_digest(driver.parent)`
  where `driver` is a Python `Path`.

Obtain the receipt digest independently from that job. A digest computed
from the installations under test cannot establish which route built them.
Keep the archive, manifest, receipt and both installations in private
directories. Use a new output directory.

```sh
python3 scripts/trial_comparison.py "$ARCHIVE" --revision "$REVISION" \
  --reference "$GILT_REFERENCE" --sha256 "$PRODUCTION_SHA256" \
  --receipt "$RECEIPT" --receipt-sha256 "$RECEIPT_SHA256" --out "$REPORTS"
```

The runner checks the pin, candidate and stages before creating the output
directory and after each comparison. It runs `--require shell_retirement
--builds` on both routes. Keep `c.json`, `direct.json` and `comparisons.json`
together. The last file binds the two report digests to the candidate,
reference and receipt. It lists `shell_retirement` and `default_promotion`
blockers separately.

Exit 0 means both shell retirement checks passed. Exit 1 means at least
one still has gaps. Exit 2 means the inputs or reports failed validation.
Keep partial reports for diagnosis. The summary cannot replace the
[release job record](linux-default.md#inspect-local-evidence), establish
clean-host status or approve a switch.
