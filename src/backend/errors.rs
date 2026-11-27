use crate::config::Language;

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuggestedAction {
    ResetWuCache,
    RunDismRestoreHealth,
    RunSfcScan,
    RunWinSxSCleanup,
    OpenSettings,
    RebootSystem,
}

impl SuggestedAction {
    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::ResetWuCache, Language::En) => "Go to Maintenance -> Reset WU Cache",
            (Self::ResetWuCache, Language::Ru) => "Открыть Обслуживание -> Сбросить кэш",
            (Self::RunDismRestoreHealth, Language::En) => "Go to Maintenance -> DISM RestoreHealth",
            (Self::RunDismRestoreHealth, Language::Ru) => "Открыть Обслуживание -> DISM RestoreHealth",
            (Self::RunSfcScan, Language::En) => "Go to Maintenance -> Run SFC Scan",
            (Self::RunSfcScan, Language::Ru) => "Открыть Обслуживание -> Запустить SFC",
            (Self::RunWinSxSCleanup, Language::En) => "Go to Maintenance -> Clean WinSxS",
            (Self::RunWinSxSCleanup, Language::Ru) => "Открыть Обслуживание -> Очистить WinSxS",
            (Self::OpenSettings, Language::En) => "Open Network & Proxy Settings",
            (Self::OpenSettings, Language::Ru) => "Открыть настройки сети и прокси",
            (Self::RebootSystem, Language::En) => "Reboot Now",
            (Self::RebootSystem, Language::Ru) => "Перезагрузить сейчас",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct DecodedError {
    pub code: u32,
    pub hex: &'static str,
    pub title_en: &'static str,
    pub title_ru: &'static str,
    pub explanation_en: &'static str,
    pub explanation_ru: &'static str,
    pub action: SuggestedAction,
}

impl DecodedError {
    pub fn title(&self, lang: Language) -> &'static str {
        match lang {
            Language::En => self.title_en,
            Language::Ru => self.title_ru,
        }
    }

    pub fn explanation(&self, lang: Language) -> &'static str {
        match lang {
            Language::En => self.explanation_en,
            Language::Ru => self.explanation_ru,
        }
    }
}

