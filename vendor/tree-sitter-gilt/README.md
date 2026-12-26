# Editor parser

These files come from [tree-sitter-gilt at 7c84fc9](https://github.com/razzeee/tree-sitter-gilt/tree/7c84fc90cbc8f7f52c7c22185d3ad993dfb799bc/src).
To update the parser, copy `src/parser.c` and `src/tree_sitter/parser.h`
from a tested grammar commit into this directory, preserving the
`tree_sitter` subdirectory. Update the link and run
`cargo test --locked --features editor --lib lsp::recovery`.
