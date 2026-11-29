# Graph Report - Kusanagi  (2026-11-26)

## Corpus Check
- 268 files · ~192,696 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 37 file(s) not represented in the graph (top: .css 12, .pkl 8, (none) 6)

## Summary
- 3300 nodes · 6246 edges · 238 communities (147 shown, 91 thin omitted)
- Extraction: 97% EXTRACTED · 3% INFERRED · 0% AMBIGUOUS · INFERRED: 203 edges (avg confidence: 0.84)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `ab120872`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- news_service.rs
- repository_tests.rs
- monitoring/mod.rs
- gpu_handlers.rs
- alert_repository.rs
- src/cache.rs
- api_handlers_tests.rs
- domain_services_extended_tests.rs
- infrastructure_repositories_tests.rs
- weather_repository_tests.rs
- data
- use_cases_tests.rs
- state_tests.rs
- HTML Report Format
- backup_service_tests.rs
- http_handlers_tests.rs
- secret_guard.py
- api_integration_tests.rs
- .handle_request
- handlers_tests.rs
- use_cases/mod.rs
- DiagnosticService
- KusanagiError
- domain_weather_service_tests.rs
- security_service_tests.rs
- Surface
- 🎯 Améliorations Prioritaires
- docker:tag:latest
- entities/mod.rs
- homeassistant_repository.rs
- advanced_cache_comprehensive_tests.rs
- property_based_tests.rs
- error.rs
- cilium_service.rs
- kubernetes_service.rs
- ports/mod.rs
- LlmService
- argocd_service_tests.rs
- api_error
- arc
- steps
- proxmox_service.rs
- utils_tests.rs
- routes.rs
- deserialize
- SecurityRepositoryImpl
- Guide Pratique : Migration vers Architecture Hexagonale
- business/mod.rs
- advanced_cache.rs
- acknowledge_alert_handler
- ADR-001: Stratégie de Refactoring vers Architecture Hexagonale
- AppState
- steps
- backup_repository.rs
- json
- utils.rs
- api_handlers/cache.rs
- statuscode
- renovate.yml
- KubernetesRepositoryImpl
- mqtt_service.rs
- with
- e2e_api_tests.rs
- Kusanagi - Guide pour Agents
- Sidebar
- PerfMonitor
- McpService
- Kusanagi v0.3.0 🔮
- Contributing to Kusanagi
- warn
- core/llm.rs
- KubernetesRepository
- api_success
- env
- weather_repository.rs
- rum.js
- [0.3.0] - 2026-02-10
- ChatService
- containers
- MqttState
- system_service.rs
- info
- 2. Rôles et Choix des Composants
- security_repository.rs
- Ingress ragecheck
- api_handlers/websocket.rs
- monitoring/cilium.rs
- Favicon & PWA Icons Setup
- http/docs.rs
- Kusanagi CI/CD Guide
- Service pandoc
- kusanagi
- env
- env
- irc_service.rs
- 🗺️ Kusanagi Roadmap
- slack_service.rs
- WeatherRepositoryImpl
- core/mcp.rs
- limits_handlers.rs
- core.js
- 2. Comment réaliser des appels asynchrones en PHP sans SQS/EventBridge ?
- Documentation Kusanagi
- duration
- business/security_handlers.rs
- Kusanagi JavaScript Architecture
- Proposition d'Architecture EDA basée sur des Conteneurs Continus - Projet Lab
- pandoc.yaml
- spec
- Guide de Migration Kusanagi v0.3.0 🚀
- steps
- core/websocket.rs
- 📡 API Endpoints
- GetAlertsUseCase
- ProcessAudioUseCase
- get_nodes_status
- proxmox_compose_handlers.rs
- helpers.rs
- http/security_handlers.rs
- dashboard.js
- manifest.json
- Kusanagi Architecture
- 2. Optimisations Stratégiques (Comment réduire la facture à ~30 $/mois ?)
- Ingress pandoc
- selector
- Service ragecheck
- metadata
- selector
- deploy
- a2ui_handlers.rs
- business/chat.rs
- system.rs
- containers
- spec
- Migration Guide (Checklist)
- mqtt.rs
- 🎨 Features in Detail
- api_handlers/slack.rs
- business/alert_handlers.rs
- business/homeassistant_handlers.rs
- core/slack.rs
- http/homeassistant_handlers.rs
- homeassistant_service.rs
- 📋 Development Workflow
- template
- 🐳 DOCKER SETUP COMPLET
- prometheus
- build-docker
- jobs
- on
- repos
- Review: Kusanagi v0.3.0
- Tasks
- Features
- Features
- Features
- business/backup_handlers.rs
- Deployment pandoc
- healthcheck
- 🔥 Anti-Patterns à Éviter
- 🚀 Quick Start
- api_handlers/prometheus.rs
- Key Principles
- core/metrics.rs
- NotificationMessage
- error-boundary.js
- utils.js
- Consequences
- Étape 1 : Analyse (5 min)
- infrastructure/metrics.rs
- 🧪 Testing Guidelines
- renovate.json
- get_pod_logs
- api.js
- trackApiCall
- main.js
- system.js
- manual_verification.sh
- build-and-verify.sh
- build-docker.sh
- ci-build.sh
- debug-argocd.sh
- deploy.sh
- local-ci.sh
- quick-deploy.sh
- release.sh
- dev-setup.sh
- migrate-legacy.sh
- test_coverage_optimized.sh
- verify_assets.sh
- ansi-parser.js
- business.js
- cilium-network.js
- compose.js
- config.js
- debug.js
- gpu.js
- homeassistant.js
- applications.js
- argocd.js
- nodes.js
- pods.js
- services.js
- state.js
- storage.js
- limits.js
- monitors.js
- mqtt.js
- overview.js
- page-loader.js
- proxmox.js
- security.js
- streaming.js
- tab-manager.js
- tailscale.js
- theme.js
- weather.js
- sw.js
- test-argocd.sh
- Device
- kusanagi

