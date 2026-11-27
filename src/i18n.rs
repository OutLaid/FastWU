pub use crate::config::Language;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageFileRole {
    Single,
    CheckpointPrerequisite,
    MainUpdate,
    CheckpointBundle,
}

pub struct Strings {
    pub app_title: &'static str,
    pub nav_updates: &'static str,
    pub nav_iso: &'static str,
    pub nav_history: &'static str,
    pub nav_maintenance: &'static str,
    pub nav_settings: &'static str,
    #[allow(dead_code)]
    pub status_ready: &'static str,
    pub status_working: &'static str,
    pub manual_control_badge: &'static str,

    // Pending Reboot Banner & Confirmation
    pub reboot_banner_title: &'static str,
    pub reboot_banner_desc: &'static str,
    pub reboot_now_btn: &'static str,
    pub reboot_confirm_title: &'static str,
    pub reboot_confirm_body: &'static str,
    pub btn_cancel: &'static str,
    pub btn_confirm_reboot: &'static str,
    pub error_code_label: &'static str,

    // Updates View
    pub updates_title: &'static str,
    pub updates_subtitle: &'static str,
    pub btn_check_updates: &'static str,
    pub btn_download_install_selected: &'static str,
    pub btn_download_only_action: &'static str,
    pub btn_card_download_install: &'static str,
    pub btn_card_download: &'static str,
    pub tooltip_select_updates_first: &'static str,
    pub tooltip_download_only_catalog: &'static str,
    pub preview_excluded_hint: &'static str,
    pub preview_excluded_found_prefix: &'static str,
    pub btn_include_preview: &'static str,
    pub chk_download_only: &'static str,
    pub btn_install_local: &'static str,
    pub kb_search_title: &'static str,
    pub kb_search_hint: &'static str,
    pub btn_search_catalog: &'static str,
    pub updates_empty_title: &'static str,
    pub updates_empty_desc: &'static str,
    pub updates_found_header: &'static str,
    pub btn_select_all: &'static str,
    pub btn_deselect_all: &'static str,
    pub btn_kb_info: &'static str,
    pub btn_hide_update: &'static str,
    pub cat_security: &'static str,
    pub cat_cumulative: &'static str,
    pub cat_preview: &'static str,
    pub cat_driver: &'static str,
    pub cat_defender: &'static str,
    pub cat_other: &'static str,
    pub size_unknown: &'static str,
    pub manual_catalog_badge: &'static str,
    pub catalog_fallback_title: &'static str,
    pub catalog_fallback_desc: &'static str,
    pub btn_install_via_wua: &'static str,
    pub btn_pause: &'static str,
    pub btn_resume: &'static str,
    pub btn_cancel_download: &'static str,
    pub btn_open_folder: &'static str,
    pub status_paused: &'static str,
    pub eta_label: &'static str,
    pub metered_modal_title: &'static str,
    pub metered_modal_body: &'static str,
    pub btn_continue_download: &'static str,

    // ISO Recovery View
    pub iso_title: &'static str,
    pub iso_subtitle: &'static str,
    pub iso_auto_title: &'static str,
    pub iso_auto_desc: &'static str,
    pub btn_auto_download_iso: &'static str,
    pub btn_open_iso_page: &'static str,
    pub iso_blocked_prefix: &'static str,
    pub iso_blocked_suffix: &'static str,
    pub iso_manual_title: &'static str,
    pub iso_manual_url_label: &'static str,
    pub iso_manual_url_hint: &'static str,
    pub btn_download_from_url: &'static str,
    pub btn_select_local_iso: &'static str,
    pub iso_selected_file_none: &'static str,
    pub btn_launch_iso_repair: &'static str,
    pub btn_dismount_iso: &'static str,
    pub iso_mounted_badge: &'static str,
    pub iso_confirm_title: &'static str,
    pub iso_confirm_body: &'static str,
    pub iso_confirm_auto_upgrade: &'static str,
    pub iso_disk_requirement: &'static str,

    // Installed & Hidden View
    pub history_title: &'static str,
    pub history_subtitle: &'static str,
    pub tab_installed: &'static str,
    pub tab_hidden: &'static str,
    pub history_search_hint: &'static str,
    pub btn_refresh: &'static str,
    pub btn_uninstall: &'static str,
    pub btn_unhide: &'static str,
    pub uninstall_confirm_title: &'static str,
    pub uninstall_confirm_body: &'static str,
    pub installed_empty: &'static str,
    pub hidden_empty: &'static str,

    // Maintenance View
    pub maintenance_title: &'static str,
    pub maintenance_subtitle: &'static str,
    pub maint_reset_wu_title: &'static str,
    pub maint_reset_wu_desc: &'static str,
    pub btn_reset_wu: &'static str,
    pub maint_dism_title: &'static str,
    pub maint_dism_desc: &'static str,
    pub btn_run_dism: &'static str,
    pub maint_sfc_title: &'static str,
    pub maint_sfc_desc: &'static str,
    pub btn_run_sfc: &'static str,
    pub maint_winsxs_title: &'static str,
    pub maint_winsxs_desc: &'static str,
    pub maint_winsxs_note: &'static str,
    pub btn_run_winsxs: &'static str,
    pub maint_pause_title: &'static str,
    pub maint_pause_desc: &'static str,
    pub maint_pause_weeks_label: &'static str,
    pub btn_pause_wu: &'static str,
    pub btn_resume_wu: &'static str,
    pub maint_pause_status_active: &'static str,
    pub maint_pause_inactive: &'static str,
    pub auto_reboot_title: &'static str,
    pub auto_reboot_body: &'static str,
    pub btn_cancel_reboot: &'static str,
    pub toast_bg_updates_title: &'static str,
    pub toast_task_done_title: &'static str,
    pub toast_task_failed_title: &'static str,

    // Settings View
    pub settings_title: &'static str,
    pub settings_subtitle: &'static str,
    pub settings_appearance_title: &'static str,
    pub settings_theme_label: &'static str,
    pub theme_system: &'static str,
    pub theme_light: &'static str,
    pub theme_dark: &'static str,
    pub settings_language_label: &'static str,
    pub settings_categories_title: &'static str,
    pub settings_cat_defender: &'static str,
    pub settings_cat_drivers: &'static str,
    pub settings_cat_preview: &'static str,
    pub settings_download_title: &'static str,
    pub settings_engine_label: &'static str,
    pub engine_native: &'static str,
    pub engine_aria2: &'static str,
    pub settings_threads_label: &'static str,
    pub settings_speed_limit_label: &'static str,
    pub settings_proxy_label: &'static str,
    pub settings_proxy_hint: &'static str,
    pub settings_cache_dir_label: &'static str,
    pub btn_browse_folder: &'static str,
    pub aria2_status_label: &'static str,
    pub aria2_status_installed: &'static str,
    pub aria2_status_missing: &'static str,
    pub btn_download_aria2: &'static str,
    pub aria2_missing_hint: &'static str,
    pub settings_auto_delete_cache: &'static str,
    pub settings_safety_title: &'static str,
    pub settings_warn_metered: &'static str,
    pub settings_create_restore_point: &'static str,
    pub settings_auto_reboot: &'static str,
    pub settings_tray_title: &'static str,
    pub settings_minimize_to_tray: &'static str,
    pub settings_background_check: &'static str,
    pub settings_background_interval: &'static str,
    pub settings_background_note: &'static str,
    pub interval_12h: &'static str,
    pub interval_24h: &'static str,
    pub interval_weekly: &'static str,
    pub settings_about_title: &'static str,
    pub settings_os_label: &'static str,
    pub settings_data_dir_label: &'static str,
    pub settings_pending_reboot_label: &'static str,
    pub reboot_status_pending: &'static str,
    pub reboot_status_clear: &'static str,
    pub settings_disk_space_label: &'static str,
    pub settings_metered_label: &'static str,
    pub metered_yes: &'static str,
    pub metered_no: &'static str,
    pub metered_unknown: &'static str,
    pub btn_refresh_diagnostics: &'static str,
    pub btn_copy_debug_report: &'static str,
    pub debug_report_copied: &'static str,
    pub btn_check_self_update: &'static str,
    pub self_update_not_configured_note: &'static str,
    pub self_update_available_prefix: &'static str,
    pub self_update_up_to_date: &'static str,
    pub btn_open_release_page: &'static str,

    // Tray Menu
    pub tray_show: &'static str,
    pub tray_check_updates: &'static str,
    pub tray_exit: &'static str,

    // Overhaul / Structured Localization Additions
    pub size_via_catalog: &'static str,
    pub size_checking: &'static str,
    pub method_catalog_dism: &'static str,
    pub method_wua: &'static str,
    pub catalog_preview_badge: &'static str,
    pub checkpoint_files_prefix: &'static str,
    pub checkpoint_files_suffix: &'static str,
    pub os_detecting: &'static str,
    pub reboot_reason_cbs: &'static str,
    pub reboot_reason_wu: &'static str,
    pub btn_dismiss: &'static str,
    pub btn_cancel_task: &'static str,
    pub filter_wu_packages: &'static str,
    pub filter_iso_image: &'static str,
    pub pkg_state_installed: &'static str,
    pub pkg_state_pending: &'static str,
    pub pkg_state_superseded: &'static str,
    pub pkg_state_staged: &'static str,
    pub unit_sec: &'static str,
    pub unit_min: &'static str,
    pub unit_hr: &'static str,
    pub unit_b: &'static str,
    pub unit_kb: &'static str,
    pub unit_mb: &'static str,
    pub unit_gb: &'static str,
    pub unit_mb_s: &'static str,
    pub unit_mbps: &'static str,
    pub toggle_on: &'static str,
    pub toggle_off: &'static str,
}

