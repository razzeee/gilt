#!/bin/sh
set -eu

python3 bootstrap/generate.py --from-c-seed --check
GILT_REQUIRE_WASM=1 python3 -m unittest -v \
    scripts.test_bootstrap_cycle \
    scripts.test_self_host.SelfHost.test_fixed_point_and_runtime \
    scripts.test_self_host.SelfHost.test_trial_stage_inputs \
    scripts.test_self_host.SelfHost.test_scanner_rules_without_compiler \
    scripts.test_self_host.SelfHost.test_direct_stage \
    scripts.test_self_host.SelfHost.test_driver_help_and_targets \
    scripts.test_self_host.SelfHost.test_driver_bootstrap \
    scripts.test_self_host.SelfHost.test_driver_rebuild \
    scripts.test_self_host.SelfHost.test_driver_rebuild_publication \
    scripts.test_self_host.SelfHost.test_driver_interrupted_rebuild \
    scripts.test_self_host.SelfHost.test_driver_missing_siblings \
    scripts.test_self_host.SelfHost.test_driver_failed_compiler_does_not_retry_seed \
    scripts.test_self_host.SelfHost.test_driver_interrupt_after_native_startup \
    scripts.test_self_host.SelfHost.test_exhaustive_signed_identity \
    scripts.test_self_host.SelfHost.test_exhaustive_incomplete \
    scripts.test_self_host.SelfHost.test_scalar_semantics \
    scripts.test_self_host.SelfHost.test_installed_counterexample \
    scripts.test_self_host.SelfHost.test_installed_unsupported_scalar_ranges \
    scripts.test_self_host.SelfHost.test_driver_web_integers \
    scripts.test_self_host.SelfHost.test_driver_web_integer_parameters \
    scripts.test_self_host.SelfHost.test_driver_web_integer_proof_preserves_output \
    scripts.test_self_host.SelfHost.test_driver_web_integer_operations \
    scripts.test_self_host.SelfHost.test_driver_web_integer_tagged_signatures \
    scripts.test_self_host.SelfHost.test_driver_web_integer_result_equality \
    scripts.test_self_host.SelfHost.test_driver_web_unsupported_interfaces \
    scripts.test_self_host.SelfHost.test_installed_rounded_threshold \
    scripts.test_self_host.SelfHost.test_installed_rounded_threshold64 \
    scripts.test_self_host.SelfHost.test_installed_reading_conversions \
    scripts.test_self_host.SelfHost.test_installed_reading_integer_guard \
    scripts.test_self_host.SelfHost.test_installed_reading_signed_bounds \
    scripts.test_self_host.SelfHost.test_installed_reading_rejects_float_measure \
    scripts.test_self_host.SelfHost.test_installed_rounded_threshold_unsupported \
    scripts.test_self_host.SelfHost.test_backend_coverage