## God Nodes (most connected - your core abstractions)
1. `api_success()` - 117 edges
2. `api_error()` - 103 edges
3. `fetch_rss_feed()` - 34 edges
4. `LlmService` - 25 edges
5. `Result` - 24 edges
6. `SecurityRepositoryImpl` - 22 edges
7. `RepositoryError` - 22 edges
8. `with` - 21 edges
9. `KusanagiError` - 19 edges
10. `KubernetesRepositoryImpl` - 19 edges

## Surprising Connections (you probably didn't know these)
- `applications_360_status()` --calls--> `get_argocd_status()`  [INFERRED]
  src/interfaces/http/handlers/k8s/mod.rs → src/domain/services/argocd_service.rs
- `argocd_status()` --calls--> `get_argocd_status()`  [INFERRED]
  src/interfaces/http/handlers/k8s/mod.rs → src/domain/services/argocd_service.rs
- `argocd_sync()` --calls--> `sync_app()`  [INFERRED]
  src/interfaces/http/handlers/k8s/mod.rs → src/domain/services/argocd_service.rs
- `argocd_sync()` --calls--> `refresh_app()`  [INFERRED]
  src/interfaces/http/handlers/k8s/mod.rs → src/domain/services/argocd_service.rs
- `AppState` --references--> `CiliumCache`  [INFERRED]
  src/state.rs → src/domain/services/cilium_service.rs

## Import Cycles
- None detected.

## Communities (238 total, 91 thin omitted)

### Community 0 - "news_service.rs"
Cohesion: 0.05
Nodes (80): CACHE_DAYS, CACHE_PREFIX, clean_html(), create_s3_client(), DEFAULT_REFRESH_INTERVAL_SECS, extract_attr(), extract_attr_from_fragment(), extract_tag_content() (+72 more)

### Community 1 - "repository_tests.rs"
Cohesion: 0.06
Nodes (44): Alert, AlertRepository, AlertSeverity, Critical, Info, Warning, Backup, BackupRepository (+36 more)

### Community 2 - "monitoring/mod.rs"
Cohesion: 0.07
Nodes (42): fetch_tailscale_devices(), get_tailscale_devices_json(), TailscaleDevice, TailscaleDevicesResponse, aggregate_vulnerabilities(), cache_report_to_s3(), CachedReport, fetch_from_s3_cache() (+34 more)

### Community 3 - "gpu_handlers.rs"
Cohesion: 0.05
Nodes (34): ArgoCDApplication, .API_VERSION, .GROUP, .KIND, .URL_PATH_SEGMENT, .VERSION, ArgoCDApplicationSpec, ArgoCDApplicationStatus (+26 more)

### Community 4 - "alert_repository.rs"
Cohesion: 0.06
Nodes (10): AlertDomainService, AlertRepositoryImpl, ALERTS_CACHE, AlertsCache, AmAlert, AmAlertStatus, CACHE_TTL_SECONDS, DEFAULT_ALERTMANAGER_URL (+2 more)

### Community 5 - "src/cache.rs"
Cohesion: 0.06
Nodes (13): Cache, CacheStats, InMemoryCache, test_cache_delete(), test_cache_miss(), test_cache_set_get(), test_cache_stats(), Config (+5 more)

### Community 6 - "api_handlers_tests.rs"
Cohesion: 0.09
Nodes (25): AppConfig, cache_clear(), cache_stats(), CacheState, CacheStats, ConfigState, get_config(), get_metric_by_name() (+17 more)

### Community 7 - "domain_services_extended_tests.rs"
Cohesion: 0.10
Nodes (22): HaEntity, HomeAssistantRepository, HomeAssistantService, MqttMessage, MqttRepository, MqttService, NewsItem, NewsRepository (+14 more)

### Community 8 - "infrastructure_repositories_tests.rs"
Cohesion: 0.11
Nodes (22): ClusterSummary, extract_id(), InMemoryRepository, InMemoryRepository<T>, KubernetesRepository, MockK8sClient, MockNode, MockPod (+14 more)

### Community 9 - "weather_repository_tests.rs"
Cohesion: 0.07
Nodes (30): celsius_to_fahrenheit(), fahrenheit_to_celsius(), ForecastDay, get_city_coordinates(), map_weather_code(), test_celsius_to_fahrenheit(), test_fahrenheit_to_celsius(), test_get_city_coordinates_all_supported() (+22 more)

### Community 10 - "data"
Cohesion: 0.05
Nodes (44): apiVersion, kind, metadata, rules, apiVersion, kind, metadata, roleRef (+36 more)

### Community 11 - "use_cases_tests.rs"
Cohesion: 0.10
Nodes (23): FailingPodRepository, FindProblematicPodsUseCase, FindProblematicPodsUseCase<R>, GetPodDetailUseCase, GetPodDetailUseCase<R>, GetPodStatusSummaryUseCase, GetPodStatusSummaryUseCase<R>, InMemoryPodRepository (+15 more)

### Community 12 - "state_tests.rs"
Cohesion: 0.08
Nodes (26): Alert, AlertsResponse, AppState, CityWeather, GetAlertsUseCase, GetSecurityUseCase, GetWeatherUseCase, MockCache (+18 more)

### Community 13 - "HTML Report Format"
Cohesion: 0.05
Nodes (37): 1. In-process, 2. Local-substitutable, 3. Remote but owned (Ports & Adapters), 4. True external (Mock), Deepening, Dependency categories, Seam discipline, Testing strategy: replace, don't layer (+29 more)

