# Editor parser

These files come from [tree-sitter-gilt at 14e2aeb](https://github.com/razzeee/tree-sitter-gilt/tree/14e2aeb5e034d1e0e3f29abac86e78400fa52482/src).
To update the parser, copy `src/parser.c` and `src/tree_sitter/parser.h`
from a tested grammar commit into this directory, preserving the
`tree_sitter` subdirectory. Update the link and run
`cargo test --locked --features editor --lib lsp::recovery`.
