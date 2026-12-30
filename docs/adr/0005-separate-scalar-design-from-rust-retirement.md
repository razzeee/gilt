# Separate named scalar types from Rust retirement

Measure parity against existing production behavior so a new language
feature cannot delay [Rust retirement](0002-self-hosted-development.md).
After parity, develop named scalar types in self-hosted gilt.

Keep explicit integer widths and omit a general-purpose `int`. Each
named scalar declaration defines a distinct type, so two identifiers
with the same representation cannot be exchanged without an explicit
conversion. Existing integer aliases keep their current meaning.