static EN: Strings = Strings {
    app_title: "FastWU",
    nav_updates: "Updates",
    nav_iso: "Recovery ISO",
    nav_history: "Installed & Hidden",
    nav_maintenance: "Maintenance",
    nav_settings: "Settings",
    status_ready: "Ready",
    status_working: "Working",
    manual_control_badge: "Manual Control",

    reboot_banner_title: "Pending System Reboot Detected",
    reboot_banner_desc: "Windows requires a restart to finalize pending updates before installing additional packages.",
    reboot_now_btn: "Reboot Now",
    reboot_confirm_title: "Restart Windows Now?",
    reboot_confirm_body: "Save your open work before restarting. FastWU will trigger an immediate Windows reboot (shutdown /r /t 0).",
    btn_cancel: "Cancel",
    btn_confirm_reboot: "Restart Now",
    error_code_label: "Recognized Error",

    updates_title: "Windows Updates",
    updates_subtitle: "Discover via Windows Update Agent, accelerate downloads via Microsoft Update Catalog, and install cleanly with DISM.",
    btn_check_updates: "Check for Updates",
    btn_download_install_selected: "Download & Install Selected",
    btn_download_only_action: "Download Selected",
    btn_card_download_install: "Download & Install",
    btn_card_download: "Download",
    tooltip_select_updates_first: "Select one or more updates below, or click Download & Install on an individual card.",
    tooltip_download_only_catalog: "Download Only applies to Microsoft Update Catalog (KB) packages.",
    preview_excluded_hint: "Optional & Preview updates are currently excluded.",
    preview_excluded_found_prefix: "Optional & Preview updates hidden",
    btn_include_preview: "Include Preview Updates",
    chk_download_only: "Download Only (verify & save without installing)",
    btn_install_local: "Install Local .msu / .cab...",
    kb_search_title: "Manual KB Catalog Lookup",
    kb_search_hint: "Enter KB number (e.g. KB5044285)",
    btn_search_catalog: "Search Catalog",
    updates_empty_title: "No updates queued",
    updates_empty_desc: "Click \"Check for Updates\" or search for a specific KB number above. FastWU never installs updates automatically.",
    updates_found_header: "Available Updates",
    btn_select_all: "Select All",
    btn_deselect_all: "Clear",
    btn_kb_info: "KB Info",
    btn_hide_update: "Hide",
    cat_security: "Security",
    cat_cumulative: "Cumulative",
    cat_preview: "Preview / Optional",
    cat_driver: "Driver",
    cat_defender: "Defender",
    cat_other: "Other",
    size_unknown: "Size varies",
    manual_catalog_badge: "Catalog Lookup",
    catalog_fallback_title: "Unavailable in Microsoft Update Catalog",
    catalog_fallback_desc: "The selected KB(s) were not matched in the Catalog. You can install them directly via Windows Update Agent (WUA):",
    btn_install_via_wua: "Install via Windows Update (WUA)",
    btn_pause: "Pause",
    btn_resume: "Resume",
    btn_cancel_download: "Cancel",
    btn_open_folder: "Open Folder",
    status_paused: "Paused",
    eta_label: "ETA",
    metered_modal_title: "Metered Network Connection Detected",
    metered_modal_body: "You are currently on a metered connection. Continuing this download may incur carrier data charges.",
    btn_continue_download: "Continue Download",

    iso_title: "Windows ISO In-Place Recovery",
    iso_subtitle: "Repair corrupted system components while keeping personal files and applications intact.",
    iso_auto_title: "Automatic Language-Matched ISO",
    iso_auto_desc: "Detects your Windows edition, architecture, and UI language for an official in-place repair image.",
    btn_auto_download_iso: "Download Official ISO",
    btn_open_iso_page: "Open Official Microsoft ISO Page",
    iso_blocked_prefix: "Microsoft blocked the automated download session",
    iso_blocked_suffix: "Click \"Open Official Microsoft ISO Page\" to generate a browser link, or paste a direct ISO URL below.",
    iso_manual_title: "Manual ISO Sources",
    iso_manual_url_label: "Direct ISO URL",
    iso_manual_url_hint: "https://...",
    btn_download_from_url: "Download URL",
    btn_select_local_iso: "Select Local .iso File...",
    iso_selected_file_none: "No local .iso file selected.",
    btn_launch_iso_repair: "Mount & Start In-Place Repair",
    btn_dismount_iso: "Dismount ISO",
    iso_mounted_badge: "ISO Mounted",
    iso_confirm_title: "Start Windows In-Place Repair?",
    iso_confirm_body: "FastWU will mount the ISO, verify Microsoft's Authenticode signature on setup.exe, and start Windows Setup.",
    iso_confirm_auto_upgrade: "Automatic upgrade mode (/Auto Upgrade /DynamicUpdate Disable)",
    iso_disk_requirement: "Requires at least 25 GB free space on C: and Microsoft Authenticode verification of setup.exe.",

    history_title: "Installed & Hidden Updates",
    history_subtitle: "Inspect installed KBs for rollback or manage updates hidden from Windows Update.",
    tab_installed: "Installed Updates",
    tab_hidden: "Hidden Updates",
    history_search_hint: "Filter by KB, package name, or title...",
    btn_refresh: "Refresh",
    btn_uninstall: "Uninstall",
    btn_unhide: "Unhide",
    uninstall_confirm_title: "Uninstall Windows Update Package?",
    uninstall_confirm_body: "FastWU will run DISM /Remove-Package for the selected package. Uninstalling updates may require a system restart.",
    installed_empty: "Click Refresh to enumerate installed Windows update packages.",
    hidden_empty: "No hidden updates loaded. Hidden updates appear here for one-click unhide.",

    maintenance_title: "System Maintenance",
    maintenance_subtitle: "Repair Windows Update components, verify system files, reclaim WinSxS storage, or pause automatic updates.",
    maint_reset_wu_title: "Reset Windows Update Cache",
    maint_reset_wu_desc: "Stops update services, clears SoftwareDistribution and catroot2 caches, and restarts services.",
    btn_reset_wu: "Reset Cache",
    maint_dism_title: "DISM Component Store Repair",
    maint_dism_desc: "Runs DISM /Online /Cleanup-Image /RestoreHealth to repair damaged system image files.",
    btn_run_dism: "Run RestoreHealth",
    maint_sfc_title: "System File Checker",
    maint_sfc_desc: "Runs sfc /scannow to verify and restore protected Windows system files.",
    btn_run_sfc: "Run SFC Scan",
    maint_winsxs_title: "WinSxS Component Cleanup",
    maint_winsxs_desc: "Runs DISM /Online /Cleanup-Image /StartComponentCleanup to reclaim gigabytes of superseded update data.",
    maint_winsxs_note: "Note: Avoid running /StartComponentCleanup right before installing offline Checkpoint .msu bundles, as DISM requires baseline WinSxS components.",
    btn_run_winsxs: "Clean WinSxS",
    maint_pause_title: "Pause Windows Automatic Updates",
    maint_pause_desc: "Pauses standard Windows automatic updates for 1 to 5 weeks via native Windows Update UX policies.",
    maint_pause_weeks_label: "Duration (weeks)",
    btn_pause_wu: "Pause Updates",
    btn_resume_wu: "Resume Updates",
    maint_pause_status_active: "Windows automatic updates paused until:",
    maint_pause_inactive: "Windows automatic updates are currently active (not paused).",
    auto_reboot_title: "Restarting Windows Soon",
    auto_reboot_body: "Installation completed and requires a restart (exit code 3010). Windows will reboot in:",
    btn_cancel_reboot: "Cancel Auto-Reboot",
    toast_bg_updates_title: "Windows Updates Available",
    toast_task_done_title: "FastWU Completed",
    toast_task_failed_title: "FastWU Action Failed",

    settings_title: "Settings",
    settings_subtitle: "Configure theme, language, update categories, download engine, safety checks, and diagnostics.",
    settings_appearance_title: "Appearance & Language",
    settings_theme_label: "Color Theme",
    theme_system: "System (Windows)",
    theme_light: "Light",
    theme_dark: "Dark",
    settings_language_label: "Language",
    settings_categories_title: "Update Categories",
    settings_cat_defender: "Include Windows Defender Intelligence Updates",
    settings_cat_drivers: "Include Driver Updates",
    settings_cat_preview: "Include Optional / Preview Updates",
    settings_download_title: "Download Engine & Network",
    settings_engine_label: "Download Engine",
    engine_native: "Native Rust Multi-Threaded",
    engine_aria2: "aria2c (Opt-in)",
    settings_threads_label: "Threads per file",
    settings_speed_limit_label: "Speed limit (MB/s, 0 = unlimited)",
    settings_proxy_label: "Proxy URL (HTTP/HTTPS/SOCKS5)",
    settings_proxy_hint: "http://127.0.0.1:8080",
    settings_cache_dir_label: "Download Cache Folder (blank = default ./cache)",
    btn_browse_folder: "Browse...",
    aria2_status_label: "aria2c Tool",
    aria2_status_installed: "Installed",
    aria2_status_missing: "Not installed",
    btn_download_aria2: "Download aria2c",
    aria2_missing_hint: "Install aria2c first or FastWU will automatically fall back to the Native Rust engine.",
    settings_auto_delete_cache: "Delete .msu/.cab files automatically after installation (ignored in Download Only mode)",
    settings_safety_title: "Safety & Behavior",
    settings_warn_metered: "Warn before downloading >100 MB or ISOs on a Metered Connection",
    settings_create_restore_point: "Create a System Restore Point before DISM install or uninstall",
    settings_auto_reboot: "Auto-reboot after installation when reboot is required (30s countdown)",
    settings_tray_title: "System Tray & Background Schedule",
    settings_minimize_to_tray: "Minimize to system tray when closing the window",
    settings_background_check: "Enable background update notification check (Task Scheduler)",
    settings_background_interval: "Background check interval",
    settings_background_note: "Strictly disabled by default. Only checks for updates and shows a notification; never auto-downloads or installs.",
    interval_12h: "Every 12 hours",
    interval_24h: "Every 24 hours",
    interval_weekly: "Weekly",
    settings_about_title: "System Info & Diagnostics",
    settings_os_label: "Operating System",
    settings_data_dir_label: "Config & Log Folder",
    settings_pending_reboot_label: "Pending Reboot",
    reboot_status_pending: "Pending",
    reboot_status_clear: "None detected",
    settings_disk_space_label: "System Drive Free Space",
    settings_metered_label: "Network Connection",
    metered_yes: "Metered",
    metered_no: "Unrestricted",
    metered_unknown: "Unknown",
    btn_refresh_diagnostics: "Refresh Diagnostics",
    btn_copy_debug_report: "Copy GitHub Debug Report",
    debug_report_copied: "Sanitized Markdown debug report copied to clipboard.",
    btn_check_self_update: "Check for FastWU Updates",
    self_update_not_configured_note: "Pre-release local build — GitHub release channel is not configured yet.",
    self_update_available_prefix: "Update available",
    self_update_up_to_date: "FastWU is up to date.",
    btn_open_release_page: "Open Release Page",

    tray_show: "Show FastWU",
    tray_check_updates: "Check for Updates",
    tray_exit: "Exit",

    size_via_catalog: "Size via Catalog",
    size_checking: "Checking size...",
    method_catalog_dism: "Catalog + DISM",
    method_wua: "WUA",
    catalog_preview_badge: "Catalog Preview",
    checkpoint_files_prefix: "Checkpoint",
    checkpoint_files_suffix: "files",
    os_detecting: "Detecting...",
    reboot_reason_cbs: "CBS RebootPending",
    reboot_reason_wu: "Windows Update RebootRequired",
    btn_dismiss: "Dismiss",
    btn_cancel_task: "Cancel",
    filter_wu_packages: "Windows Update Packages",
    filter_iso_image: "Windows ISO Image",
    pkg_state_installed: "Installed",
    pkg_state_pending: "Install Pending",
    pkg_state_superseded: "Superseded",
    pkg_state_staged: "Staged",
    unit_sec: "s",
    unit_min: "m",
    unit_hr: "h",
    unit_b: "B",
    unit_kb: "KB",
    unit_mb: "MB",
    unit_gb: "GB",
    unit_mb_s: "MB/s",
    unit_mbps: "Mbps",
    toggle_on: "On",
    toggle_off: "Off",
};