### Community 14 - "backup_service_tests.rs"
Cohesion: 0.12
Nodes (20): Backup, BackupRepository, BackupService, BackupService<R>, BackupStatus, Completed, Failed, InProgress (+12 more)

### Community 15 - "http_handlers_tests.rs"
Cohesion: 0.10
Nodes (20): Alert, AlertQuery, AlertState, Backup, BackupState, get_alerts_handler(), get_backups_by_namespace(), get_backups_handler() (+12 more)

### Community 16 - "secret_guard.py"
Cohesion: 0.09
Nodes (13): check_git_config_remotes(), cmd_scan(), cmd_verify_encrypted(), decrypt_secret(), _derive_keys(), encrypt_secret(), get_master_key(), is_line_allowlisted() (+5 more)

### Community 17 - "api_integration_tests.rs"
Cohesion: 0.10
Nodes (20): api_info(), CounterState, create_item(), create_test_router(), CreateItem, get_count(), get_item(), get_nested() (+12 more)

### Community 18 - ".handle_request"
Cohesion: 0.15
Nodes (20): extract_json_value(), HttpRequest, HttpResponse, MockApplication, test_e2e_cluster_summary(), test_e2e_complete_workflow(), test_e2e_concurrent_requests(), test_e2e_create_pod() (+12 more)

### Community 19 - "handlers_tests.rs"
Cohesion: 0.10
Nodes (19): HealthHandler, MetricsHandler, MockHealthHandler, MockMetricsHandler, MockPod, MockPodsHandler, MockRequest, MockResponse (+11 more)

### Community 20 - "use_cases/mod.rs"
Cohesion: 0.08
Nodes (10): ClusterUseCase, GetHomeAssistantInput, GetSecurityUseCase, GetWeatherInput, ClusterInfo, NodeInfo, ClusterRepository, KubernetesClusterRepository (+2 more)

### Community 21 - "DiagnosticService"
Cohesion: 0.11
Nodes (13): CheckResult, CheckStatus, Error, Ok, Skipped, Warning, DiagnosticReport, DiagnosticSummary (+5 more)

### Community 22 - "KusanagiError"
Cohesion: 0.12
Nodes (14): KusanagiError, Cache, Config, ExternalService, Serialization, MockKubernetesRepository, test_mock_can_return_errors(), test_mock_delete_operations() (+6 more)

### Community 23 - "domain_weather_service_tests.rs"
Cohesion: 0.13
Nodes (20): create_test_weather_data(), test_add_and_get_weather(), test_get_all_weather(), test_get_average_temperature(), test_get_cities_with_condition(), test_get_coldest_city(), test_get_hottest_city(), test_get_weather_not_found() (+12 more)

### Community 24 - "security_service_tests.rs"
Cohesion: 0.14
Nodes (20): SecurityReport, SecurityRepository, SecurityService, Severity, Critical, High, Low, Medium (+12 more)

### Community 25 - "Surface"
Cohesion: 0.11
Nodes (11): A2UIUseCase, A2UIComponent, A2UIMessage, DataModelUpdate, SurfaceUpdate, UserAction, DataModel, Surface (+3 more)

### Community 26 - "🎯 Améliorations Prioritaires"
Cohesion: 0.06
Nodes (33): 1. Authentification & Autorisation (Priorité: HAUTE), 1. Cost Management, 1. Séparation Frontend/Backend, 2. Capacity Planning, 2. Documentation API avec OpenAPI (Priorité: HAUTE), 2. Event-Driven Architecture, 3. Compliance & Governance, 3. Multi-Tenancy (+25 more)

### Community 27 - "docker:tag:latest"
Cohesion: 0.06
Nodes (32): expire_in, paths, build:rust, artifacts, before_script, image, script, stage (+24 more)

### Community 28 - "entities/mod.rs"
Cohesion: 0.13
Nodes (26): CiliumPolicy, CiliumPolicySummary, K8sResourceSummary, McpConfig, McpRequest, McpResponse, OpenObserveLog, OpenObserveQueryResult (+18 more)

### Community 29 - "homeassistant_repository.rs"
Cohesion: 0.10
Nodes (10): HomeAssistantDevice, HomeAssistantDevicesResponse, HomeAssistantSensor, HomeAssistantSensorsResponse, HomeAssistantState, HomeAssistantRepository, create_homeassistant_repository(), DEFAULT_HA_URL (+2 more)

### Community 30 - "advanced_cache_comprehensive_tests.rs"
Cohesion: 0.11
Nodes (16): AdvancedCache, AdvancedCache<T>, CacheEntry, CacheStats, test_cache_basic_operations(), test_cache_clear(), test_cache_concurrent_access(), test_cache_contains_key() (+8 more)

### Community 31 - "property_based_tests.rs"
Cohesion: 0.09
Nodes (23): calculate_average(), calculate_percentage(), calculate_sum(), filter_pods_by_status(), format_bytes(), is_valid_namespace(), parse_duration_hours(), Pod (+15 more)

### Community 32 - "error.rs"
Cohesion: 0.11
Nodes (6): AlertsQuery, get_alerts_handler(), get_backups_handler(), trigger_backup_handler(), get_weather_handler(), get_weather_handler()

### Community 33 - "cilium_service.rs"
Cohesion: 0.14
Nodes (14): BandwidthMetrics, FlowMatrixEntry, HubbleFlowsResponse, NetworkAnomaly, NetworkFlow, CiliumCache, CiliumService, fetch_live_flows() (+6 more)

