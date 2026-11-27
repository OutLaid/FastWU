<div align="right">

[English](README.md) | **Русский**

</div>

<div align="center">

<img src="assets/icon.png" alt="Иконка FastWU" width="72" />

# FastWU

[![Release](https://img.shields.io/github/v/release/OutLaid/FastWU?include_prereleases&style=flat-square)](https://github.com/OutLaid/FastWU/releases)
[![License: GPL-3.0](https://img.shields.io/github/license/OutLaid/FastWU?style=flat-square)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D4?style=flat-square)](https://github.com/OutLaid/FastWU/releases)
[![Sponsor](https://img.shields.io/badge/sponsor-GitHub-ea4aaa?logo=githubsponsors&logoColor=white)](https://github.com/sponsors/OutLaid)

</div>

FastWU — лёгкая утилита для управления обновлениями и восстановления Windows, написанная на Rust (`eframe`/`egui`). Программа сочетает поиск обновлений через Windows Update Agent (WUA) с ускоренной многопоточной загрузкой из каталога Microsoft Update, прямой установкой через `DISM`, восстановлением из ISO и инструментами обслуживания системы под полным ручным контролем пользователя.

---

## Скриншоты

<table>
  <tr>
    <td width="50%">
      <img src="docs/screenshots/updates-dark-en.png" alt="FastWU — Обновления (тёмная тема, EN)" />
    </td>
    <td width="50%">
      <img src="docs/screenshots/updates-light-ru.png" alt="FastWU — Обновления (светлая тема, RU)" />
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/screenshots/iso-dark-en.png" alt="FastWU — Восстановление ISO (тёмная тема, EN)" />
    </td>
    <td width="50%">
      <img src="docs/screenshots/maintenance-light-en.png" alt="FastWU — Обслуживание (светлая тема, EN)" />
    </td>
  </tr>
</table>

---

## Возможности

* **Полный ручной контроль:** FastWU ничего не скачивает, не устанавливает, не скрывает и не перезагружает компьютер без вашего явного действия.
* **Ускоренная загрузка из каталога Microsoft:** Поиск накопительных, защитных, необязательных (Preview), драйверных и Defender-обновлений с загрузкой через встроенный многопоточный движок на Rust (1–16 потоков, докачка `.part`, ограничение скорости, HTTP/HTTPS/SOCKS5 прокси) или опциональный `aria2c` с проверкой SHA-256.
* **Поддержка Checkpoint-пакетов и DISM:** Автоматический подбор и правильный порядок установки многофайловых Checkpoint-обновлений, режим **«Только скачать»**, установка и удаление `.msu`/`.cab` через `DISM`, а также встроенный расшифровщик ошибок WU/DISM с кнопками быстрого исправления.
* **Восстановление системы из ISO:** Подбор официального ISO-образа Windows под вашу редакцию, архитектуру и язык (или загрузка по прямой ссылке / выбор локального `.iso`), проверка `setup.exe`, монтирование и корректное размонтирование образа.
* **Обслуживание WinSxS и системы:** Очистка кэша Windows Update (`SoftwareDistribution` / `catroot2`), `DISM /RestoreHealth`, очистка устаревших компонентов `WinSxS` (`/StartComponentCleanup`), `sfc /scannow` и пауза автоматических обновлений на 1–5 недель.
* **Современный интерфейс и локализация:** Светлая, тёмная и системная темы Windows 11, мгновенное переключение **русского** и **английского** языков, сворачивание в трей и проверка новых версий через GitHub Releases.

---

## Скачивание и установка

Загрузите актуальную сборку на странице [GitHub Releases](https://github.com/OutLaid/FastWU/releases):

| Вариант | Для кого подходит | Где хранятся данные |
| :--- | :--- | :--- |
| **`FastWU-v*-x64-setup.exe`** | Обычная установка в систему | Устанавливается в `Program Files\FastWU`; `config.toml`, `fastwu.log` и кэш обновлений хранятся в `%LOCALAPPDATA%\FastWU\` |
| **`FastWU-v*-x64-portable.zip`** | Флешка / запуск без установки | Содержит файл `portable.flag` рядом с `FastWU.exe`; `config.toml`, `fastwu.log` и папка `cache\` создаются рядом с исполняемым файлом |

> **Как выбирается режим хранения:** Если рядом с `FastWU.exe` присутствует файл `portable.flag` (и папка доступна для записи), настройки, логи и кэш сохраняются локально рядом с программой. В противном случае используется каталог `%LOCALAPPDATA%\FastWU\`.

### Системные требования

* Windows 10 (1903+) или Windows 11 (`x64`)
* Права администратора (запрашиваются через встроенный UAC-манифест для работы с `DISM`, `sfc` и WUA)

---

## Безопасность и SmartScreen

* **Только официальные серверы Microsoft:** Пакеты обновлений и ISO-образы загружаются с официальных доменов Microsoft (`catalog.update.microsoft.com`, `download.windowsupdate.com`, `microsoft.com`).
* **Проверка хешей и цифровых подписей:** Перед запуском `DISM` или `setup.exe` из ISO файлы `.msu`/`.cab` проверяются по SHA-1 из каталога и по цифровой подписи Microsoft Authenticode (`WinVerifyTrust` / `X509Chain`).
* **Прозрачная сборка в CI:** Исполняемые файлы, установщик и файл контрольных сумм `SHA256SUMS.txt` собираются напрямую из открытого кода на GitHub Actions (`windows-latest`). Проверить хеш файла можно в PowerShell:
  ```powershell
  Get-FileHash .\FastWU-v0.1.0-beta.1-x64-setup.exe -Algorithm SHA256
  ```
* **Предупреждение Windows SmartScreen:** Поскольку у открытого проекта нет дорогостоящего коммерческого EV-сертификата подписи кода, Windows SmartScreen может показать окно *«Система Windows защитила ваш компьютер»* для новых сборок. Сверьте контрольную сумму с `SHA256SUMS.txt` на странице релиза, нажмите **Подробнее** и выберите **Выполнить в любом случае**.

---

## Сборка из исходников

Требуется [Rust toolchain](https://rustup.rs/) (`stable-x86_64-pc-windows-msvc`) и Visual Studio Build Tools / Windows SDK:

```powershell
cargo build --release
```

Готовый файл появится по пути `target\release\FastWU.exe`.

---

## Поддержка проекта

Если FastWU помогает вам быстрее справляться с обновлениями и обслуживанием Windows, вы можете поддержать развитие проекта через [GitHub Sponsors](https://github.com/sponsors/OutLaid).

---

## Лицензия и отказ от ответственности

Распространяется под лицензией **GNU General Public License v3.0** — полный текст см. в файле [`LICENSE`](LICENSE).

FastWU является независимым проектом с открытым исходным кодом и не связан с корпорацией Microsoft. Установка системных обновлений и восстановление компонентов изменяют состояние ОС — перед важными операциями рекомендуется иметь резервную копию данных.
