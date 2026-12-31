import os
from pathlib import Path


REVISION_INDEPENDENT = set()
REQUIRED = {"test_" + name for name in """
    accounts_kernel agent_feedback agent_trials application_audit application_changes application_kernel
    application_store assurance_audit assurance_routing audit_evidence bootstrap_cycle branch_repair
    broad_proof calibration chains_kernel check_linux_offline clearing_preflight compare_installed
    compare_linux compare_solvers compiler_version dev frame_assist install_linux install_trial
    ledger_experiment linux_default linux_manifest linux_notices model_transport package_trial
    package_workflow pending_kernel reference_suite reference_workflow release_fixtures release_init
    release_inventory release_policy release_rehearsal release_web reproduce_trial retirement_inventory self_host
    solver_diagnostics stage_source suite_qualification suite_standalone support tickets transport_failures
    trial_capabilities trial_comparison trial_host trial_review trial_source verify_release
""".split()}

OPTIONAL = {
    "test_self_host.SelfHost.test_driver_previous_compiler":
        ("requires a previous installation", "GILT_PREVIOUS_COMPILER"),
    "test_package_trial.TrialPackage.test_relocated_trial":
        ("requires two C builds", "GILT_TEST_PACKAGE"),
    "test_reproduce_trial.Difference.test_build_records_both_archives_and_manifest":
        ("requires a C build", "GILT_TEST_REPRODUCE"),
    "test_support.Support.test_tagged_identity_rejects_a_weaker_payload_guarantee":
        ("requires a production compiler", "GILT_PRODUCTION"),
    "test_support.Support.test_source_matrix_checks_boundaries_and_string_comparison":
        ("requires a production compiler", "GILT_PRODUCTION"),
    "test_support.Support.test_native_consumers_call_the_published_identity":
        ("requires publication checks", "GILT_SUPPORT_BUILDS"),
    "test_support.Support.test_production_publications_cover_combined_targets_and_runtime_exports":
        ("requires publication checks", "GILT_SUPPORT_BUILDS"),
    "test_support.Support.test_wasm_rejection_discards_staged_web_module":
        ("requires publication checks", "GILT_SUPPORT_BUILDS"),
    "test_trial_host.InstalledTrial.test_native_run_needs_the_actual_floor":
        ("needs the reviewed private trial", "GILT_HOST_TRIAL"),
    "test_trial_review.Redistribution.test_verification_upload_requires_both_archives_and_matching_rebuild":
        ("requires private archive pair", "GILT_TRIAL_SOURCE"),
    "test_trial_source.MatchingSource.test_incomplete_source_fails_before_bootstrap":
        ("requires a private trial", "GILT_TRIAL_ARCHIVE"),
    "test_trial_source.MatchingSource.test_conflicting_floor_fails_before_bootstrap":
        ("requires a private trial", "GILT_TRIAL_ARCHIVE"),
    "test_trial_source.MatchingSource.test_checkout_rejects_changed_version_before_bootstrap":
        ("requires a private trial", "GILT_TRIAL_ARCHIVE"),
    "test_trial_source.MatchingSource.test_missing_linked_dependency_fails_before_bootstrap":
        ("requires a private trial", "GILT_TRIAL_ARCHIVE"),
    "test_trial_source.MatchingSource.test_rebuild_requires_declared_tools":
        ("requires a private trial", "GILT_TRIAL_ARCHIVE"),
    "test_trial_source.MatchingSource.test_source_includes_rebuild_files_from_trial_revision":
        ("requires a private trial", "GILT_TRIAL_ARCHIVE"),
    "test_trial_source.MatchingSource.test_offline_rebuild":
        ("requires a private trial", "GILT_TRIAL_ARCHIVE"),
}
BENCHMARK = Path("evidence/assurance-routing-v1/progress.json")
AUDITS = {"test_assurance_audit.AssuranceAuditTests.test_" + name for name in """
    changed_corpus_rejects disabled_assertions_reject duplicate_preflight_rejects
    prompt_tampering_rejects untampered_prefix_passes usage_tampering_rejects
""".split()}
COMPARISONS = {"test_self_host.SelfHost.test_" + name for name in """
    cli_build_contract compare_inline_proof_report compiler_compatibility
    direct_compilers_emit_identical_executables direct_runtime_operations_agree
    driver_project_translation driver_reviewed_selection forward_calls
    inline_proof_replays_constants_without_requesting_values inline_proof_replays_each_failure
    inline_proof_requires_solver_version installed_comparison_retains_boundary_failure
    installed_signed_adjustment_replay json_review_preserves_clause_order known_frontend_differences
    modular_cache_requires_concrete_admission modular_calls modular_contracts modular_replay
    modular_reviewed_programs preview_checks_original_contract_before_invalid_edit
    project_boundaries project_build project_build_selection project_check project_check_without_functions
    project_constructor_conversion_context project_driver_matches_reference project_file_selection
    project_from_init project_integer_conversion_hint project_invalid_trusted_utf8 project_invalid_utf8
    project_io_failure project_mixed_width_operands project_nested_conversion_context
    project_requires_complete_examples project_retry_edits project_retry_state project_test_selection
    project_trusted_examples project_trusted_ref project_verify_comments project_verify_gates
    project_verify_incomplete project_verify_invalid_utf8 project_verify_lint project_verify_map
    project_verify_reports project_without_git replay_verified_builds required_direct_translation
    retry_preserves_protected_inputs
    retry_rejects_concurrent_state_creation reviewed_input_locations reviewed_integer_aliases
    shared_runtime_fault shared_transfer_baseline single_file_incomplete_proof standalone_version_matches_reference
    static_preview_scope transfer_policy_on_both_compilers translation_execution_disagrees_with_passing_checks
    workspace_dependencies workspace_direct_imports
    workspace_notification_input workspace_notifications workspace_preview
""".split()}


def reference_path():
    return Path(os.environ.get("GILT_REFERENCE", Path(os.environ["CARGO_TARGET_DIR"]) / "debug/gilt"))


def byteorder():
    home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    return home.glob("registry/cache/*/byteorder-1.5.0.crate")


def optional(name, reason):
    if name in OPTIONAL:
        expected, key = OPTIONAL[name]
        return reason == expected and not os.getenv(key)
    if name in AUDITS and reason == "retained benchmark evidence required":
        return not BENCHMARK.exists()
    method = name.partition(" (")[0]
    if method in COMPARISONS and reason == "build the reference with cargo build --locked --bin gilt":
        if os.getenv("GILT_TRANSLATION_CHECKER") and method in {
            "test_self_host.SelfHost.test_required_direct_translation",
            "test_self_host.SelfHost.test_driver_project_translation",
        }:
            return False
        return "GILT_REFERENCE" not in os.environ and not reference_path().is_file()
    if (name == "test_stage_source.StageSource.test_rebuild_with_registry_path_in_binary"
            and reason == "requires cached byteorder 1.5.0"):
        return not any(byteorder())
    return False


def missing_groups(selection):
    return sorted(REQUIRED - {name.partition(".")[0] for name in selection})