### Community 34 - "kubernetes_service.rs"
Cohesion: 0.15
Nodes (21): delete_error_pods(), delete_pod(), fetch_gpu_metrics_by_node(), fetch_node_metrics(), fetch_storage_usage(), find_node_metrics(), force_delete_pod(), format_bytes() (+13 more)

### Community 35 - "ports/mod.rs"
Cohesion: 0.09
Nodes (7): GetWeatherUseCase, AlertRepository, BackupRepository, SecurityRepository, WeatherRepository, WeatherRepositoryFactory, create_weather_repository()

### Community 36 - "LlmService"
Cohesion: 0.12
Nodes (10): AsrResult, LlmConfig, LlmError, ApiError, ConfigError, ParseError, RequestFailed, Timeout (+2 more)

### Community 37 - "argocd_service_tests.rs"
Cohesion: 0.22
Nodes (13): ApplicationSummary, ArgoCdApplication, ArgoCdRepository, ArgoCdService, SyncResult, test_get_application(), test_get_application_summary_empty(), test_get_application_summary_with_apps() (+5 more)

### Community 38 - "api_error"
Cohesion: 0.29
Nodes (19): applications_360_status(), argocd_status(), argocd_sync(), cluster_overview(), delete_error_pods_handler(), DeletePodRequest, force_delete_pod_handler(), get_namespace_metrics_handler() (+11 more)

### Community 39 - "arc"
Cohesion: 0.15
Nodes (6): GetBusinessOverviewUseCase, BusinessOverview, CloudflareAnalytics, CloudflareRepository, Result, CloudflareRepositoryImpl

### Community 40 - "steps"
Cohesion: 0.08
Nodes (23): FORCE_JAVASCRIPT_ACTIONS_TO_NODE24, SLACK_WEBHOOK, jobs, promote, name, on, workflow_dispatch, contents (+15 more)

### Community 41 - "proxmox_service.rs"
Cohesion: 0.25
Nodes (17): check_proxmox_health(), create_lxc_from_image(), ct_control(), delete_proxmox_volume(), deploy_docker_compose_to_proxmox(), get_all_proxmox_volumes(), get_proxmox_containers(), get_proxmox_nodes() (+9 more)

### Community 42 - "utils_tests.rs"
Cohesion: 0.15
Nodes (21): calculate_age_from_timestamp(), format_bytes(), parse_memory_to_bytes(), test_calculate_age_from_timestamp_days(), test_calculate_age_from_timestamp_hours(), test_calculate_age_from_timestamp_minutes(), test_calculate_age_from_timestamp_seconds(), test_format_bytes_bytes() (+13 more)

### Community 44 - "deserialize"
Cohesion: 0.13
Nodes (10): docs_handler(), get_routes(), RouteInfo, ChatMessage, ChatRequest, ChatResponse, docs_handler(), get_routes() (+2 more)

### Community 46 - "Guide Pratique : Migration vers Architecture Hexagonale"
Cohesion: 0.10
Nodes (21): 2.1 Créer l'entité, 2.2 Créer le port (interface), 2.3 Exporter dans mod.rs, 3.1 Créer le use case, 3.2 Exporter, 4.1 Implémenter le repository, 4.2 Exporter, 5.1 Créer les handlers (+13 more)

### Community 48 - "advanced_cache.rs"
Cohesion: 0.18
Nodes (9): AdvancedCache, AdvancedCache<T>, CacheEntry, CacheStats, test_cache_cleanup(), test_cache_clear(), test_cache_custom_ttl(), test_cache_stats() (+1 more)

### Community 49 - "acknowledge_alert_handler"
Cohesion: 0.14
Nodes (9): acknowledge_alert_handler(), AckRequest, api_info_handler(), AppState, DbState, get_alerts_handler(), health_handler(), metrics_handler() (+1 more)

### Community 50 - "ADR-001: Stratégie de Refactoring vers Architecture Hexagonale"
Cohesion: 0.10
Nodes (20): ADR-001: Stratégie de Refactoring vers Architecture Hexagonale, After (Hexagonal), Before (Legacy), Considered Options, Context and Problem Statement, Decision, Decision Drivers, Dependency Rule (+12 more)

### Community 51 - "AppState"
Cohesion: 0.14
Nodes (3): BackupUseCase, GetHomeAssistantUseCase, AppState

### Community 52 - "steps"
Cohesion: 0.10
Nodes (19): name, runs-on, steps, env, CARGO_TERM_COLOR, RUST_BACKTRACE, jobs, coverage (+11 more)

### Community 53 - "backup_repository.rs"
Cohesion: 0.20
Nodes (6): BackupsResponse, CronJobInfo, JobInfo, BackupCache, BackupRepositoryImpl, .CACHE_TTL

### Community 54 - "json"
Cohesion: 0.15
Nodes (6): database_health_handler(), health_check(), health_check(), prometheus_range_handler(), RangeQuery, pylos_metrics_handler()

### Community 55 - "utils.rs"
Cohesion: 0.14
Nodes (7): Mutex<T>, MutexExt, Option<String>, OptionStringExt, Result<T, E>, ResultExt, test_mutex_ext()

### Community 56 - "api_handlers/cache.rs"
Cohesion: 0.15
Nodes (4): cache_stats(), get_config(), cache_stats(), get_config()

### Community 57 - "statuscode"
Cohesion: 0.14
Nodes (5): get_poster(), streaming(), streaming_refresh(), error_handler(), ApiResponse

### Community 58 - "renovate.yml"
Cohesion: 0.11
Nodes (18): env, FORCE_JAVASCRIPT_ACTIONS_TO_NODE24, jobs, renovate, name, on, push, schedule (+10 more)