static KNOWN_ERRORS: &[DecodedError] = &[
    DecodedError {
        code: 0x8007_0002,
        hex: "0x80070002",
        title_en: "Update files missing or cache corrupted",
        title_ru: "Отсутствуют файлы обновления или повреждён кэш",
        explanation_en: "Windows Update could not find required cached package files (ERROR_FILE_NOT_FOUND). Resetting the Windows Update cache usually resolves this.",
        explanation_ru: "Центру обновления не удалось найти нужные файлы в кэше (ERROR_FILE_NOT_FOUND). Обычно помогает сброс кэша Windows Update.",
        action: SuggestedAction::ResetWuCache,
    },
    DecodedError {
        code: 0x8007_0005,
        hex: "0x80070005",
        title_en: "Access denied during update operation",
        title_ru: "Отказано в доступе при установке обновления",
        explanation_en: "Insufficient permissions or locked system files blocked the update (E_ACCESSDENIED). Ensure FastWU is elevated and check system file health.",
        explanation_ru: "Недостаточно прав или системные файлы заблокированы (E_ACCESSDENIED). Убедитесь, что FastWU запущен от администратора, и проверьте целостность файлов.",
        action: SuggestedAction::RunSfcScan,
    },
    DecodedError {
        code: 0x8007_000E,
        hex: "0x8007000E",
        title_en: "Insufficient memory available",
        title_ru: "Недостаточно памяти для завершения операции",
        explanation_en: "The servicing stack ran out of available memory (E_OUTOFMEMORY). Close heavy applications or reboot before retrying.",
        explanation_ru: "Стек обслуживания исчерпал доступную память (E_OUTOFMEMORY). Закройте ресурсоёмкие программы или перезагрузите ПК перед повтором.",
        action: SuggestedAction::RebootSystem,
    },
    DecodedError {
        code: 0x8007_0070,
        hex: "0x80070070",
        title_en: "Not enough free disk space",
        title_ru: "Недостаточно свободного места на диске",
        explanation_en: "Windows ran out of disk space while staging or extracting update files. Clean up superseded WinSxS components or free space on C:.",
        explanation_ru: "На диске не хватило места для распаковки и установки обновления. Очистите хранилище WinSxS или освободите место на диске C:.",
        action: SuggestedAction::RunWinSxSCleanup,
    },
    DecodedError {
        code: 0x8007_0228,
        hex: "0x80070228",
        title_en: "Checkpoint manifest / file mapping unavailable",
        title_ru: "Ошибка манифеста или карты файлов Checkpoint (0x80070228)",
        explanation_en: "DISM failed expanding a Checkpoint prerequisite .msu directly (ERROR_FILE_NOT_FOUND / access mapping error). Install the main target KB .msu once with sibling prerequisites in the same folder, or run DISM RestoreHealth.",
        explanation_ru: "DISM не смог напрямую распаковать предварительный пакет Checkpoint (0x80070228). Устанавливайте основной целевой пакет KB, оставляя предварительные .msu рядом в той же папке, либо выполните DISM RestoreHealth.",
        action: SuggestedAction::RunDismRestoreHealth,
    },
    DecodedError {
        code: 0x8007_0422,
        hex: "0x80070422",
        title_en: "Windows Update service is disabled",
        title_ru: "Служба Центра обновления Windows отключена",
        explanation_en: "The wuauserv service is disabled or stopped and cannot process update requests. Resetting Windows Update components can re-enable and restart it.",
        explanation_ru: "Служба wuauserv отключена и не может обрабатывать обновления. Сброс компонентов Центра обновления поможет восстановить её работу.",
        action: SuggestedAction::ResetWuCache,
    },
    DecodedError {
        code: 0x8007_05B4,
        hex: "0x800705B4",
        title_en: "Update operation timed out",
        title_ru: "Превышено время ожидания операции обновления",
        explanation_en: "The servicing or scan step timed out waiting for a busy component or Windows Update service (ERROR_TIMEOUT). Resetting the WU cache can clear stuck locks.",
        explanation_ru: "Операция завершилась по таймауту (ERROR_TIMEOUT). Сброс кэша Центра обновления поможет снять зависшие блокировки.",
        action: SuggestedAction::ResetWuCache,
    },
    DecodedError {
        code: 0x8007_3701,
        hex: "0x80073701",
        title_en: "Missing WinSxS component assembly",
        title_ru: "Отсутствует сборка в хранилище компонентов WinSxS",
        explanation_en: "A required referenced assembly is missing from the component store (ERROR_SXS_ASSEMBLY_MISSING). Run DISM RestoreHealth to repair the component store.",
        explanation_ru: "В хранилище компонентов не найдена необходимая сборка (ERROR_SXS_ASSEMBLY_MISSING). Запустите DISM RestoreHealth для восстановления образа.",
        action: SuggestedAction::RunDismRestoreHealth,
    },
    DecodedError {
        code: 0x800F_081F,
        hex: "0x800F081F",
        title_en: "Source files could not be found (CBS)",
        title_ru: "Не удалось найти исходные файлы (CBS)",
        explanation_en: "DISM or the servicing stack could not locate payload source files (CBS_E_SOURCE_MISSING). Run DISM RestoreHealth to repair missing store payloads.",
        explanation_ru: "DISM не смог найти исходные файлы для восстановления компонентов (CBS_E_SOURCE_MISSING). Запустите DISM RestoreHealth.",
        action: SuggestedAction::RunDismRestoreHealth,
    },
    DecodedError {
        code: 0x800F_0831,
        hex: "0x800F0831",
        title_en: "Missing prerequisite update manifest",
        title_ru: "Повреждён или отсутствует манифест пакета обновления",
        explanation_en: "CBS could not resolve a prerequisite package store manifest (CBS_E_STORE_CORRUPTION). Repair the component store using DISM RestoreHealth.",
        explanation_ru: "Хранилище CBS повреждено или отсутствует манифест предшествующего пакета (CBS_E_STORE_CORRUPTION). Выполните DISM RestoreHealth.",
        action: SuggestedAction::RunDismRestoreHealth,
    },
    DecodedError {
        code: 0x800F_0900,
        hex: "0x800F0900",
        title_en: "Component Based Servicing XML/manifest failure",
        title_ru: "Сбой обработки манифеста XML в CBS",
        explanation_en: "CBS failed to process an internal manifest (CBS_E_XML_PARSER_FAILURE). Repair component store integrity with DISM RestoreHealth.",
        explanation_ru: "Службе CBS не удалось обработать внутренний манифест (CBS_E_XML_PARSER_FAILURE). Восстановите хранилище компонентов через DISM RestoreHealth.",
        action: SuggestedAction::RunDismRestoreHealth,
    },
    DecodedError {
        code: 0x800F_0922,
        hex: "0x800F0922",
        title_en: "Update failed due to reserved partition or network block",
        title_ru: "Сбой установки (нехватка места в системном разделе или блок сети)",
        explanation_en: "CBS_E_INSTALLERS_FAILED often occurs when the System Reserved / EFI partition lacks space, a pending reboot exists, or .NET servicing fails.",
        explanation_ru: "Ошибка CBS_E_INSTALLERS_FAILED часто возникает из-за нехватки места на разделе EFI/System Reserved или ожидающей перезагрузки.",
        action: SuggestedAction::RunDismRestoreHealth,
    },
    DecodedError {
        code: 0x800F_0988,
        hex: "0x800F0988",
        title_en: "Corrupted servicing stack or missing component payload",
        title_ru: "Повреждён стек обслуживания или отсутствуют файлы компонентов",
        explanation_en: "PSFX/component store delta files are inconsistent (CBS_E_INVALID_PACKAGE). Run DISM RestoreHealth or use ISO In-Place Recovery if it persists.",
        explanation_ru: "Дельта-файлы хранилища компонентов повреждены (CBS_E_INVALID_PACKAGE). Выполните DISM RestoreHealth или восстановление через ISO.",
        action: SuggestedAction::RunDismRestoreHealth,
    },
    DecodedError {
        code: 0x8024_001E,
        hex: "0x8024001E",
        title_en: "Windows Update service stopped unexpectedly",
        title_ru: "Служба Центра обновления неожиданно остановлена",
        explanation_en: "WU_E_SERVICE_STOP indicates the Windows Update agent shut down mid-operation. Resetting the WU cache cleanly restarts the required services.",
        explanation_ru: "Код WU_E_SERVICE_STOP означает внезапную остановку службы обновления. Сбросьте кэш Windows Update для перезапуска служб.",
        action: SuggestedAction::ResetWuCache,
    },
    DecodedError {
        code: 0x8024_0022,
        hex: "0x80240022",
        title_en: "All updates in operation failed or unavailable",
        title_ru: "Не удалось обработать пакеты обновлений",
        explanation_en: "WU_E_ALL_UPDATES_FAILED occurs when Windows Update cannot apply any queued items due to cache corruption or servicing conflicts.",
        explanation_ru: "Ошибка WU_E_ALL_UPDATES_FAILED возникает, когда ни одно обновление не применилось из-за сбоя кэша или стека обслуживания.",
        action: SuggestedAction::ResetWuCache,
    },
    DecodedError {
        code: 0x8024_0034,
        hex: "0x80240034",
        title_en: "Update download failed or truncated",
        title_ru: "Ошибка загрузки файла обновления",
        explanation_en: "WU_E_DOWNLOAD_FAILED indicates Windows Update failed to fetch package payloads. Try downloading directly via FastWU or resetting the WU cache.",
        explanation_ru: "Код WU_E_DOWNLOAD_FAILED указывает на сбой загрузки пакета. Попробуйте загрузить обновление напрямую через FastWU или сбросьте кэш.",
        action: SuggestedAction::ResetWuCache,
    },
    DecodedError {
        code: 0x8024_200D,
        hex: "0x8024200D",
        title_en: "Update installer package needs re-download",
        title_ru: "Пакет обновления повреждён и требует повторной загрузки",
        explanation_en: "WU_E_UH_NEEDANOTHERDOWNLOAD means the cached update payload did not match expected hashes. Clear the WU cache and retry.",
        explanation_ru: "Ошибка WU_E_UH_NEEDANOTHERDOWNLOAD означает несовпадение контрольной суммы кэшированного пакета. Очистите кэш и повторите загрузку.",
        action: SuggestedAction::ResetWuCache,
    },
    DecodedError {
        code: 0x8024_402C,
        hex: "0x8024402C",
        title_en: "DNS or proxy resolution error reaching Microsoft",
        title_ru: "Ошибка DNS или прокси при подключении к серверам Microsoft",
        explanation_en: "WU_E_PT_WINHTTP_NAME_NOT_RESOLVED means Windows could not resolve the update endpoint. Check DNS, VPN, or Proxy settings in FastWU.",
        explanation_ru: "Код WU_E_PT_WINHTTP_NAME_NOT_RESOLVED означает сбой разрешения имени сервера. Проверьте DNS, VPN или настройки прокси в FastWU.",
        action: SuggestedAction::OpenSettings,
    },
    DecodedError {
        code: 0x8024_6019,
        hex: "0x80246019",
        title_en: "BITS / Delivery Optimization download failed",
        title_ru: "Сбой загрузки через BITS / Оптимизацию доставки",
        explanation_en: "WU_E_DM_DOWNLOAD_FAILED indicates the background transfer service failed to complete the download. Reset the WU cache or check proxy settings.",
        explanation_ru: "Ошибка WU_E_DM_DOWNLOAD_FAILED связана со сбоем фоновой службы передачи. Сбросьте кэш Windows Update или проверьте прокси.",
        action: SuggestedAction::ResetWuCache,
    },
    DecodedError {
        code: 0x8024_8007,
        hex: "0x80248007",
        title_en: "Windows Update datastore missing or corrupted",
        title_ru: "База данных Центра обновления повреждена или отсутствует",
        explanation_en: "WU_E_DS_NODATA indicates the local SoftwareDistribution DataStore is damaged. Resetting the Windows Update cache rebuilds it cleanly.",
        explanation_ru: "Код WU_E_DS_NODATA указывает на повреждение базы DataStore в SoftwareDistribution. Сброс кэша пересоздаст её заново.",
        action: SuggestedAction::ResetWuCache,
    },
];

