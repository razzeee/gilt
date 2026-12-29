#!/bin/sh
set -eu

python3 bootstrap/generate.py --from-c-seed --check
GILT_REQUIRE_WASM=1 python3 -m unittest -v \
    scripts.test_bootstrap_cycle \
    scripts.test_self_host.SelfHost.test_fixed_point_and_runtime \
    scripts.test_self_host.SelfHost.test_scanner_rules_without_compiler \
    scripts.test_self_host.SelfHost.test_direct_stage \
    scripts.test_self_host.SelfHost.test_scalar_semantics \
    scripts.test_self_host.SelfHost.test_installed_counterexample \
    scripts.test_self_host.SelfHost.test_installed_rounded_threshold \
    scripts.test_self_host.SelfHost.test_installed_rounded_threshold_unsupported \
    scripts.test_self_host.SelfHost.test_backend_coverage