### Community 60 - "mqtt_service.rs"
Cohesion: 0.14
Nodes (4): InnerState, MqttDevice, MqttMessage, MqttNotificationRepository

### Community 61 - "with"
Cohesion: 0.11
Nodes (18): with, build-args, context, fetch-depth, images, labels, name, no-cache (+10 more)

### Community 62 - "e2e_api_tests.rs"
Cohesion: 0.20
Nodes (14): create_app(), create_app_with_db(), test_e2e_acknowledge_alert_not_found(), test_e2e_acknowledge_alert_success(), test_e2e_alerts_list(), test_e2e_api_info(), test_e2e_health_endpoint(), test_e2e_method_not_allowed() (+6 more)

### Community 63 - "Kusanagi - Guide pour Agents"
Cohesion: 0.12
Nodes (16): 1. Handler Axum (Interfaces), 2. Use Case (Application), 3. Repository (Infrastructure), 4. AppState, Ajouter un nouveau endpoint API, Ajouter un WebSocket, 🔍 Checklist pour nouvelles fonctionnalités, 🚀 Commandes utiles (+8 more)

### Community 65 - "PerfMonitor"
Cohesion: 0.16
Nodes (3): interval, PerfMonitor, PerfStats

### Community 67 - "Kusanagi v0.3.0 🔮"
Cohesion: 0.12
Nodes (16): 🙏 Acknowledgments, 📊 Architecture, 🔧 Configuration, 🤝 Contributing, Development Setup, Environment Variables, Key Features, Kubernetes RBAC (+8 more)

### Community 68 - "Contributing to Kusanagi"
Cohesion: 0.13
Nodes (15): Adding New Features, 🏗️ Architecture, 📊 Code Coverage, 🤝 Code of Conduct, 📝 Commit Guidelines, Contributing to Kusanagi, Examples, 💡 Feature Requests (+7 more)

### Community 70 - "core/llm.rs"
Cohesion: 0.20
Nodes (10): LlmConfigInfo, LlmHealthResponse, LlmProvider, Anthropic, Litellm, Ollama, Openai, LlmResponse (+2 more)

### Community 72 - "api_success"
Cohesion: 0.42
Nodes (9): control_ct_handler(), control_vm_handler(), delete_volume_handler(), get_containers_handler(), get_nodes_handler(), get_vms_handler(), get_zfs_handler(), database_health_handler() (+1 more)

### Community 73 - "env"
Cohesion: 0.19
Nodes (4): get_last_pipelines(), GithubRepoSummary, GithubWorkflowRun, promote_to_production()

### Community 74 - "weather_repository.rs"
Cohesion: 0.22
Nodes (6): DEFAULT_MINIO_ENDPOINT, get_city_coordinates(), map_weather_code(), S3_BUCKET, S3_KEY, S3_REGION

### Community 75 - "rum.js"
Cohesion: 0.16
Nodes (3): clearUserContext(), generateUserFingerprint(), initializeRUM()

### Community 76 - "[0.3.0] - 2026-02-10"
Cohesion: 0.15
Nodes (12): [0.2.0] - Previous Version, [0.3.0] - 2026-02-10, Architecture, Changelog, Dependencies, ✅ Endpoints, Features, Files Changed (+4 more)

### Community 78 - "containers"
Cohesion: 0.15
Nodes (13): command, image, name, ports, resources, volumeMounts, containers, template (+5 more)

### Community 80 - "system_service.rs"
Cohesion: 0.21
Nodes (4): START_TIME, START_TIME_STR, SystemService, SystemStatus

### Community 82 - "2. Rôles et Choix des Composants"
Cohesion: 0.17
Nodes (11): 1. Schéma Global de l'Architecture, 2. Rôles et Choix des Composants, 3. Flux d'un Événement Type (Exemple : Inscription Utilisateur), 4. Avantages et Défis de cette Architecture, A. Couche Présentation (Quasar + Capacitor), Avantages, B. Couche Serveur (AWS Lambda + Laravel 10 + Bref), C. Messagerie et Événements (EDA via AWS EventBridge & SQS) (+3 more)

### Community 83 - "security_repository.rs"
Cohesion: 0.18
Nodes (6): create_security_repository(), DEFAULT_BUCKET_NAME, DEFAULT_S3_ENDPOINT, DEFAULT_TRIVY_JSON_SERVER, IndexEntry, S3_REGION

### Community 84 - "Ingress ragecheck"
Cohesion: 0.17
Nodes (12): Ingress ragecheck, paths, apiVersion, kind, spec, host, http, ingressClassName (+4 more)

### Community 85 - "api_handlers/websocket.rs"
Cohesion: 0.24
Nodes (6): handle_socket(), NotificationMessage, Alert, Connected, Heartbeat, ws_notifications_handler()

### Community 86 - "monitoring/cilium.rs"
Cohesion: 0.56
Nodes (7): CiliumParams, get_anomalies_handler(), get_cilium_status_handler(), get_flows_handler(), get_matrix_handler(), get_metrics_handler(), get_namespaces_handler()

### Community 87 - "Favicon & PWA Icons Setup"
Cohesion: 0.17
Nodes (11): Android Fullscreen / PWA, Display Modes, Favicon & PWA Icons Setup, Favicons, Generated Files, Installation on Android, Manual Icon Generation, Other (+3 more)

### Community 91 - "Kusanagi CI/CD Guide"
Cohesion: 0.18
Nodes (10): "Binary not found", Common Issues, Deploy, GitHub Actions, GitLab CI, Kusanagi CI/CD Guide, Manual Docker Build, "Old k8s.js still present!" (+2 more)

### Community 92 - "Service pandoc"
Cohesion: 0.22
Nodes (11): metadata, metadata, Service pandoc, app, labels, name, namespace, metadata (+3 more)