pub fn decode_code(code: u32) -> Option<&'static DecodedError> {
    KNOWN_ERRORS.iter().find(|entry| entry.code == code)
}

#[allow(dead_code)]
pub fn decode_hresult(hr: i32) -> Option<&'static DecodedError> {
    decode_code(hr as u32)
}

/// Scans arbitrary tool output or error strings for a recognized Windows Update / DISM hex error code.
pub fn extract_and_decode(text: &str) -> Option<&'static DecodedError> {
    let bytes = text.as_bytes();
    let mut i = 0;

    while i + 8 <= bytes.len() {
        let has_prefix = i + 10 <= bytes.len()
            && bytes[i] == b'0'
            && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X');

        if has_prefix {
            let candidate = &bytes[i + 2..i + 10];
            let trailing_hex = i + 10 < bytes.len() && bytes[i + 10].is_ascii_hexdigit();
            if !trailing_hex && candidate.iter().all(|b| b.is_ascii_hexdigit()) {
                if let Ok(hex_str) = std::str::from_utf8(candidate) {
                    if let Ok(code) = u32::from_str_radix(hex_str, 16) {
                        if let Some(decoded) = decode_code(code) {
                            return Some(decoded);
                        }
                    }
                }
            }
            i += 2;
            continue;
        }

        let prev_is_hex = i > 0 && bytes[i - 1].is_ascii_hexdigit();
        let next_is_hex = i + 8 < bytes.len() && bytes[i + 8].is_ascii_hexdigit();
        if !prev_is_hex
            && !next_is_hex
            && bytes[i] == b'8'
            && bytes[i + 1] == b'0'
            && bytes[i..i + 8].iter().all(|b| b.is_ascii_hexdigit())
        {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i..i + 8]) {
                if let Ok(code) = u32::from_str_radix(hex_str, 16) {
                    if let Some(decoded) = decode_code(code) {
                        return Some(decoded);
                    }
                }
            }
        }

        i += 1;
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_errors_table_is_complete_and_valid() {
        assert!(KNOWN_ERRORS.len() >= 15);
        for err in KNOWN_ERRORS {
            assert!(!err.hex.is_empty());
            assert!(!err.title_en.is_empty());
            assert!(!err.title_ru.is_empty());
            assert!(!err.explanation_en.is_empty());
            assert!(!err.explanation_ru.is_empty());
            assert!(decode_code(err.code).is_some());
        }
    }

    #[test]
    fn extract_and_decode_matches_prefixed_and_bare_codes() {
        let d1 = extract_and_decode("DISM failed: Error: 0x800f081f (source missing)").unwrap();
        assert_eq!(d1.code, 0x800F_081F);
        assert_eq!(d1.action, SuggestedAction::RunDismRestoreHealth);

        let d2 = extract_and_decode("WUA HRESULT 8024402C while contacting server").unwrap();
        assert_eq!(d2.code, 0x8024_402C);
        assert_eq!(d2.action, SuggestedAction::OpenSettings);

        assert!(extract_and_decode("Operation completed cleanly").is_none());
        assert_eq!(decode_hresult(-2147024784).unwrap().code, 0x8007_0070);
    }
}
