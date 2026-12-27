# Validation checkpoint: Rook 0.61.0

Full goal: **active**. 760 frozen application/harness/fixture/license/data files, 129 evidence JSONs plus validation, 9 visual artifacts.

Native Rust cloning and document ownership, strict worker bootstrap accounting with overlapping HTTP Fetch, and actual clone-backed AI POST. The sealed benchmark retains 26 earlier tasks and 42 HTTP bodies; a rejected Chrome teardown measurement stays in a separate verified archive. See [CLONING.md](CLONING.md). Public HTTPS/Fetch/modules and owned AI HTTP workflows pass their scoped gates. Public HTTPS PNG/scroll smoke requires native scrolling and actual decoded pixels; broader page fidelity remains untested. No arbitrary-site, full HTML5/WebIDL or production-security claim.

Two independent runs: **13770/13770 measured workflows correct**, 162 clean browser/profile shutdowns. Same 27 navigation/evaluate outputs, viewport and required HTTP bodies; original timer/Fetch settle retained. Counts below mean Rook better in both runs / tasks eligible in both runs. They do not establish full rendering, web compatibility, security equivalence or browser-wide superiority.

| Reference | p50 | p95 | CPU | Sampled RSS | Serial throughput |
| --- | --- | --- | --- | --- | --- |
| chrome | 27/27 | 27/27 | 25/25 | 27/27 | 27/27 |
| firefox | 27/27 | 27/27 | 25/25 | 27/27 | 27/27 |

CPU comparisons excluded: timers-fixed-settle, fetch-json-dom. Stable CPU observations are incomplete for these tasks; latency/RSS/throughput remain eligible. CPU uses inclusive own+waited-child Darwin counters converted from Mach ticks, separately validated against wait4; finite collection windows are not atomic or hard quotas.

| Executable | Bytes | SHA-256 |
| --- | --- | --- |
| rook | 6377232 | 74d7ec090adff48d6238cd136d33116d9792a6e948cacebdaf4652a23cf7b528 |
| rook-worker | 53937568 | 05a7e15f223e4fa9db8d69359ec40a7442e795f5b600b7fed58ffa2ba29bbd73 |