### Community 93 - "kusanagi"
Cohesion: 0.18
Nodes (10): context, dockerfile, build, environment, ports, restart, volumes, services (+2 more)

### Community 94 - "env"
Cohesion: 0.18
Nodes (10): concurrency, cancel-in-progress, group, env, CARGO_INCREMENTAL, FORCE_JAVASCRIPT_ACTIONS_TO_NODE24, IMAGE_NAME, REGISTRY (+2 more)

### Community 95 - "env"
Cohesion: 0.18
Nodes (11): CFLAGS, COMMIT_MSG, CXXFLAGS, GITHUB_TOKEN, RUSTFLAGS, SLACK_WEBHOOK, security, name (+3 more)

### Community 97 - "🗺️ Kusanagi Roadmap"
Cohesion: 0.18
Nodes (11): AI & Machine Learning, 🤝 Contributing to the Roadmap, Developer Experience, 🌟 Future Ideas, GitOps Enhancements, 🗺️ Kusanagi Roadmap, Multi-Cloud, Prioritization (+3 more)

### Community 98 - "slack_service.rs"
Cohesion: 0.29
Nodes (3): SlackMessage, SlackService, SSL_ERROR_LOGGED

### Community 100 - "core/mcp.rs"
Cohesion: 0.53
Nodes (6): mcp_fence_handler(), mcp_netbox_handler(), mcp_openobserve_logs_handler(), mcp_policies_handler(), mcp_policy_violations_handler(), mcp_vulnerabilities_handler()

### Community 101 - "limits_handlers.rs"
Cohesion: 0.36
Nodes (5): fetch_namespace_list(), get_limits_handler(), LimitsQuery, query_prometheus_count(), query_prometheus_sum()

### Community 102 - "core.js"
Cohesion: 0.31
Nodes (9): attemptReconnect(), dismissNotification(), getSeverityIcon(), handleWsMessage(), initWebSocket(), refreshAllKusanagiData(), showNotification(), TableManager (+1 more)

### Community 103 - "2. Comment réaliser des appels asynchrones en PHP sans SQS/EventBridge ?"
Cohesion: 0.20
Nodes (9): 1. Schéma de l'Architecture (Appels Async & Redis), 2. Comment réaliser des appels asynchrones en PHP sans SQS/EventBridge ?, 3. Avantages et Inconvénients de cette approche "Sans Bus", Architecture Microservices - Appels Asynchrones Directs (Sans Bus de Messages) - Projet Lab, Avantages, Inconvénients / Limites, Option A : Appels HTTP Asynchrones (Non-bloquants), Option B : Utilisation de FrankenPHP / Swoole (Recommandé pour les conteneurs continus) (+1 more)

### Community 104 - "Documentation Kusanagi"
Cohesion: 0.20
Nodes (6): 📋 Améliorations, 🏗️ Architecture Decision Records (ADR), Documentation Kusanagi, 📚 Guides, 🗺️ Roadmap, 🔧 Référence Technique

### Community 105 - "duration"
Cohesion: 0.27
Nodes (3): setup_caches(), setup_http_client_arc(), setup_kube_client_arc()

### Community 106 - "business/security_handlers.rs"
Cohesion: 0.56
Nodes (6): get_security_handler(), get_security_report_handler(), get_security_reports_handler(), get_vulnerabilities_handler(), post_security_scan_handler(), ReportPath

### Community 107 - "Kusanagi JavaScript Architecture"
Cohesion: 0.20
Nodes (9): API Standardisée, Configuration, Kusanagi JavaScript Architecture, Module Pattern, 📊 Modules K8s (Façade), 🔄 Ordre de Chargement, 🎯 Patterns, ⚠️ Renommages Récents (+1 more)

### Community 108 - "Proposition d'Architecture EDA basée sur des Conteneurs Continus - Projet Lab"
Cohesion: 0.22
Nodes (8): 1. Schéma de l'Architecture Container-First, 2. Changements Majeurs et Choix Technologiques, 3. Comparatif : Lambda (Serverless) vs ECS Fargate (Conteneurs Continus), 4. Recommandation pour le Projet Lab, A. Exécution des Microservices (ECS Fargate au lieu de Lambda), B. Consommation des Événements (Workers Laravel continus), C. Gestion du Temps Réel (WebSockets natifs), Proposition d'Architecture EDA basée sur des Conteneurs Continus - Projet Lab

### Community 110 - "pandoc.yaml"
Cohesion: 0.22
Nodes (8): apiVersion, data, kind, server.py, Namespace pandoc, ConfigMap pandoc-api, apiVersion, kind

### Community 111 - "spec"
Cohesion: 0.22
Nodes (9): paths, spec, host, http, ingressClassName, rules, tls, hosts (+1 more)

### Community 112 - "Guide de Migration Kusanagi v0.3.0 🚀"
Cohesion: 0.22
Nodes (8): 1. Suppression du dossier `src/legacy/`, 2. Gestion des Routes, 3. Injection de Dépendances, 🚫 Ce qui a changé (Breaking Changes), 🛠️ Comment ajouter une nouvelle fonctionnalité ?, Guide de Migration Kusanagi v0.3.0 🚀, 🔍 Mapping des anciens modules, 🏗️ Nouvelle Architecture

### Community 113 - "steps"
Cohesion: 0.42
Nodes (9): steps, steps, steps, steps, id, if, name, run (+1 more)

### Community 115 - "📡 API Endpoints"
Cohesion: 0.22
Nodes (9): AI & Chat, 📡 API Endpoints, Core Endpoints, GitOps & Monitoring, Infrastructure, Kubernetes Monitoring, Network Observability, Security (+1 more)

