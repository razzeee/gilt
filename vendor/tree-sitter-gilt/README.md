# Editor parser

These files come from [tree-sitter-gilt at 413fdd4](https://github.com/razzeee/tree-sitter-gilt/tree/413fdd47903c2c7c461eb68770b635eb6067a6fd/src).
To update the parser, copy `src/parser.c` and `src/tree_sitter/parser.h`
from a tested grammar commit into this directory, preserving the
`tree_sitter` subdirectory. Update the link and run
`cargo test --locked --features editor --lib lsp::recovery`.
