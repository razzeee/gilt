#!/bin/sh
set -eu

mode=${1-}
set -- \
    scripts.test_bootstrap_cycle \
    scripts.test_trial_capabilities \
    scripts.test_solver_diagnostics \
    scripts.test_self_host.SelfHost.test_fixed_point_and_runtime \
    scripts.test_self_host.SelfHost.test_record_examples \
    scripts.test_self_host.SelfHost.test_record_round_trip \
    scripts.test_self_host.SelfHost.test_record_layouts \
    scripts.test_self_host.SelfHost.test_record_diagnostics \
    scripts.test_self_host.SelfHost.test_record_project \
    scripts.test_self_host.SelfHost.test_record_boundaries \
    scripts.test_self_host.SelfHost.test_enum_round_trip \
    scripts.test_self_host.SelfHost.test_enum_layouts \
    scripts.test_self_host.SelfHost.test_enum_diagnostics \
    scripts.test_self_host.SelfHost.test_enum_project \
    scripts.test_self_host.SelfHost.test_enum_scope \
    scripts.test_self_host.SelfHost.test_runtime_library \
    scripts.test_self_host.SelfHost.test_runtime_library_arguments \
    scripts.test_self_host.SelfHost.test_runtime_library_rejections \
    scripts.test_self_host.SelfHost.test_trial_stage_inputs \
    scripts.test_self_host.SelfHost.test_scanner_rules_without_compiler \
    scripts.test_self_host.SelfHost.test_direct_stage \
    scripts.test_self_host.SelfHost.test_driver_help_and_targets \
    scripts.test_self_host.SelfHost.test_native_staticlib \
    scripts.test_self_host.SelfHost.test_native_staticlib_tagged \
    scripts.test_self_host.SelfHost.test_native_sharedlib \
    scripts.test_self_host.SelfHost.test_runtime_shared_transfer \
    scripts.test_self_host.SelfHost.test_runtime_shared_layout \
    scripts.test_self_host.SelfHost.test_runtime_shared_rejections \
    scripts.test_self_host.SelfHost.test_installed_editor \
    scripts.test_self_host.SelfHost.test_standalone_skill_example \
    scripts.test_self_host.SelfHost.test_driver_bootstrap \
    scripts.test_self_host.SelfHost.test_driver_rebuild \
    scripts.test_self_host.SelfHost.test_driver_rebuild_publication \
    scripts.test_self_host.SelfHost.test_driver_interrupted_rebuild \
    scripts.test_self_host.SelfHost.test_driver_missing_siblings \
    scripts.test_self_host.SelfHost.test_driver_failed_compiler_does_not_retry_seed \
    scripts.test_self_host.SelfHost.test_driver_interrupt_after_native_startup \
    scripts.test_self_host.SelfHost.test_exhaustive_signed_identity \
    scripts.test_self_host.SelfHost.test_exhaustive_optional_byte_identity \
    scripts.test_self_host.SelfHost.test_exhaustive_incomplete \
    scripts.test_self_host.SelfHost.test_hash_dependency_refusals \
    scripts.test_self_host.SelfHost.test_unsupported_replay_function \
    scripts.test_self_host.SelfHost.test_mixed_inline_outcomes \
    scripts.test_self_host.SelfHost.test_unsupported_translation_keeps_checker_evidence \
    scripts.test_self_host.SelfHost.test_content_proof_does_not_fall_back_to_length \
    scripts.test_self_host.SelfHost.test_incomplete_build_reports_missing_dependency \
    scripts.test_self_host.SelfHost.test_project_solver_timeout_preserves_output \
    scripts.test_self_host.SelfHost.test_project_proof_scope_is_exact \
    scripts.test_self_host.SelfHost.test_project_capability_errors_complete_once \
    scripts.test_self_host.SelfHost.test_unsupported_requests_stop_before_proof_or_publication \
    scripts.test_self_host.SelfHost.test_solver_cannot_complete_proof \
    scripts.test_self_host.SelfHost.test_scalar_semantics \
    scripts.test_self_host.SelfHost.test_scalar_alias_layouts \
    scripts.test_self_host.SelfHost.test_scalar_conversion_literals \
    scripts.test_self_host.SelfHost.test_scalar_contract_conversion \
    scripts.test_self_host.SelfHost.test_scalar_boundary_diagnostics \
    scripts.test_self_host.SelfHost.test_installed_counterexample \
    scripts.test_self_host.SelfHost.test_installed_unsupported_scalar_ranges \
    scripts.test_self_host.SelfHost.test_driver_web_integers \
    scripts.test_self_host.SelfHost.test_browser_byte_calls \
    scripts.test_self_host.SelfHost.test_browser_scalar_gate \
    scripts.test_self_host.SelfHost.test_browser_record_gate \
    scripts.test_self_host.SelfHost.test_browser_demo \
    scripts.test_self_host.SelfHost.test_browser_views \
    scripts.test_self_host.SelfHost.test_browser_scalar_views \
    scripts.test_self_host.SelfHost.test_browser_offline \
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

if [ "$mode" = --list ]; then
    printf '%s\n' "$@"
    exit
fi
python3 bootstrap/generate.py --from-c-seed --check
PYTHONPATH="$PWD/scripts${PYTHONPATH:+:$PYTHONPATH}" GILT_REQUIRE_WASM=1 python3 -m unittest -v "$@"