### Community 117 - "ProcessAudioUseCase"
Cohesion: 0.33
Nodes (3): ProcessAudioUseCase, NotificationRepository, TranscriptionRepository

### Community 118 - "get_nodes_status"
Cohesion: 0.36
Nodes (6): calculate_age_from_timestamp(), get_cluster_overview(), get_ingress(), get_nodes_status(), get_pods_status(), get_services()

### Community 119 - "proxmox_compose_handlers.rs"
Cohesion: 0.39
Nodes (4): deploy_compose_handler(), DeployComposeInput, DeployComposeResponse, ServiceDeployResult

### Community 120 - "helpers.rs"
Cohesion: 0.36
Nodes (4): index_handler(), INDEX_HTML, INDEX_HTML_TEMPLATE, log_request()

### Community 121 - "http/security_handlers.rs"
Cohesion: 0.58
Nodes (5): get_security_handler(), get_security_report_handler(), get_security_reports_handler(), get_vulnerabilities_handler(), ReportPath

### Community 122 - "dashboard.js"
Cohesion: 0.22
Nodes (7): AlertsManager, DashboardManager, LocaleManager, LogsManager, MetricsManager, NewsManager, SystemStatusManager

### Community 123 - "manifest.json"
Cohesion: 0.22
Nodes (8): background_color, description, display, icons, name, short_name, start_url, theme_color

### Community 124 - "Kusanagi Architecture"
Cohesion: 0.25
Nodes (5): Adding New Modules, Directory Structure, Kusanagi Architecture, Overview, Testing

### Community 125 - "2. Optimisations Stratégiques (Comment réduire la facture à ~30 $/mois ?)"
Cohesion: 0.25
Nodes (7): 1. Analyse des coûts de l'architecture actuelle (Estimations), 2. Optimisations Stratégiques (Comment réduire la facture à ~30 $/mois ?), 3. Comparatif des Factures mensuelles, Optimisation 1 : Supprimer la NAT Gateway (Gain : ~32,40 $/mois), Optimisation 2 : Supprimer Amazon ElastiCache Redis (Gain : ~12,00 $/mois), Optimisation 3 : Consolider les Microservices en Phase de Lab (Gain : ~18,00 $/mois), Plan d'Optimisation des Coûts AWS - Projet Lab

### Community 126 - "Ingress pandoc"
Cohesion: 0.25
Nodes (8): cert-manager.io/cluster-issuer, nginx.ingress.kubernetes.io/proxy-body-size, nginx.ingress.kubernetes.io/rewrite-target, Ingress pandoc, apiVersion, kind, metadata, annotations

### Community 127 - "selector"
Cohesion: 0.25
Nodes (8): app, port, targetPort, app, matchLabels, spec, ports, selector

### Community 128 - "Service ragecheck"
Cohesion: 0.25
Nodes (7): Namespace ragecheck, Service ragecheck, apiVersion, kind, metadata, apiVersion, kind

### Community 129 - "metadata"
Cohesion: 0.32
Nodes (8): cert-manager.io/cluster-issuer, nginx.ingress.kubernetes.io/rewrite-target, metadata, metadata, annotations, name, namespace, metadata

### Community 130 - "selector"
Cohesion: 0.25
Nodes (8): app, port, targetPort, app, matchLabels, spec, ports, selector

### Community 131 - "deploy"
Cohesion: 0.25
Nodes (8): environment, if, name, needs, runs-on, name, url, deploy

### Community 132 - "a2ui_handlers.rs"
Cohesion: 0.68
Nodes (3): get_a2ui_data_handler(), get_a2ui_surface_handler(), post_a2ui_message_handler()

### Community 133 - "business/chat.rs"
Cohesion: 0.43
Nodes (3): ChatRequest, ChatResponse, post_chat_handler()

### Community 134 - "system.rs"
Cohesion: 0.46
Nodes (6): news(), news_refresh(), news_status(), promote_to_prod_handler(), system_logs(), system_status()

### Community 135 - "containers"
Cohesion: 0.29
Nodes (7): image, livenessProbe, name, ports, readinessProbe, resources, containers

### Community 136 - "spec"
Cohesion: 0.29
Nodes (7): apiVersion, kind, spec, Deployment ragecheck, replicas, strategy, type

### Community 137 - "Migration Guide (Checklist)"
Cohesion: 0.29
Nodes (7): 1. Analyze, 2. Domain, 3. Application, 4. Infrastructure, 5. Interfaces, 6. Cleanup, Migration Guide (Checklist)

### Community 139 - "🎨 Features in Detail"
Cohesion: 0.29
Nodes (7): 1. Real-time Monitoring, 2. GitOps Integration, 3. Security Scanning, 4. Network Observability, 5. AI Assistant, 6. Multi-Infrastructure, 🎨 Features in Detail

### Community 142 - "business/homeassistant_handlers.rs"
Cohesion: 0.62
Nodes (3): get_automations_handler(), get_devices_handler(), get_sensors_handler()

### Community 144 - "http/homeassistant_handlers.rs"
Cohesion: 0.62
Nodes (3): get_automations_handler(), get_devices_handler(), get_sensors_handler()

### Community 146 - "homeassistant_service.rs"
Cohesion: 0.53
Nodes (3): get_ha_automations(), get_ha_devices(), get_ha_sensors()

### Community 147 - "📋 Development Workflow"
Cohesion: 0.33
Nodes (6): Code Quality, 📋 Development Workflow, Prerequisites, Running Locally, Setup, Testing

### Community 148 - "template"
Cohesion: 0.33
Nodes (6): app, labels, restartPolicy, template, metadata, spec

