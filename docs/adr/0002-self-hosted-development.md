# Make the self-hosted compiler the development default

Start with the C seed and use the self-hosted compiler for routine development
so contributors can work without Rust. Keep the Rust implementation in a
separate reference workflow until full compatibility, independent regression
coverage, reproducible builds and a successful self-hosted release cycle
justify retirement. Preserve a verified historical reference afterward.
