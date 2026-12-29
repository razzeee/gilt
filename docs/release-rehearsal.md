# Local release rehearsal

Run the rehearsal from the checkout:

```sh
python3 -m unittest discover -s scripts -p test_release_rehearsal.py
```

The tests create two synthetic payloads in a private temporary directory.
They use test identities and simulated evidence. The support list omits the
unavailable host. A separate test approval pins the SHA-256 digest of each
release manifest. The reader checks that digest before trusting the file
list, then checks every downloaded file against the list.

To withdraw `test-1`, the fixture writes the reason once in `test-1.withdrawn`
beside the version directory. The reader refuses that version. Its files
remain intact for inspection. The correction needs a new directory, `test-2`,
with its own evidence and approval. The tests remove the temporary directory
when they finish.

The rehearsal cannot qualify a compiler archive or authorize distribution.
Real distribution still needs [GPLv3 Corresponding Source and human
review of the shipped grants and notices](../README.md#package-the-linux-compiler),
an independent clean build comparison on a separate host, and passing
package, host and upgrade checks for the actual candidate. A release also
needs authenticated provenance and separate authorization for the tested
digests. The fixture has no signing or upload step.