### Community 149 - "🐳 DOCKER SETUP COMPLET"
Cohesion: 0.33
Nodes (5): 1. Version Minimale, 2. Version Complète, Caractéristiques, 🐳 DOCKER SETUP COMPLET, Images Disponibles

### Community 150 - "prometheus"
Cohesion: 0.33
Nodes (6): command, depends_on, image, ports, volumes, prometheus

### Community 151 - "build-docker"
Cohesion: 0.33
Nodes (6): needs, permissions, runs-on, build-docker, contents, packages

### Community 152 - "jobs"
Cohesion: 0.33
Nodes (6): runs-on, name, runs-on, jobs, build-rust, fast-check

### Community 153 - "on"
Cohesion: 0.33
Nodes (6): on, pull_request, push, workflow_dispatch, branches, branches

### Community 155 - "repos"
Cohesion: 0.33
Nodes (5): id, repos, hooks, repo, rev

### Community 156 - "Review: Kusanagi v0.3.0"
Cohesion: 0.33
Nodes (5): Points d'attention, Points forts, Review: Kusanagi v0.3.0, Sécurité, Verdict

### Community 157 - "Tasks"
Cohesion: 0.33
Nodes (6): Architecture Migration, Documentation, Goals, Tasks, Testing & Quality, 🎯 v0.2.1 - Stability & Testing (Current)

### Community 158 - "Features"
Cohesion: 0.33
Nodes (6): Authentication, Authorization, Features, Goals, Security Features, 🔒 v0.4.0 - Security & Authentication

### Community 159 - "Features"
Cohesion: 0.33
Nodes (6): Ecosystem, Enterprise, Features, Goals, Platform, 🚀 v1.0.0 - Production Ready

### Community 160 - "Features"
Cohesion: 0.33
Nodes (6): Features, Goals, Observability, Performance, Storage, 📊 v0.3.0 - Observability & Performance

### Community 162 - "Deployment pandoc"
Cohesion: 0.40
Nodes (5): apiVersion, kind, spec, Deployment pandoc, replicas

### Community 163 - "healthcheck"
Cohesion: 0.40
Nodes (5): retries, start_period, test, timeout, healthcheck

### Community 164 - "🔥 Anti-Patterns à Éviter"
Cohesion: 0.40
Nodes (5): 🔥 Anti-Patterns à Éviter, ❌ Le "Fat Use Case", ❌ Le "Leaky Abstraction", ✅ Solution : Mapping propre, ✅ Solution : Services métier

### Community 165 - "🚀 Quick Start"
Cohesion: 0.40
Nodes (5): Development, Kubernetes Deployment, Prerequisites, Production Deployment, 🚀 Quick Start

### Community 167 - "Key Principles"
Cohesion: 0.40
Nodes (5): 1. Dependency Rule, 2. Refactoring Status, 3. API Endpoints, Key Principles, Refactored Endpoints (using hexagonal architecture)

### Community 169 - "NotificationMessage"
Cohesion: 0.40
Nodes (5): NotificationMessage, Alert, Connected, Heartbeat, Mqtt

### Community 170 - "error-boundary.js"
Cohesion: 0.60
Nodes (3): categorizeError(), determineErrorSeverity(), reportError()

### Community 171 - "utils.js"
Cohesion: 0.60
Nodes (3): addChatMessage(), handleChatKeypress(), sendChatMessage()

### Community 172 - "Consequences"
Cohesion: 0.50
Nodes (4): Consequences, Negative, Neutral, Positive

### Community 173 - "Étape 1 : Analyse (5 min)"
Cohesion: 0.50
Nodes (4): 1.1 Identifier le fichier legacy, 1.2 Identifier les dépendances externes, 1.3 Identifier les structs métiers, Étape 1 : Analyse (5 min)

### Community 176 - "🧪 Testing Guidelines"
Cohesion: 0.67
Nodes (3): Integration Tests, 🧪 Testing Guidelines, Unit Tests

## Knowledge Gaps
- **59 isolated node(s):** `kusanagi`, `Connected`, `Heartbeat`, `Alert`, `SurfaceUpdate` (+54 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 1067 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **91 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `api_success()` connect `api_success` to `monitoring/mod.rs`, `gpu_handlers.rs`, `system.rs`, `mqtt.rs`, `business/alert_handlers.rs`, `business/homeassistant_handlers.rs`, `http/homeassistant_handlers.rs`, `error.rs`, `business/backup_handlers.rs`, `api_error`, `proxmox_service.rs`, `json`, `statuscode`, `monitoring/cilium.rs`, `core/mcp.rs`, `limits_handlers.rs`, `business/security_handlers.rs`, `proxmox_compose_handlers.rs`, `http/security_handlers.rs`?**
  _High betweenness centrality (0.026) - this node is a cross-community bridge._
- **Are the 85 inferred relationships involving `api_success()` (e.g. with `get_alerts_handler()` and `get_backups_handler()`) actually correct?**
  _`api_success()` has 85 INFERRED edges - model-reasoned connections that need verification._
- **What connects `kusanagi`, `Connected`, `Heartbeat` to the rest of the system?**
  _59 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `news_service.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.05287128712871287 - nodes in this community are weakly interconnected._
- **Why does `prometheus` connect `prometheus` to `core/mod.rs`, `kusanagi`?**
  _High betweenness centrality (0.024) - this node is a cross-community bridge._
- **Are the 76 inferred relationships involving `api_error()` (e.g. with `get_alerts_handler()` and `get_backups_handler()`) actually correct?**
  _`api_error()` has 76 INFERRED edges - model-reasoned connections that need verification._
- **Should `repository_tests.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.0563165905631659 - nodes in this community are weakly interconnected._