| Check | Observed |
| --- | --- |
| cargo_fmt | "passed" |
| cargo_clippy_Dwarnings | "passed" |
| cargo_tests | 353 |
| formal_helper_oracle_example_commands | 176 |
| native_module_map_JSON_isolation_assertions | 44 |
| import_map_order_recorded_each_engine | 49 |
| import_map_shared_output_cases | 48 |
| import_map_UTF16_reference_difference | 1 |
| json_module_recorded_each_engine | 24 |
| json_module_shared_output_cases | 24 |
| json_module_shared_transport_cases | 23 |
| json_module_CSS_policy_transport_difference | 1 |
| es_module_recorded_each_engine | 46 |
| es_module_failed_fetch_transport_difference | 1 |
| warm_measurement_driver_checks | 35 |
| editing_Unicode_CDP_harness_checks | 9 |
| chrome_benchmark_output_reference | {"version": "Google Chrome 159.0.8154.59", "cases": 16} |
| node_stdout_differential | 88 |
| native_counts | {"sandbox": 23, "browser": 30, "resource_scripts": 47, "idle_async": 53, "agent": 47, "fetch": 42, "identity": 16, "guarded_evaluations": 1000, "mutations": 13, "namespaces": 22, "entities": 15, "MCP": 65, "interaction": 55, "text_controls": 46, "form_HTTP_policy": 43, "CSS_state_quota_noIO": 17} |
| obscura_cold_correct | {"rook": 945, "obscura": 560} |
| obscura_cold_total_trials | 1890 |
| warm_obscura_independent_runs | 2 |
| warm_obscura_profiles | 16 |
| warm_obscura_shared_profiles | ["form-timer", "fetch-fragment", "link-navigation", "keyboard-timer", "native-form-post", "module-graph-live-bindings"] |
| warm_obscura_correct_engines | {"rook": 2720, "obscura": 1020} |
| warm_obscura_total_measured_workflows | 5440 |
| warm_obscura_shared_correct_total | 2040 |
| warm_obscura_all_input_and_cleanup_gates | true |
| module_graphs_verified | 344 |
| mapped_JSON_graphs_verified | 344 |
| reuse_ab_cold_correct | 300 |
| reuse_ab_warm_correct_each | 6000 |
| reuse_ab_realm_recreate_correct | 60 |
| live_https_workflow | "2026-12-16T20:36:50.466120+00:00" |
| live_public_map_JSON_module | "2026-12-16T20:36:53.166815+00:00" |
| entity_build_python_O_checks | 3 |
| v8_background_workers_requested | 2 |
| CSS_recorded_each_engine | 54 |
| CSS_shared_output_cases | 52 |
| CSS_explicit_reference_differences | 2 |
| CSS_native_state_revision_ref_quota_noIO_assertions | 17 |
| CSS_longhands | 83 |
| CSS_shorthands | 10 |
| CSS_named_colors | 148 |
| CSS_malformed_input_smoke_samples | 2000 |
| CSS_stylesheet_HTTP_recorded_each_engine | 36 |
| CSS_stylesheet_shared_outputs | 35 |
| CSS_stylesheet_strict_MIME_policy_difference | 1 |
| CSS_native_network_generation_quota_assertions | 23 |
| CSS_stylesheet_graph_capture | [{"expected_graphs": 172, "actual_graphs": 172, "expected_files": ["external-main.css", "external-theme.css"], "verified": true}, {"expected_graphs": 172, "actual_graphs": 172, "expected_files": ["external-main.css", "external-theme.css"], "verified": true}] |
| MCP_native_tools | 20 |
| CSS_viewport_media_recorded_each_engine | 65 |
| CSS_viewport_media_shared_outputs | 65 |
| CSS_viewport_native_authority_quota_checks | 25 |
| CSS_media_malformed_smoke_samples | 2000 |
| live_public_viewport_CSS_padding | ["180px", "225px"] |
| CSS_font_recorded_each_engine | 56 |
| CSS_font_shared_outputs | 54 |
| CSS_font_native_state_quota_checks | 19 |
| live_public_font_CSS | {"actual": {"size": "16px", "line": "25.6px", "family": "system-ui, sans-serif", "weight": "400"}, "scope": "actual Example Domain font shorthand computed metadata; no font loading/shaping/layout/paint proof"} |
| CSS_font_reference_differences | 2 |
| CSS_font_unsupported_system_policy_cases | 1 |
| text_metrics_same_font_Chrome_cases | 74 |
| canvas_native_authority_quota_checks | 36 |
| native_MCP_tools | 20 |
| normal_flow_geometry_cases | 126 |
| normal_flow_geometry_shared_cases | 124 |
| geometry_authority_quota_checks | 43 |
| geometry_API_Chrome_cases | 14 |
| SVG_decoder_owned_checks | 42 |
| image_same_Chrome_cases | 37 |
| image_authority_quota_checks | 52 |
| native_CPU_PNG_Chrome_cases | 78 |
| native_CPU_PNG_shared_Chrome_cases | 77 |
| PNG_frame_authority_point_quota_checks | 34 |
| PNG_client_owned_checks | 106 |
| MouseEvent_Chrome_cases | 14 |
| native_scroll_API_Chrome_cases | 29 |
| native_scroll_authority_checks | 33 |
| live_native_paint_probe | {"classification": "rendered", "ok": true, "error": null, "healthy_after_render_rejection": null} |
| native_SVG_API_Chrome_cases | 31 |
| native_SVG_authority_checks | 45 |
| native_focus_Chrome_cases | 27 |
| native_focus_authority_checks | 17 |
| native_widget_Chrome_cases | 6 |
| native_widget_authority_checks | 16 |
| native_label_Chrome_cases | 33 |
| native_label_authority_checks | 20 |
| embedded_bootstrap_cache_checks | 12 |
| embedded_bootstrap_cache_bytes | 297464 |
| native_collection_Chrome_cases | 49 |
| native_collection_shared_Chrome_cases | 44 |
| native_collection_authority_checks | 18 |
| native_form_collection_Chrome_cases | 42 |
| native_form_collection_shared_Chrome_cases | 40 |
| native_form_collection_authority_checks | 19 |
| native_storage_Chrome_cases | 35 |
| native_storage_shared_Chrome_cases | 33 |
| native_storage_authority_checks | 26 |
| native_cookie_Chrome_cases | 43 |
| native_cookie_shared_Chrome_cases | 41 |
| native_cookie_authority_checks | 34 |
| native_worker_sandbox_probe_flags | 16 |
| native_HTML_tree_cases | 130 |
| pinned_WPT_table_tree_cases | 19 |
| owned_HTML_tree_cases | 88 |
| native_HTML_tree_authority_checks | 18 |
| HTML_tree_malformed_smoke_samples | 2000 |
| pinned_WPT_formatting_tree_cases | 23 |
| native_formatting_authority_checks | 27 |
| formatting_malformed_document_fragment_smoke_samples | 4000 |
| parser_form_upstream_files | 5 |
| parser_form_upstream_synchronous_tests | 17 |
| parser_form_owned_cases | 27 |
| parser_form_shared_outputs | 31 |
| parser_form_reference_differences | 1 |
| parser_form_native_authority_checks | 16 |
| parser_form_malformed_native_samples | 3000 |
| legacy_form_WPT_source_files | 3 |
| legacy_form_native_WPT_synchronous_groups | 20 |
| legacy_form_Chrome_standard_WPT_groups | 17 |
| legacy_form_owned_cases | 39 |
| legacy_form_shared_file_owned_outputs | 30 |
| legacy_form_native_authority_checks | 16 |
| pinned_WPT_doctype_tree_cases | 37 |
| doctype_owned_Chrome_cases | 118 |
| doctype_shared_cases | 155 |
| doctype_native_authority_checks | 17 |
| doctype_malformed_native_samples | 1500 |
| pinned_WPT_comment_tree_cases | 16 |
| tokenizer_owned_Chrome_cases | 71 |
| tokenizer_shared_cases | 87 |
| tokenizer_native_authority_checks | 18 |
| tokenizer_malformed_native_samples | 5000 |
| pinned_WPT_document_PI_cases | 236 |
| document_owned_Chrome_cases | 36 |
| document_shared_cases | 270 |
| document_resource_rejections | 1 |
| document_native_authority_checks | 20 |
| document_malformed_native_samples | 2000 |
| pinned_WPT_body_source_cases | 327 |
| body_WPT_script_settings | 634 |
| body_WPT_fragment_settings | 46 |
| body_owned_Chrome_cases | 31 |
| body_shared_cases | 665 |
| body_native_authority_checks | 18 |
| body_malformed_successful_native_parses | 8000 |
| document_encoding_HTTP_cases | 326 |
| document_encoding_shared_cases | 324 |
| document_encoding_reference_differences | 2 |
| independent_WHATWG_encoding_labels | 228 |
| legacy_form_wire_Chrome_cases | 40 |
| encoding_native_authority_checks | 28 |
| encoding_malformed_native_samples | 5000 |
| text_resource_HTTP_cases | 141 |
| text_resource_shared_cases | 140 |
| text_resource_Chrome_pending_child_difference | 1 |
| text_resource_native_authority_checks | 34 |
| text_resource_malformed_native_samples | 5000 |
| large_script_HTTP_shared_cases | 12 |
| large_script_native_authority_checks | 9 |
| script_resource_bytes | 2097152 |
| page_script_source_bytes | 8388608 |
| worker_frame_bytes | 524288 |
| AI_evaluate_source_bytes | 65536 |
| bootstrap_snapshot_native_authority_checks | 21 |
| bootstrap_snapshot_Rust_gates | 4 |
| bootstrap_snapshot_bytes | 878320 |
| bootstrap_snapshot_contexts | 2 |
| native_TLS_Rust_gates | 2 |
| native_TLS_certificate_cases | 5 |
| pinned_Reqwest_files | 47 |
| patched_Reqwest_files | 3 |
| startup_before_response_authority_cleanup_cases | 5 |
| startup_paired_delay_profiles | 3 |
| startup_paired_correct_workflows | 510 |
| reference_browser_contract_tasks | 27 |
| reference_browser_correctness_outputs | 81 |
| reference_same_URL_fresh_realm_checks | 3 |
| reference_client_bounds_checks | 12 |
| inclusive_process_CPU_checks | 8 |
| reference_benchmark_decision_checks | 16 |
| reference_total_measured_workflows | 13770 |
| reference_HTTP_dependency_files | 43 |
| same_document_history_cases | 50 |
| history_three_engine_outputs | 150 |
| history_shared_standard_cases | 48 |
| history_Firefox_getter_exception_differences | 2 |
| history_authority_quota_recovery_gates | 40 |
| history_forged_worker_IPC_modes | 6 |
| public_URL_upstream_parser_cases | 987 |
| public_URL_JS_surrogate_cases | 3 |
| public_URL_upstream_setter_cases | 284 |
| public_URL_owned_API_cases | 36 |
| public_URL_three_engine_outputs | 3930 |
| public_URL_native_authority_quota_checks | 24 |
| public_URL_Rook_standard_matches | 1310 |
| public_URL_Chrome_standard_matches | 1182 |
| public_URL_Firefox_standard_matches | 1205 |
| startup_diagnostic_correct_workflows | 180 |
| startup_diagnostic_cases | 3 |
| normal_binaries_without_startup_trace | 2 |
| native_process_reader_SDK_ABI_checks | 8 |
| native_process_fork_denial_checks | 1 |
| native_resource_budget_kill_cases | 3 |
| resource_normal_page_accounting_authority_checks | 5 |
| resource_guard_Rust_tests | 13 |
| process_usage_Rust_tests | 2 |
| native_wake_SDK_ABI_values | 21 |
| native_wake_Rust_tests | 14 |
| native_wake_actual_page_authority_checks | 6 |
| repeated_precise_page_waits | 128 |
| Chrome_resource_ready_null_root_checks | 1 |
| Chrome_focus_readiness_cleanup_checks | 23 |
| delayed_loading_Chrome_cases | 4 |
| delayed_loading_authority_checks | 5 |
| public_documentation_workflows | 4 |
| dataset_cases_per_engine | 61 |
| dataset_three_engine_outputs | 183 |
| dataset_native_authority_checks | 27 |
| dataset_malformed_name_samples | 2048 |
| DOM_nodes | 8192 |
| DOM_capacity_recovery_checks | 9 |
| DOM_capacity_measured_workflows | 255 |
| native_clone_cases_per_engine | 59 |
| native_clone_three_engine_outputs | 177 |
| native_clone_authority_checks | 36 |
| native_clone_fatal_quota_recovery_cases | 4 |
| native_clone_malformed_structural_samples | 512 |
| prepared_page_overlap_Rust_tests | 3 |
| reference_Chrome_context_disposal_confirmed | 54 |
| native_bootstrap_barrier_and_startup_checks | 38 |

Generated outputs cleaned: True. Post-clean checks: 60; Python AST sources in scripts/examples: 188.

Frozen inputs/report hashes, raw warm confirmation digests, samples and accounting/cleanup metadata remain in reports/latest/validation.json and referenced reports. Embedded bootstrap cache slices are verified in the retained worker. Documentation is generated separately after measurement; its generator is not a benchmark input. Full origins/frames/desktop, broader WebIDL, hard native CPU/RSS, sustained fuzz/audit, heap sandbox and signed updates remain open.
