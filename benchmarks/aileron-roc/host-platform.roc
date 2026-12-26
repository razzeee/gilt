platform ""
    requires { decide : U64, U64, U64, Bool, Bool -> U64 }
    exposes []
    packages {}
    provides { "aileron_decide": decide_for_host }
    targets: {
        inputs_dir: "targets/",
        x64glibc: { inputs: [app], output: Archive },
    }

decide_for_host : U64, U64, U64, Bool, Bool -> U64
decide_for_host = |current, ticket, count, ids_ok, context_ok| decide(current, ticket, count, ids_ok, context_ok)