static RU: Strings = Strings {
    app_title: "FastWU",
    nav_updates: "Обновления",
    nav_iso: "Восстановление ISO",
    nav_history: "Установленные и скрытые",
    nav_maintenance: "Обслуживание",
    nav_settings: "Настройки",
    status_ready: "Готово",
    status_working: "Выполняется",
    manual_control_badge: "Ручной режим",

    reboot_banner_title: "Требуется перезагрузка Windows",
    reboot_banner_desc: "Чтобы корректно завершить текущие изменения и установить новые пакеты, перезагрузите компьютер.",
    reboot_now_btn: "Перезагрузить",
    reboot_confirm_title: "Перезагрузить Windows сейчас?",
    reboot_confirm_body: "Сохраните открытые документы перед перезапуском. FastWU выполнит немедленную перезагрузку системы (shutdown /r /t 0).",
    btn_cancel: "Отмена",
    btn_confirm_reboot: "Перезагрузить сейчас",
    error_code_label: "Распознанная ошибка",

    updates_title: "Обновления Windows",
    updates_subtitle: "Поиск через Windows Update Agent, многопоточная загрузка из Microsoft Update Catalog и установка через DISM.",
    btn_check_updates: "Проверить обновления",
    btn_download_install_selected: "Скачать и установить выбранные",
    btn_download_only_action: "Скачать выбранные",
    btn_card_download_install: "Скачать и установить",
    btn_card_download: "Скачать",
    tooltip_select_updates_first: "Отметьте одно или несколько обновлений ниже или нажмите «Скачать и установить» на карточке.",
    tooltip_download_only_catalog: "Режим «Только скачать» доступен только для пакетов KB из каталога Microsoft Update.",
    preview_excluded_hint: "Необязательные и предварительные обновления (Preview) сейчас скрыты.",
    preview_excluded_found_prefix: "Скрыто обновлений Preview",
    btn_include_preview: "Включить Preview",
    chk_download_only: "Только скачать (проверить подпись и сохранить без установки)",
    btn_install_local: "Установить локальный .msu / .cab...",
    kb_search_title: "Ручной поиск KB в каталоге",
    kb_search_hint: "Введите номер KB (например, KB5044285)",
    btn_search_catalog: "Найти в каталоге",
    updates_empty_title: "Список обновлений пуст",
    updates_empty_desc: "Нажмите «Проверить обновления» или найдите нужный KB вручную выше. FastWU ничего не устанавливает без вашего согласия.",
    updates_found_header: "Доступные обновления",
    btn_select_all: "Выбрать все",
    btn_deselect_all: "Снять выделение",
    btn_kb_info: "Справка KB",
    btn_hide_update: "Скрыть",
    cat_security: "Безопасность",
    cat_cumulative: "Накопительное",
    cat_preview: "Предварительное / Необяз.",
    cat_driver: "Драйвер",
    cat_defender: "Defender",
    cat_other: "Прочее",
    size_unknown: "Размер не указан",
    manual_catalog_badge: "Из каталога",
    catalog_fallback_title: "Не найдено в каталоге Microsoft Update",
    catalog_fallback_desc: "Выбранные KB не найдены в каталоге. Вы можете установить их напрямую через агент Windows Update (WUA):",
    btn_install_via_wua: "Установить через Windows Update (WUA)",
    btn_pause: "Пауза",
    btn_resume: "Продолжить",
    btn_cancel_download: "Отменить",
    btn_open_folder: "Открыть папку",
    status_paused: "На паузе",
    eta_label: "Осталось",
    metered_modal_title: "Обнаружено лимитное подключение",
    metered_modal_body: "Сейчас используется лимитная сеть. Продолжение загрузки может привести к расходу трафика по тарифу.",
    btn_continue_download: "Продолжить загрузку",

    iso_title: "Восстановление Windows через ISO (In-Place)",
    iso_subtitle: "Восстановление системных компонентов с сохранением личных файлов и установленных программ.",
    iso_auto_title: "Официальный ISO под язык системы",
    iso_auto_desc: "Определяет редакцию, архитектуру и язык интерфейса Windows для подбора образа восстановления.",
    btn_auto_download_iso: "Скачать официальный ISO",
    btn_open_iso_page: "Открыть официальную страницу ISO Microsoft",
    iso_blocked_prefix: "Сервер Microsoft отклонил автоматическую сессию загрузки",
    iso_blocked_suffix: "Нажмите «Открыть официальную страницу ISO Microsoft» или вставьте прямую ссылку ниже.",
    iso_manual_title: "Ручной выбор источника ISO",
    iso_manual_url_label: "Прямая ссылка на ISO",
    iso_manual_url_hint: "https://...",
    btn_download_from_url: "Скачать по ссылке",
    btn_select_local_iso: "Выбрать локальный .iso...",
    iso_selected_file_none: "Локальный .iso файл не выбран.",
    btn_launch_iso_repair: "Смонтировать и запустить восстановление",
    btn_dismount_iso: "Отмонтировать ISO",
    iso_mounted_badge: "ISO смонтирован",
    iso_confirm_title: "Запустить восстановление Windows из ISO?",
    iso_confirm_body: "FastWU смонтирует образ, проверит цифровую подпись Microsoft на setup.exe и запустит установку поверх системы.",
    iso_confirm_auto_upgrade: "Автоматический режим (/Auto Upgrade /DynamicUpdate Disable)",
    iso_disk_requirement: "Требуется не менее 25 ГБ на диске C: и проверка цифровой подписи Microsoft для setup.exe.",

    history_title: "Установленные и скрытые обновления",
    history_subtitle: "Просмотр и откат установленных KB, а также управление скрытыми обновлениями.",
    tab_installed: "Установленные",
    tab_hidden: "Скрытые",
    history_search_hint: "Фильтр по KB, имени пакета или названию...",
    btn_refresh: "Обновить",
    btn_uninstall: "Удалить",
    btn_unhide: "Показать снова",
    uninstall_confirm_title: "Удалить пакет обновления Windows?",
    uninstall_confirm_body: "FastWU выполнит DISM /Remove-Package для выбранного пакета. Для завершения может потребоваться перезагрузка.",
    installed_empty: "Нажмите «Обновить», чтобы получить список установленных пакетов Windows.",
    hidden_empty: "Скрытые обновления отсутствуют или ещё не загружены.",

    maintenance_title: "Обслуживание системы",
    maintenance_subtitle: "Сброс кэша Центра обновления, восстановление хранилища компонентов, проверка файлов и пауза обновлений.",
    maint_reset_wu_title: "Сбросить кэш Центра обновления",
    maint_reset_wu_desc: "Останавливает службы обновлений, очищает SoftwareDistribution и catroot2 и запускает службы заново.",
    btn_reset_wu: "Сбросить кэш",
    maint_dism_title: "Восстановление образа DISM",
    maint_dism_desc: "Запускает DISM /Online /Cleanup-Image /RestoreHealth для починки повреждённых компонентов системы.",
    btn_run_dism: "Запустить RestoreHealth",
    maint_sfc_title: "Проверка системных файлов (SFC)",
    maint_sfc_desc: "Запускает sfc /scannow для проверки и восстановления защищённых файлов Windows.",
    btn_run_sfc: "Запустить SFC",
    maint_winsxs_title: "Очистка хранилища WinSxS",
    maint_winsxs_desc: "Запускает DISM /Online /Cleanup-Image /StartComponentCleanup и освобождает гигабайты от старых версий файлов.",
    maint_winsxs_note: "Примечание: не запускайте /StartComponentCleanup непосредственно перед офлайн-установкой пакетов Checkpoint (.msu), так как DISM требуются базовые компоненты WinSxS.",
    btn_run_winsxs: "Очистить WinSxS",
    maint_pause_title: "Приостановить стандартный Центр обновления",
    maint_pause_desc: "Откладывает автоматическое обновление Windows на 1–5 недель через штатные параметры Windows Update UX.",
    maint_pause_weeks_label: "Срок (недель)",
    btn_pause_wu: "Приостановить",
    btn_resume_wu: "Возобновить",
    maint_pause_status_active: "Автообновления Windows приостановлены до:",
    maint_pause_inactive: "Автоматические обновления Windows активны (пауза не задана).",
    auto_reboot_title: "Скорая перезагрузка Windows",
    auto_reboot_body: "Установка завершена и требует перезагрузки (код 3010). Перезапуск через:",
    btn_cancel_reboot: "Отменить автоперезагрузку",
    toast_bg_updates_title: "Доступны обновления Windows",
    toast_task_done_title: "Операция FastWU завершена",
    toast_task_failed_title: "Ошибка операции FastWU",

    settings_title: "Настройки",
    settings_subtitle: "Выбор темы, языка, категорий обновлений, движка загрузки, проверок безопасности и диагностики.",
    settings_appearance_title: "Внешний вид и язык",
    settings_theme_label: "Цветовая тема",
    theme_system: "Системная (Windows)",
    theme_light: "Светлая",
    theme_dark: "Тёмная",
    settings_language_label: "Язык интерфейса",
    settings_categories_title: "Категории обновлений",
    settings_cat_defender: "Включать обновления баз Windows Defender",
    settings_cat_drivers: "Включать обновления драйверов",
    settings_cat_preview: "Включать необязательные и предварительные обновления (Preview)",
    settings_download_title: "Загрузка и сеть",
    settings_engine_label: "Движок загрузки",
    engine_native: "Встроенный многопоточный (Rust)",
    engine_aria2: "aria2c (по выбору)",
    settings_threads_label: "Потоков на файл",
    settings_speed_limit_label: "Лимит скорости (МБ/с, 0 = без лимита)",
    settings_proxy_label: "Прокси (HTTP/HTTPS/SOCKS5)",
    settings_proxy_hint: "http://127.0.0.1:8080",
    settings_cache_dir_label: "Папка кэша (пусто = по умолчанию ./cache)",
    btn_browse_folder: "Обзор...",
    aria2_status_label: "Утилита aria2c",
    aria2_status_installed: "Установлена",
    aria2_status_missing: "Не установлена",
    btn_download_aria2: "Скачать aria2c",
    aria2_missing_hint: "Сначала скачайте aria2c, иначе FastWU автоматически использует встроенный движок Rust.",
    settings_auto_delete_cache: "Удалять .msu/.cab после успешной установки (не действует в режиме «Только скачать»)",
    settings_safety_title: "Безопасность и поведение",
    settings_warn_metered: "Предупреждать при загрузке >100 МБ или ISO через лимитное подключение",
    settings_create_restore_point: "Создавать точку восстановления системы перед установкой/удалением через DISM",
    settings_auto_reboot: "Автоперезагрузка после установки, если требуется (таймер 30 сек)",
    settings_tray_title: "Трей и фоновое расписание",
    settings_minimize_to_tray: "Сворачивать в системный трей при закрытии окна",
    settings_background_check: "Включить фоновую проверку обновлений (Планировщик задач)",
    settings_background_interval: "Интервал фоновой проверки",
    settings_background_note: "Строго отключено по умолчанию. Только проверяет обновления и показывает уведомление, без автоустановки.",
    interval_12h: "Каждые 12 часов",
    interval_24h: "Каждые 24 часа",
    interval_weekly: "Еженедельно",
    settings_about_title: "О системе и диагностика",
    settings_os_label: "Операционная система",
    settings_data_dir_label: "Папка конфигурации и логов",
    settings_pending_reboot_label: "Ожидание перезагрузки",
    reboot_status_pending: "Требуется",
    reboot_status_clear: "Не требуется",
    settings_disk_space_label: "Свободно на системном диске",
    settings_metered_label: "Тип подключения к сети",
    metered_yes: "Лимитное",
    metered_no: "Безлимитное",
    metered_unknown: "Неизвестно",
    btn_refresh_diagnostics: "Обновить диагностику",
    btn_copy_debug_report: "Скопировать отчёт для GitHub",
    debug_report_copied: "Обезличенный Markdown-отчёт скопирован в буфер обмена.",
    btn_check_self_update: "Проверить обновления FastWU",
    self_update_not_configured_note: "Локальная предрелизная сборка — репозиторий релизов GitHub ещё не настроен.",
    self_update_available_prefix: "Доступно обновление",
    self_update_up_to_date: "Установлена актуальная версия FastWU.",
    btn_open_release_page: "Открыть страницу релиза",

    tray_show: "Открыть FastWU",
    tray_check_updates: "Проверить обновления",
    tray_exit: "Выход",

    size_via_catalog: "Размер из каталога",
    size_checking: "Проверка размера...",
    method_catalog_dism: "Каталог + DISM",
    method_wua: "WUA",
    catalog_preview_badge: "Preview из каталога",
    checkpoint_files_prefix: "Контрольная точка",
    checkpoint_files_suffix: "файл.",
    os_detecting: "Определение...",
    reboot_reason_cbs: "Ожидание перезагрузки CBS",
    reboot_reason_wu: "Требуется перезагрузка Windows Update",
    btn_dismiss: "Скрыть",
    btn_cancel_task: "Отмена",
    filter_wu_packages: "Пакеты обновлений Windows",
    filter_iso_image: "Образ диска Windows ISO",
    pkg_state_installed: "Установлен",
    pkg_state_pending: "Ожидает установки",
    pkg_state_superseded: "Заменён",
    pkg_state_staged: "Подготовлен",
    unit_sec: "с",
    unit_min: "м",
    unit_hr: "ч",
    unit_b: "Б",
    unit_kb: "КБ",
    unit_mb: "МБ",
    unit_gb: "ГБ",
    unit_mb_s: "МБ/с",
    unit_mbps: "Мбит/с",
    toggle_on: "Вкл",
    toggle_off: "Выкл",
};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum StatusMessage {
    #[default]
    Empty,
    Raw(String),
    #[allow(dead_code)]
    ScanningWua,
    ScanningWuaCached,
    ScanningWuaOnline,
    WuaScanComplete {
        visible: usize,
        hidden: usize,
    },
    EnterKbQuery,
    SearchingCatalog {
        query: String,
    },
    CatalogNotFound {
        query: String,
        version: String,
        arch: String,
    },
    CatalogFound {
        count: usize,
        query: String,
    },
    HidingUpdate,
    UnhidingUpdate,
    UpdateHidden,
    UpdateUnhidden,
    InstallingWua {
        count: usize,
    },
    WuaInstallComplete {
        succeeded: usize,
        reboot_required: bool,
    },
    WuaInstallPartialFail {
        succeeded: usize,
        failed: usize,
        code: String,
        result_code: i32,
    },
    ResolvingCatalog {
        count: usize,
    },
    ProbingCatalogSizes,
    CatalogFallbackOffered,
    DownloadOnlyCatalogOnly,
    #[allow(dead_code)]
    DownloadingFile {
        index: usize,
        total: usize,
        filename: String,
    },
    PackageHeadline {
        headline: String,
    },
    PackageDownloadDetail {
        index: usize,
        total: usize,
        role: PackageFileRole,
    },
    PackageVerifyDetail {
        index: usize,
        total: usize,
        role: PackageFileRole,
    },
    PackageInstallDetail {
        index: usize,
        total: usize,
        role: PackageFileRole,
    },
    CompactPackageStep {
        label: String,
        index: usize,
        total: usize,
    },
    DownloadOnlyComplete {
        count: usize,
    },
    DownloadCancelled,
    DownloadCancelledPartialSaved,
    OperationCancelled,
    DownloadingAria2 {
        version: String,
    },
    ExtractingAria2,
    Aria2Installed {
        version: String,
        path: String,
    },
    #[allow(dead_code)]
    VerifyingSignature {
        filename: String,
    },
    CreatingRestorePoint,
    #[allow(dead_code)]
    InstallingPackage {
        index: usize,
        total: usize,
        filename: String,
    },
    DismInstallComplete {
        count: usize,
        reboot_required: bool,
        restore_warning: Option<String>,
    },
    ListingInstalledPackages,
    InstalledPackagesLoaded {
        count: usize,
    },
    UninstallingPackage {
        package: String,
    },
    DismUninstallComplete {
        package: String,
        reboot_required: bool,
    },
    DownloadingIso {
        filename: String,
    },
    IsoDownloaded {
        path: String,
    },
    IsoDownloadCancelled,
    InvalidIsoUrl,
    MountingIso,
    IsoLaunched {
        drive: String,
    },
    IsoDismounted,
    MaintStoppingServices,
    MaintClearingCache,
    MaintRestartingServices,
    MaintResetWuComplete,
    MaintRunningDismRestoreHealth,
    MaintDismRestoreHealthComplete,
    MaintDismRestoreHealthFailed {
        code: i32,
        hex: String,
        detail: String,
    },
    MaintRunningWinSxSCleanup,
    MaintWinSxSCleanupComplete,
    MaintWinSxSCleanupFailed {
        code: i32,
        hex: String,
        detail: String,
    },
    MaintRunningSfc,
    MaintSfcComplete {
        detail: String,
    },
    MaintSfcFailed {
        code: i32,
        detail: String,
    },
    WuPausedUntil {
        until: String,
    },
    WuResumed,
    BgScheduleEnabled,
    BgScheduleDisabled,
    BackgroundUpdatesAvailable {
        count: usize,
    },
    SelfUpdateNotConfigured,
    SelfUpdateAvailable {
        tag: String,
    },
    SelfUpdateUpToDate,
    InsufficientSystemDiskSpace {
        drive: String,
        available_bytes: u64,
        required_bytes: u64,
    },
    InsufficientCacheDiskSpace {
        path: String,
        available_bytes: u64,
        required_bytes: u64,
    },
    DismPackageFailed {
        filename: String,
        code: i32,
        hex: String,
        detail: String,
    },
    DismUninstallFailed {
        package: String,
        code: i32,
        hex: String,
        detail: String,
    },
    WuaMatchingUpdates {
        count: usize,
    },
    WuaDownloadingUpdate {
        index: usize,
        total: usize,
        title: String,
    },
    WuaInstallingUpdate {
        index: usize,
        total: usize,
        title: String,
    },
    WuaUpdatesNotFound,
    WuaAlreadyInstalled {
        count: usize,
    },
    WuaActionFailed {
        detail: String,
    },
    ResolvingOfficialIso {
        os_family: String,
        language: String,
    },
    IsoSessionBlocked {
        code: String,
    },
    IsoResolutionFailed {
        detail: String,
    },
    IsoMountFailed {
        detail: String,
    },
    IsoFileMissing {
        path: String,
    },
    LiveAuditProgress {
        step: usize,
        total: usize,
        label_en: String,
        label_ru: String,
    },
}

fn format_gib_localized(bytes: u64, lang: Language) -> String {
    let s = tr(lang);
    let gib = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    format!("{gib:.1} {}", s.unit_gb)
}

impl StatusMessage {
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Empty => true,
            Self::Raw(s) => s.trim().is_empty(),
            _ => false,
        }
    }

    pub fn is_english_log(&self) -> String {
        self.format(Language::En)
    }

    pub fn format(&self, lang: Language) -> String {
        match (self, lang) {
            (Self::Empty, _) => String::new(),
            (Self::Raw(s), _) => s.clone(),

            (Self::ScanningWua, Language::En) => "Scanning Windows Update Agent...".to_string(),
            (Self::ScanningWua, Language::Ru) => {
                "Поиск обновлений через Windows Update Agent...".to_string()
            }

            (Self::ScanningWuaCached, Language::En) => {
                "Checking cached Windows updates...".to_string()
            }
            (Self::ScanningWuaCached, Language::Ru) => {
                "Проверка кэшированных обновлений Windows...".to_string()
            }

            (Self::ScanningWuaOnline, Language::En) => {
                "Syncing with Microsoft Update servers...".to_string()
            }
            (Self::ScanningWuaOnline, Language::Ru) => {
                "Синхронизация с серверами Microsoft Update...".to_string()
            }

            (Self::WuaScanComplete { visible, hidden }, Language::En) => {
                format!("WUA scan complete: {visible} update(s) available ({hidden} hidden).")
            }
            (Self::WuaScanComplete { visible, hidden }, Language::Ru) => {
                format!("Поиск WUA завершён: доступно обновлений — {visible} (скрыто: {hidden}).")
            }

            (Self::EnterKbQuery, Language::En) => {
                "Please enter a KB identifier (for example KB5044285).".to_string()
            }
            (Self::EnterKbQuery, Language::Ru) => {
                "Введите номер KB (например, KB5044285).".to_string()
            }

            (Self::SearchingCatalog { query }, Language::En) => {
                format!("Searching Microsoft Update Catalog for {query}...")
            }
            (Self::SearchingCatalog { query }, Language::Ru) => {
                format!("Поиск {query} в Microsoft Update Catalog...")
            }

            (Self::CatalogNotFound { query, version, arch }, Language::En) => format!(
                "No matching packages found in Microsoft Update Catalog for {query} ({version} {arch})."
            ),
            (Self::CatalogNotFound { query, version, arch }, Language::Ru) => format!(
                "В каталоге Microsoft Update не найдены подходящие пакеты для {query} ({version} {arch})."
            ),

            (Self::CatalogFound { count, query }, Language::En) => {
                format!("Catalog found {count} matching package(s) for {query}.")
            }
            (Self::CatalogFound { count, query }, Language::Ru) => {
                format!("В каталоге найдено пакетов для {query}: {count}.")
            }

            (Self::HidingUpdate, Language::En) => "Hiding update in Windows Update...".to_string(),
            (Self::HidingUpdate, Language::Ru) => {
                "Скрытие обновления в Windows Update...".to_string()
            }
            (Self::UnhidingUpdate, Language::En) => {
                "Unhiding update in Windows Update...".to_string()
            }
            (Self::UnhidingUpdate, Language::Ru) => {
                "Возврат обновления в список Windows Update...".to_string()
            }
            (Self::UpdateHidden, Language::En) => {
                "Update hidden from Windows Update list.".to_string()
            }
            (Self::UpdateHidden, Language::Ru) => {
                "Обновление скрыто из списка Windows Update.".to_string()
            }
            (Self::UpdateUnhidden, Language::En) => {
                "Update restored to active updates list.".to_string()
            }
            (Self::UpdateUnhidden, Language::Ru) => {
                "Обновление возвращено в список доступных.".to_string()
            }

            (Self::InstallingWua { count }, Language::En) => {
                format!("Downloading & installing {count} update(s) via WUA...")
            }
            (Self::InstallingWua { count }, Language::Ru) => {
                format!("Загрузка и установка через WUA ({count})...")
            }

            (Self::WuaInstallComplete { succeeded, reboot_required }, Language::En) => {
                if *reboot_required {
                    format!("Installed {succeeded} update(s) via Windows Update. Reboot required.")
                } else {
                    format!("Installed {succeeded} update(s) via Windows Update.")
                }
            }
            (Self::WuaInstallComplete { succeeded, reboot_required }, Language::Ru) => {
                if *reboot_required {
                    format!(
                        "Через Windows Update установлено обновлений: {succeeded}. Требуется перезагрузка."
                    )
                } else {
                    format!("Через Windows Update установлено обновлений: {succeeded}.")
                }
            }

            (
                Self::WuaInstallPartialFail {
                    succeeded,
                    failed,
                    code,
                    result_code,
                },
                Language::En,
            ) => format!(
                "WUA finished with {succeeded} succeeded, {failed} failed (code {code}, result={result_code})."
            ),
            (
                Self::WuaInstallPartialFail {
                    succeeded,
                    failed,
                    code,
                    result_code,
                },
                Language::Ru,
            ) => format!(
                "WUA завершён: успешно {succeeded}, ошибок {failed} (код {code}, результат={result_code})."
            ),

            (Self::ResolvingCatalog { count }, Language::En) => {
                format!("Resolving {count} KB package(s) in Microsoft Update Catalog...")
            }
            (Self::ResolvingCatalog { count }, Language::Ru) => {
                format!("Поиск ссылок в каталоге Microsoft Update ({count})...")
            }

            (Self::ProbingCatalogSizes, Language::En) => {
                "Checking package download sizes...".to_string()
            }
            (Self::ProbingCatalogSizes, Language::Ru) => {
                "Проверка размеров загружаемых пакетов...".to_string()
            }

            (Self::CatalogFallbackOffered, Language::En) => {
                "Selected KB(s) unavailable in Catalog — WUA fallback offered below.".to_string()
            }
            (Self::CatalogFallbackOffered, Language::Ru) => {
                "Выбранные KB недоступны в каталоге — ниже предложена установка через WUA.".to_string()
            }

            (Self::DownloadOnlyCatalogOnly, Language::En) => {
                "Download Only applies to Microsoft Update Catalog packages (KB updates). WUA-only updates (Defender/Drivers) do not have standalone .msu/.cab downloads.".to_string()
            }
            (Self::DownloadOnlyCatalogOnly, Language::Ru) => {
                "Режим «Только скачать» доступен только для пакетов из каталога Microsoft Update (KB). Для обновлений только через WUA (Defender/Драйверы) нет отдельных .msu/.cab файлов.".to_string()
            }

            (Self::DownloadingFile { index, total, filename }, Language::En) => {
                format!("Downloading [{index}/{total}] {filename}...")
            }
            (Self::DownloadingFile { index, total, filename }, Language::Ru) => {
                format!("Загрузка [{index}/{total}] {filename}...")
            }

            (Self::PackageHeadline { headline }, _) => headline.clone(),

            (Self::PackageDownloadDetail { index, total, role }, Language::En) => match role {
                PackageFileRole::Single => "Downloading update package".to_string(),
                PackageFileRole::CheckpointPrerequisite => {
                    format!("File {index} of {total} (Checkpoint prerequisite package)")
                }
                PackageFileRole::MainUpdate => {
                    format!("File {index} of {total} (Main update package)")
                }
                PackageFileRole::CheckpointBundle => {
                    format!("Downloading Checkpoint bundle ({total} files)...")
                }
            },
            (Self::PackageDownloadDetail { index, total, role }, Language::Ru) => match role {
                PackageFileRole::Single => "Загрузка пакета обновления".to_string(),
                PackageFileRole::CheckpointPrerequisite => {
                    format!("Файл {index} из {total} (предварительный пакет Checkpoint)")
                }
                PackageFileRole::MainUpdate => {
                    format!("Файл {index} из {total} (основной пакет обновления)")
                }
                PackageFileRole::CheckpointBundle => {
                    format!("Загрузка пакета Checkpoint (файлов: {total})...")
                }
            },

            (Self::PackageVerifyDetail { index, total, role }, Language::En) => match role {
                PackageFileRole::Single => {
                    "Verifying Microsoft signature & SHA-1 integrity...".to_string()
                }
                PackageFileRole::CheckpointPrerequisite => format!(
                    "Verifying file {index} of {total} (Checkpoint prerequisite package)..."
                ),
                PackageFileRole::MainUpdate => {
                    format!("Verifying file {index} of {total} (Main update package)...")
                }
                PackageFileRole::CheckpointBundle => {
                    format!("Verifying Checkpoint bundle ({total} files)...")
                }
            },
            (Self::PackageVerifyDetail { index, total, role }, Language::Ru) => match role {
                PackageFileRole::Single => {
                    "Проверка подписи Microsoft и целостности SHA-1...".to_string()
                }
                PackageFileRole::CheckpointPrerequisite => format!(
                    "Проверка файла {index} из {total} (предварительный пакет Checkpoint)..."
                ),
                PackageFileRole::MainUpdate => {
                    format!("Проверка файла {index} из {total} (основной пакет обновления)...")
                }
                PackageFileRole::CheckpointBundle => {
                    format!("Проверка пакета Checkpoint (файлов: {total})...")
                }
            },

            (Self::PackageInstallDetail { index, total, role }, Language::En) => match role {
                PackageFileRole::Single => "Installing update package via DISM...".to_string(),
                PackageFileRole::CheckpointPrerequisite => format!(
                    "Installing file {index} of {total} (Checkpoint prerequisite package)..."
                ),
                PackageFileRole::MainUpdate => {
                    format!("Installing file {index} of {total} (Main update package)...")
                }
                PackageFileRole::CheckpointBundle => format!(
                    "Installing Checkpoint bundle via DISM ({total} files, main package + prerequisites)..."
                ),
            },
            (Self::PackageInstallDetail { index, total, role }, Language::Ru) => match role {
                PackageFileRole::Single => {
                    "Установка пакета обновления через DISM...".to_string()
                }
                PackageFileRole::CheckpointPrerequisite => format!(
                    "Установка файла {index} из {total} (предварительный пакет Checkpoint)..."
                ),
                PackageFileRole::MainUpdate => {
                    format!("Установка файла {index} из {total} (основной пакет обновления)...")
                }
                PackageFileRole::CheckpointBundle => format!(
                    "Установка пакета Checkpoint через DISM (файлов: {total}, основной пакет + компоненты)..."
                ),
            },

            (Self::CompactPackageStep { label, index, total }, _) => {
                if *total > 1 {
                    format!("{label} ({index}/{total})")
                } else {
                    label.clone()
                }
            }

            (Self::DownloadOnlyComplete { count }, Language::En) => {
                format!("Downloaded and Authenticode-verified {count} package file(s).")
            }
            (Self::DownloadOnlyComplete { count }, Language::Ru) => {
                format!("Скачано и проверено по цифровой подписи файлов: {count}.")
            }

            (Self::DownloadCancelled, Language::En) => "Download cancelled.".to_string(),
            (Self::DownloadCancelled, Language::Ru) => "Загрузка отменена.".to_string(),

            (Self::DownloadCancelledPartialSaved, Language::En) => {
                "Download cancelled (partial .part progress saved for resume).".to_string()
            }
            (Self::DownloadCancelledPartialSaved, Language::Ru) => {
                "Загрузка отменена (частичный файл .part сохранён для докачки).".to_string()
            }

            (Self::OperationCancelled, Language::En) => "Operation cancelled.".to_string(),
            (Self::OperationCancelled, Language::Ru) => "Операция отменена.".to_string(),

            (Self::DownloadingAria2 { version }, Language::En) => {
                format!("Downloading aria2c v{version}...")
            }
            (Self::DownloadingAria2 { version }, Language::Ru) => {
                format!("Загрузка aria2c v{version}...")
            }

            (Self::ExtractingAria2, Language::En) => "Extracting aria2c.exe...".to_string(),
            (Self::ExtractingAria2, Language::Ru) => "Распаковка aria2c.exe...".to_string(),

            (Self::Aria2Installed { version, path }, Language::En) => {
                format!("aria2c v{version} verified (SHA-256) and installed to '{path}'.")
            }
            (Self::Aria2Installed { version, path }, Language::Ru) => {
                format!("aria2c v{version} проверен (SHA-256) и установлен в «{path}».")
            }

            (Self::VerifyingSignature { filename }, Language::En) => {
                format!("Verifying Microsoft signature: {filename}...")
            }
            (Self::VerifyingSignature { filename }, Language::Ru) => {
                format!("Проверка подписи Microsoft: {filename}...")
            }

            (Self::CreatingRestorePoint, Language::En) => {
                "Creating System Restore Point...".to_string()
            }
            (Self::CreatingRestorePoint, Language::Ru) => {
                "Создание точки восстановления системы...".to_string()
            }

            (Self::InstallingPackage { index, total, filename }, Language::En) => {
                format!("Installing [{index}/{total}] {filename}...")
            }
            (Self::InstallingPackage { index, total, filename }, Language::Ru) => {
                format!("Установка [{index}/{total}] {filename}...")
            }

            (
                Self::DismInstallComplete {
                    count,
                    reboot_required,
                    restore_warning,
                },
                Language::En,
            ) => {
                let mut msg = if *reboot_required {
                    format!(
                        "Installed {count} package(s) via DISM. System restart required (3010)."
                    )
                } else {
                    format!("Successfully installed {count} package(s) via DISM.")
                };
                if let Some(warn) = restore_warning {
                    msg.push_str(&format!(" (Restore Point skipped: {warn})"));
                }
                msg
            }
            (
                Self::DismInstallComplete {
                    count,
                    reboot_required,
                    restore_warning,
                },
                Language::Ru,
            ) => {
                let mut msg = if *reboot_required {
                    format!(
                        "Установлено пакетов через DISM: {count}. Требуется перезагрузка системы (3010)."
                    )
                } else {
                    format!("Успешно установлено пакетов через DISM: {count}.")
                };
                if let Some(warn) = restore_warning {
                    msg.push_str(&format!(" (Точка восстановления пропущена: {warn})"));
                }
                msg
            }

            (Self::ListingInstalledPackages, Language::En) => {
                "Enumerating installed DISM packages...".to_string()
            }
            (Self::ListingInstalledPackages, Language::Ru) => {
                "Получение списка установленных пакетов DISM...".to_string()
            }

            (Self::InstalledPackagesLoaded { count }, Language::En) => {
                format!("Loaded {count} installed Windows package(s).")
            }
            (Self::InstalledPackagesLoaded { count }, Language::Ru) => {
                format!("Загружено установленных пакетов Windows: {count}.")
            }

            (Self::UninstallingPackage { package }, Language::En) => {
                format!("Uninstalling {package}...")
            }
            (Self::UninstallingPackage { package }, Language::Ru) => {
                format!("Удаление {package}...")
            }

            (Self::DismUninstallComplete { package, reboot_required }, Language::En) => {
                if *reboot_required {
                    format!("Uninstalled {package}. System restart required (3010).")
                } else {
                    format!("Uninstalled {package}.")
                }
            }
            (Self::DismUninstallComplete { package, reboot_required }, Language::Ru) => {
                if *reboot_required {
                    format!("Пакет {package} удалён. Требуется перезагрузка системы (3010).")
                } else {
                    format!("Пакет {package} удалён.")
                }
            }

            (Self::DownloadingIso { filename }, Language::En) => {
                format!("Downloading ISO: {filename}...")
            }
            (Self::DownloadingIso { filename }, Language::Ru) => {
                format!("Загрузка ISO: {filename}...")
            }

            (Self::IsoDownloaded { path }, Language::En) => {
                format!("Downloaded ISO to '{path}'.")
            }
            (Self::IsoDownloaded { path }, Language::Ru) => {
                format!("Образ ISO сохранён в «{path}».")
            }

            (Self::IsoDownloadCancelled, Language::En) => {
                "ISO download cancelled (partial .part progress saved).".to_string()
            }
            (Self::IsoDownloadCancelled, Language::Ru) => {
                "Загрузка ISO отменена (частичный файл .part сохранён).".to_string()
            }

            (Self::InvalidIsoUrl, Language::En) => {
                "Please enter a valid http:// or https:// ISO URL.".to_string()
            }
            (Self::InvalidIsoUrl, Language::Ru) => {
                "Введите корректную ссылку http:// или https:// на образ ISO.".to_string()
            }

            (Self::MountingIso, Language::En) => {
                "Mounting ISO and verifying Microsoft signature on setup.exe...".to_string()
            }
            (Self::MountingIso, Language::Ru) => {
                "Монтирование ISO и проверка подписи Microsoft на setup.exe...".to_string()
            }

            (Self::IsoLaunched { drive }, Language::En) => {
                format!("Mounted on {drive}:\\, verified Microsoft signature, and launched setup.exe.")
            }
            (Self::IsoLaunched { drive }, Language::Ru) => {
                format!("Образ смонтирован на {drive}:\\, подпись Microsoft подтверждена, setup.exe запущен.")
            }

            (Self::IsoDismounted, Language::En) => "ISO image dismounted.".to_string(),
            (Self::IsoDismounted, Language::Ru) => "Образ ISO отмонтирован.".to_string(),

            (Self::MaintStoppingServices, Language::En) => {
                "Stopping Windows Update services...".to_string()
            }
            (Self::MaintStoppingServices, Language::Ru) => {
                "Остановка служб Центра обновления...".to_string()
            }

            (Self::MaintClearingCache, Language::En) => {
                "Clearing SoftwareDistribution & catroot2 caches...".to_string()
            }
            (Self::MaintClearingCache, Language::Ru) => {
                "Очистка кэшей SoftwareDistribution и catroot2...".to_string()
            }

            (Self::MaintRestartingServices, Language::En) => {
                "Restarting Windows Update services...".to_string()
            }
            (Self::MaintRestartingServices, Language::Ru) => {
                "Перезапуск служб Центра обновления...".to_string()
            }

            (Self::MaintResetWuComplete, Language::En) => {
                "Windows Update cache (SoftwareDistribution & catroot2) reset and services restarted.".to_string()
            }
            (Self::MaintResetWuComplete, Language::Ru) => {
                "Кэш Центра обновления (SoftwareDistribution и catroot2) сброшен, службы перезапущены.".to_string()
            }

            (Self::MaintRunningDismRestoreHealth, Language::En) => {
                "Running DISM /RestoreHealth...".to_string()
            }
            (Self::MaintRunningDismRestoreHealth, Language::Ru) => {
                "Выполнение DISM /RestoreHealth...".to_string()
            }

            (Self::MaintDismRestoreHealthComplete, Language::En) => {
                "DISM /RestoreHealth completed successfully.".to_string()
            }
            (Self::MaintDismRestoreHealthComplete, Language::Ru) => {
                "DISM /RestoreHealth успешно завершён.".to_string()
            }

            (Self::MaintDismRestoreHealthFailed { code, hex, detail }, Language::En) => {
                format!("DISM /RestoreHealth failed (exit {code} / {hex}). {detail}")
            }
            (Self::MaintDismRestoreHealthFailed { code, hex, detail }, Language::Ru) => {
                format!("Ошибка DISM /RestoreHealth (код {code} / {hex}). {detail}")
            }

            (Self::MaintRunningWinSxSCleanup, Language::En) => {
                "Running WinSxS Component Cleanup...".to_string()
            }
            (Self::MaintRunningWinSxSCleanup, Language::Ru) => {
                "Очистка хранилища компонентов WinSxS...".to_string()
            }

            (Self::MaintWinSxSCleanupComplete, Language::En) => {
                "WinSxS component store cleanup completed successfully.".to_string()
            }
            (Self::MaintWinSxSCleanupComplete, Language::Ru) => {
                "Очистка хранилища компонентов WinSxS успешно завершена.".to_string()
            }

            (Self::MaintWinSxSCleanupFailed { code, hex, detail }, Language::En) => {
                format!("WinSxS cleanup failed (exit {code} / {hex}). {detail}")
            }
            (Self::MaintWinSxSCleanupFailed { code, hex, detail }, Language::Ru) => {
                format!("Ошибка очистки WinSxS (код {code} / {hex}). {detail}")
            }

            (Self::MaintRunningSfc, Language::En) => {
                "Running System File Checker (sfc /scannow)...".to_string()
            }
            (Self::MaintRunningSfc, Language::Ru) => {
                "Проверка системных файлов (sfc /scannow)...".to_string()
            }

            (Self::MaintSfcComplete { detail }, Language::En) => {
                if detail.is_empty() {
                    "sfc /scannow completed.".to_string()
                } else {
                    detail.clone()
                }
            }
            (Self::MaintSfcComplete { detail }, Language::Ru) => {
                if detail.is_empty() {
                    "Проверка sfc /scannow завершена.".to_string()
                } else {
                    format!("sfc /scannow завершён: {detail}")
                }
            }

            (Self::MaintSfcFailed { code, detail }, Language::En) => {
                format!("sfc /scannow exited with code {code}: {detail}")
            }
            (Self::MaintSfcFailed { code, detail }, Language::Ru) => {
                format!("sfc /scannow завершился с кодом {code}: {detail}")
            }

            (Self::WuPausedUntil { until }, Language::En) => {
                format!("Windows automatic updates paused until {until}.")
            }
            (Self::WuPausedUntil { until }, Language::Ru) => {
                format!("Автообновления Windows приостановлены до {until}.")
            }

            (Self::WuResumed, Language::En) => "Windows automatic updates resumed.".to_string(),
            (Self::WuResumed, Language::Ru) => {
                "Автоматические обновления Windows возобновлены.".to_string()
            }

            (Self::BgScheduleEnabled, Language::En) => {
                "Enabled FastWU background update check schedule.".to_string()
            }
            (Self::BgScheduleEnabled, Language::Ru) => {
                "Фоновое расписание проверки обновлений FastWU включено.".to_string()
            }

            (Self::BgScheduleDisabled, Language::En) => {
                "Disabled FastWU background update check schedule.".to_string()
            }
            (Self::BgScheduleDisabled, Language::Ru) => {
                "Фоновое расписание проверки обновлений FastWU отключено.".to_string()
            }

            (Self::BackgroundUpdatesAvailable { count }, Language::En) => {
                format!("{count} Windows update(s) available in FastWU.")
            }
            (Self::BackgroundUpdatesAvailable { count }, Language::Ru) => {
                format!("В FastWU доступно обновлений Windows: {count}.")
            }

            (Self::SelfUpdateNotConfigured, Language::En) => {
                "GitHub repository placeholder (<OWNER>/FastWU) is not configured yet.".to_string()
            }
            (Self::SelfUpdateNotConfigured, Language::Ru) => {
                "Репозиторий GitHub (<OWNER>/FastWU) ещё не настроен.".to_string()
            }

            (Self::SelfUpdateAvailable { tag }, Language::En) => {
                format!("Update available: {tag}")
            }
            (Self::SelfUpdateAvailable { tag }, Language::Ru) => {
                format!("Доступно обновление: {tag}")
            }

            (Self::SelfUpdateUpToDate, Language::En) => {
                tr(Language::En).self_update_up_to_date.to_string()
            }
            (Self::SelfUpdateUpToDate, Language::Ru) => {
                tr(Language::Ru).self_update_up_to_date.to_string()
            }

            (
                Self::InsufficientSystemDiskSpace {
                    drive,
                    available_bytes,
                    required_bytes,
                },
                Language::En,
            ) => format!(
                "Insufficient free space on {drive}: {} available, at least {} required (0x80070070).",
                format_gib_localized(*available_bytes, Language::En),
                format_gib_localized(*required_bytes, Language::En)
            ),
            (
                Self::InsufficientSystemDiskSpace {
                    drive,
                    available_bytes,
                    required_bytes,
                },
                Language::Ru,
            ) => format!(
                "Недостаточно свободного места на диске {drive}: доступно {}, требуется минимум {} (0x80070070).",
                format_gib_localized(*available_bytes, Language::Ru),
                format_gib_localized(*required_bytes, Language::Ru)
            ),

            (
                Self::InsufficientCacheDiskSpace {
                    path,
                    available_bytes,
                    required_bytes,
                },
                Language::En,
            ) => format!(
                "Insufficient free space in cache drive ({path}): {} available, at least {} (1.2x download size) required (0x80070070).",
                format_gib_localized(*available_bytes, Language::En),
                format_gib_localized(*required_bytes, Language::En)
            ),
            (
                Self::InsufficientCacheDiskSpace {
                    path,
                    available_bytes,
                    required_bytes,
                },
                Language::Ru,
            ) => format!(
                "Недостаточно свободного места на диске кэша ({path}): доступно {}, требуется минимум {} (1.2× размера загрузки) (0x80070070).",
                format_gib_localized(*available_bytes, Language::Ru),
                format_gib_localized(*required_bytes, Language::Ru)
            ),

            (
                Self::DismPackageFailed {
                    filename,
                    code,
                    hex,
                    detail,
                },
                Language::En,
            ) => {
                let d = detail.trim();
                if d.is_empty() {
                    format!("DISM failed for '{filename}' (exit {code} / {hex}). See fastwu.log for details.")
                } else {
                    format!("DISM failed for '{filename}' (exit {code} / {hex}). {d} (See fastwu.log)")
                }
            }
            (
                Self::DismPackageFailed {
                    filename,
                    code,
                    hex,
                    detail,
                },
                Language::Ru,
            ) => {
                let d = detail.trim();
                if d.is_empty() {
                    format!("Ошибка DISM для «{filename}» (код {code} / {hex}). Подробности в fastwu.log.")
                } else {
                    format!("Ошибка DISM для «{filename}» (код {code} / {hex}). {d} (Подробности в fastwu.log)")
                }
            }

            (
                Self::DismUninstallFailed {
                    package,
                    code,
                    hex,
                    detail,
                },
                Language::En,
            ) => {
                let d = detail.trim();
                if d.is_empty() {
                    format!("DISM uninstall failed for '{package}' (exit {code} / {hex}). See fastwu.log for details.")
                } else {
                    format!("DISM uninstall failed for '{package}' (exit {code} / {hex}). {d} (See fastwu.log)")
                }
            }
            (
                Self::DismUninstallFailed {
                    package,
                    code,
                    hex,
                    detail,
                },
                Language::Ru,
            ) => {
                let d = detail.trim();
                if d.is_empty() {
                    format!("Ошибка удаления DISM для «{package}» (код {code} / {hex}). Подробности в fastwu.log.")
                } else {
                    format!("Ошибка удаления DISM для «{package}» (код {code} / {hex}). {d} (Подробности в fastwu.log)")
                }
            }

            (Self::WuaMatchingUpdates { count }, Language::En) => {
                format!("Locating {count} selected update(s) in Windows Update Agent...")
            }
            (Self::WuaMatchingUpdates { count }, Language::Ru) => {
                format!("Поиск выбранных обновлений в Windows Update Agent ({count})...")
            }

            (
                Self::WuaDownloadingUpdate {
                    index,
                    total,
                    title,
                },
                Language::En,
            ) => {
                format!("Downloading via Windows Update ({index}/{total}): {title}")
            }
            (
                Self::WuaDownloadingUpdate {
                    index,
                    total,
                    title,
                },
                Language::Ru,
            ) => {
                format!("Загрузка через Windows Update ({index}/{total}): {title}")
            }

            (
                Self::WuaInstallingUpdate {
                    index,
                    total,
                    title,
                },
                Language::En,
            ) => {
                format!("Installing via Windows Update ({index}/{total}): {title}")
            }
            (
                Self::WuaInstallingUpdate {
                    index,
                    total,
                    title,
                },
                Language::Ru,
            ) => {
                format!("Установка через Windows Update ({index}/{total}): {title}")
            }

            (Self::WuaUpdatesNotFound, Language::En) => {
                "Selected update(s) are no longer offered by Windows Update Agent. Refresh the update list and try again.".to_string()
            }
            (Self::WuaUpdatesNotFound, Language::Ru) => {
                "Выбранные обновления больше не предлагаются агентом Windows Update. Обновите список и повторите попытку.".to_string()
            }

            (Self::WuaAlreadyInstalled { count }, Language::En) => {
                format!("{count} selected update(s) are already installed according to Windows Update Agent.")
            }
            (Self::WuaAlreadyInstalled { count }, Language::Ru) => {
                format!("По данным Windows Update Agent уже установлено обновлений: {count}.")
            }

            (Self::WuaActionFailed { detail }, Language::En) => {
                format!("Windows Update Agent installation failed: {detail}")
            }
            (Self::WuaActionFailed { detail }, Language::Ru) => {
                format!("Сбой установки через Windows Update Agent: {detail}")
            }

            (
                Self::ResolvingOfficialIso {
                    os_family,
                    language,
                },
                Language::En,
            ) => {
                format!("Requesting official {os_family} ({language}) ISO link from Microsoft...")
            }
            (
                Self::ResolvingOfficialIso {
                    os_family,
                    language,
                },
                Language::Ru,
            ) => {
                format!("Запрос официальной ссылки ISO {os_family} ({language}) у Microsoft...")
            }

            (Self::IsoSessionBlocked { code }, Language::En) => format!(
                "{} ({code}). {}",
                tr(Language::En).iso_blocked_prefix,
                tr(Language::En).iso_blocked_suffix
            ),
            (Self::IsoSessionBlocked { code }, Language::Ru) => format!(
                "{} ({code}). {}",
                tr(Language::Ru).iso_blocked_prefix,
                tr(Language::Ru).iso_blocked_suffix
            ),

            (Self::IsoResolutionFailed { detail }, Language::En) => {
                format!("Failed to resolve official Microsoft ISO URL: {detail}")
            }
            (Self::IsoResolutionFailed { detail }, Language::Ru) => {
                format!("Не удалось получить официальную ссылку ISO Microsoft: {detail}")
            }

            (Self::IsoMountFailed { detail }, Language::En) => {
                format!("Failed to mount or verify ISO: {detail}")
            }
            (Self::IsoMountFailed { detail }, Language::Ru) => {
                format!("Не удалось смонтировать или проверить ISO: {detail}")
            }

            (Self::IsoFileMissing { path }, Language::En) => {
                format!("Selected ISO file does not exist: '{path}'.")
            }
            (Self::IsoFileMissing { path }, Language::Ru) => {
                format!("Выбранный файл ISO не существует: «{path}».")
            }

            (
                Self::LiveAuditProgress {
                    step,
                    total,
                    label_en,
                    ..
                },
                Language::En,
            ) => format!("Live audit [{step}/{total}]: {label_en}"),
            (
                Self::LiveAuditProgress {
                    step,
                    total,
                    label_ru,
                    ..
                },
                Language::Ru,
            ) => format!("Живой аудит [{step}/{total}]: {label_ru}"),
        }
    }
}

pub fn tr(lang: Language) -> &'static Strings {
    match lang {
        Language::En => &EN,
        Language::Ru => &RU,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translations_are_non_empty() {
        for lang in [Language::En, Language::Ru] {
            let s = tr(lang);
            assert!(!s.app_title.is_empty());
            assert!(!s.updates_title.is_empty());
            assert!(!s.tray_exit.is_empty());
            assert!(!s.size_via_catalog.is_empty());
            assert!(!s.size_checking.is_empty());
            assert!(!s.maint_winsxs_note.is_empty());
            assert!(!s.self_update_not_configured_note.is_empty());
        }
        assert!(StatusMessage::Empty.is_empty());
        assert!(!StatusMessage::MaintRunningSfc.format(Language::Ru).contains("Running"));
        assert!(!StatusMessage::MaintRunningWinSxSCleanup.format(Language::Ru).contains("Running"));
        assert!(StatusMessage::InsufficientSystemDiskSpace {
            drive: "C:\\".to_string(),
            available_bytes: 2 * 1024 * 1024 * 1024,
            required_bytes: 5 * 1024 * 1024 * 1024,
        }
        .format(Language::Ru)
        .contains("ГБ"));
    }
}
