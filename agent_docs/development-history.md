# История разработки

Правило: хранить только последние 10 записей. При добавлении новой переносить старые в
`agent_docs/development-history-archive.md`. Архив читать при необходимости.

---

Краткий журнал итераций проекта.

## Записи

## [2026-12-05] - Windows: BOINC не только на диске C:

### Что сделано
- Новый модуль `windows_boinc_setup.rs` читает `INSTALLDIR` и `DATADIR` из `HKLM\SOFTWARE\Space Sciences Laboratory, U.C. Berkeley\BOINC Setup`. Туда их записывает официальный установщик, в том числе при установке из Fresco.
- `resolve_boinc_exe` ищет `boinc.exe` сначала в записанной папке, потом в `C:\Program Files\BOINC`. `detect_boinc_data_dir` на Windows возвращает записанную папку данных без завершающего `\`, который добавляет Windows Installer: так путь `C:\ProgramData\BOINC` совпадает с сохранёнными подключениями. Пути на `C:` во фронтенде (`defaultDataDir`, `defaultClientDir`) остались запасными.
- `windows_installer.rs`: `reject_install_elsewhere` заменена на `is_boinc_installed`. Поиск клиента теперь читает реестр, поэтому установщик проверяет то же, что и `install_boinc_client`: до скачивания и перед msiexec (BOINC мог появиться за время скачивания). Если BOINC найден, установка завершается успешно без msiexec; раньше здесь была ошибка с просьбой выбрать папку вручную. Запись в реестре, которая есть, но не читается, по-прежнему останавливает установку: поиск принял бы её за отсутствие записи, и msiexec убрал бы Manager у невидимой установки.
- Не сделано: 32-битное представление реестра (`WOW6432Node`). Там запись оставил бы только 32-битный BOINC в `Program Files (x86)`, которого Fresco не находил и раньше; BOINC 8.2 для Windows выходит только для x64 и ARM64.

### Зачем
Официальный установщик и установка из Fresco кладут BOINC на системный диск, а он не всегда `C:`; в официальном установщике можно выбрать и другие папки. Fresco искал клиент и данные только на `C:`, не мог их найти и запустить клиент, и онбординг заканчивался на экране подключения. Замечание из Codex-ревью PR #115.

### Обновлено
- [x] Тесты: Rust unit 104/104 на macOS (7 новых), frontend unit 642/642, `clippy -D warnings`, `vue-tsc`, `oxlint`, `i18n:check` 0/0/0.
- [x] Ревью Codex до PR: вернул остановку установки при нечитаемой записи в реестре. 32-битное представление реестра оставлено вне задачи.
- [ ] Windows: сборку проверяет CI основного репозитория, чтение реестра — вручную на Windows.
- [x] `agent_docs/architecture.md`, `agent_docs/adr.md` (ADR-002), `agent_docs/development-history.md`

### Следующие шаги
- Ручная проверка на Windows: BOINC из официального установщика в нестандартных папках → Fresco находит клиент, данные и подключается.

## [2026-12-04] - Windows: установка BOINC из Fresco, без браузера и BOINC Manager

### Что сделано
- Исследован установщик BOINC 8.2.11 для Windows (исходники тега `client_release/8.2/8.2.11`). `boinc_8.2.11_windows_<arch>.exe` — загрузчик со встроенным `BOINC.msi`: он завершается с кодом 0 до окончания установки. Галочки «BOINC Manager» в установщике 8.2 нет. Суммы exe совпадают с релизом на GitHub, подпись Authenticode (`O=BOINC`) проверена вручную.
- `windows_installer.rs`: выбор x86_64/arm64 по нативной архитектуре, скачивание и сверка SHA-256, извлечение `BOINC.msi` (`pe_resource.rs`), тихий `msiexec` с `runas` через `ShellExecuteExW` без фич Manager, ожидание и разбор кода выхода. Отказ в правах администратора и ошибки msiexec превращаются в понятный текст, диалог остаётся открытым. Установка не запускается поверх BOINC в нестандартной папке.
- `verified_download.rs`: общая загрузка со сверкой SHA-256 (`sha2`) для macOS и Windows; macOS больше не вызывает `shasum`.
- `BoincInstallDialog.vue`: на Windows кнопка «Install BOINC», текст о запросе прав администратора и ссылка на официальный установщик, которая не закрывает онбординг.
- i18n: `macosAction`, `macosInProgress`, `macosError` переименованы в общие `installAction`, `installInProgress`, `installError`; `windowsLead` переписан; `windowsManagerNote` удалён; добавлены `windowsInProgress` и `windowsOfficialInstaller` (русский переведён, в остальных локалях английский текст).

### Зачем
На Windows онбординг уводил в браузер и закрывался, а подсказка про галочку Manager не соответствовала установщику 8.2. Решение — ADR-002.

### Обновлено
- [x] Тесты: Rust unit 97/97 на macOS и 87/87 на Ubuntu 22.04 (17 новых, 3 теста `shasum` заменены общими), frontend unit 642/642 (6 новых), `clippy -D warnings` на обеих, `vue-tsc`, `oxlint`, `i18n:check` 0/0/0. Извлечение MSI из настоящих exe 8.2.11 дало те же байты, что независимый разбор на Python.
- [x] Ревью Cursor и Codex до PR. Исправлено: тест команды установки не компилировался вне macOS; `msiexec` берётся из системного каталога, а не из `SystemRoot` окружения; установка ждёт msiexec без таймаута, чтобы не снять блокировку пакета посреди установки; проверка чужой установки BOINC повторяется перед запуском и не путает ошибку чтения реестра с отсутствием ключа. По автоматическому security-ревью коммита: msiexec больше не пишет журнал во временную папку пользователя (запись с правами администратора по пути, который можно перенаправить), а рабочая папка проверяется на ссылку после того, как в ней заблокирован пакет.
- [ ] Windows: сборку проверяет CI основного репозитория, установку — мейнтейнер вручную (сценарий в PR).
- [x] `agent_docs/architecture.md`, `agent_docs/adr.md` (ADR-002), `agent_docs/development-history.md`

### Следующие шаги
- Ручная проверка на Windows x64 и, если будет возможность, на ARM64.
- При обновлении версии BOINC: URL и SHA-256 в `windows_installer.rs` (вместе с macOS-константами в `standalone_client.rs`) и проверка извлечения пакета.

## [2026-12-01] - macOS: установка BOINC без Homebrew, установщика и пароля

### Что сделано
- Найдена причина тупика в онбординге установки на macOS: `brew install boinc` ставит cask с `installer manual:`, то есть только скачивает установщик и завершается с кодом 0. Fresco считал BOINC установленным, не находил клиент и помечал `installOnboardingCompleted`. Плюс у приложения из Finder нет `brew` в PATH, поэтому кнопка обычно не показывалась вовсе.
- Сценарий Homebrew заменён: `install_boinc_client` (`src-tauri/src/standalone_client.rs`) скачивает официальную консольную сборку BOINC 8.2.11, сверяет SHA-256 и раскладывает её в `~/Library/Application Support/BOINC Data` через промежуточную папку; бинарник `boinc` переносится последним, чтобы прерванная установка не выглядела завершённой. `start_boinc_client` запускает такой клиент с `--insecure`.
- Новая команда `detect_boinc_data_dir` и `resolveLocalDataDir()` во фронтенде: `App.vue`, `ConnectView.vue` и `SelectComputerDialog.vue` берут папку данных обнаруженного клиента вместо жёстко заданного системного пути.
- `BoincInstallDialog.vue`: на macOS кнопка «Install BOINC», пояснение про запуск задач от учётной записи пользователя и ссылка на официальный установщик под кнопками. Ссылка открывает страницу загрузки и не закрывает диалог.
- `App.vue`: при ошибке установки диалог остаётся открытым и онбординг не помечается пройденным; повторный клик во время установки игнорируется.
- `ConnectView.vue`: если клиент не найден, показывается «Install BOINC…», которая через `useInstallOnboardingBus()` (VueUse `useEventBus`) снова открывает диалог установки — в том числе после Skip и у тех, кому старая сборка уже записала `installOnboardingCompleted`. Если такая попытка закончилась без подключения, `App.vue` сообщает об этом в ту же шину, и ConnectView заново определяет папки клиента и данных.
- i18n: ключи `onboarding.install.brew*` и `macosNoBrewLead` заменены на `macosLead`, `macosAction`, `macosInProgress`, `macosError`, `macosOfficialInstaller`; добавлены `connect.clientMissing` и `connect.installBoinc` (русский переведён, в остальных локалях английский текст, как и у прочих ключей онбординга).

### Зачем
На чистом Mac первый запуск Fresco заканчивался экраном «Connection refused» без пути вперёд. Консольный клиент убирает системный установщик, пароль администратора и BOINC Manager. Цена — отключённая изоляция приложений, решение зафиксировано в ADR-001.

### Обновлено
- [x] Тесты: Rust unit 83/83 (11 новых), frontend unit 636/636 (16 новых), `clippy -D warnings`, `vue-tsc`, `oxlint`, `i18n:check` 0/0/0. Linux: clippy и `cargo test` (71) в контейнере Ubuntu 22.04.
- [x] Ручная проверка на macOS 27.2 (Apple Silicon), запуск с PATH как из Finder: чистая установка → подключение → `/tasks`; перезапуск при работающем клиенте; холодный старт с автозапуском клиента; сбой скачивания (диалог остаётся, онбординг не помечен); Skip → «Install BOINC…» на экране подключения → установка → подключение.
- [x] `agent_docs/architecture.md`, `agent_docs/adr.md` (ADR-001), `agent_docs/development-history.md`

### Следующие шаги
- Обновлять версию клиента и контрольную сумму в `standalone_client.rs` вместе с рекомендованным релизом BOINC.
- Если одновременно есть системная и пользовательская установки, приоритет у системной; работающий пользовательский клиент при этом нужно остановить вручную.

## [2026-05-10] - CI: allow pnpm build script for @parcel/watcher

### Что сделано
- Исправлен падение последнего Build workflow на шаге `pnpm install --frozen-lockfile`.
- Перенесён build-script allowlist в `pnpm-workspace.yaml`: `allowBuilds` для актуального pnpm и `onlyBuiltDependencies` для v10-совместимости.

### Зачем
GitHub Actions использует `pnpm/action-setup@v4` с `version: latest`; свежий pnpm завершал install с `ERR_PNPM_IGNORED_BUILDS`, если dependency с build script не была разрешена в ожидаемой для этой версии конфигурации.

### Обновлено
- [x] Проверки: `pnpm install --frozen-lockfile`.
- [x] `agent_docs/development-history.md`
- [ ] `agent_docs/adr.md` — не требуется, это CI/dependency policy fix.

## [2026-05-09] - Issue #106: statistics separate chart project names

### Что сделано
- Исправлен режим Statistics / All separated: заголовки отдельных графиков теперь используют `project_name` из текущего списка проектов по `master_url`, как уже делал unique project dropdown.
- Fallback на URL сохранён для случаев, когда данные проекта ещё не загружены.
- Добавлен unit-тест, который проверяет, что separate chart titles показывают имя проекта, а не URL.

### Зачем
Issue #106 описывал расхождение UX: unique project view показывал человекочитаемое имя проекта, а all separated view показывал URL.

### Обновлено
- [x] Тесты: frontend unit 620/620, `i18n:check` 0/0/0.
- [x] `agent_docs/development-history.md`
- [ ] `agent_docs/adr.md` — не требуется, изменение следует существующей модели сопоставления статистики с проектами по `master_url`.

### Следующие шаги
- Визуально проверить Statistics / All separated в desktop dev app.

## [2026-05-09] - Issue #105: project scheduler RPC status

### Что сделано
- Реализовано отображение scheduler RPC состояния в существующей колонке `Status` на странице Projects:
  - `Scheduler request in progress` по полю `scheduler_rpc_in_progress` с приоритетом над pending-состоянием.
  - `Scheduler request pending: <reason>` по `sched_rpc_pending`.
  - `Communication deferred HH:MM:SS` по `min_rpc_time` с секундным countdown.
- Расширены Rust/TypeScript модели `Project` и парсер `get_project_status`.
- Добавлены i18n-ключи для статусов и причин RPC во все locale-файлы.
- Убран накопившийся шум `i18n:check`: валидатор теперь учитывает динамические ключи, отсутствующие переводы заполнены, неиспользуемые ключи удалены.
- Обновлены моки и тесты.

### Зачем
Issue #105 просил показывать пользователю реальный статус pull/scheduler request и задержку до следующей возможной связи с сервером проекта без отдельной колонки.

### Обновлено
- [x] Тесты: frontend unit 619/619, Rust unit 72/72, production build ok, `i18n:check` 0/0/0.
- [x] `agent_docs/development-history.md`
- [ ] `agent_docs/adr.md` — не требуется, изменение следует существующей BOINC RPC-модели.

### Следующие шаги
- Проверить визуально страницу Projects в dev server.

## [2026-04-19] - PR: BOINC first-run onboarding (takeover + install)

### Что сделано
- Объединённый upstream PR https://github.com/AufarZakiev/Fresco/pull/99 на ветке `feat/boinc-manager-takeover`.
- **Takeover**: `ManagerAutostartInfo` enum + команды `detect_boinc_manager_autostart`, `disable_boinc_manager_autostart`, `open_login_items_settings` в `src-tauri/src/lib.rs`. `OnboardingTakeoverDialog.vue`, хук в `App.vue` autoConnect, флаг `onboardingCompleted`, i18n `onboarding.takeover.*`.
- **Install** (первоначально планировался отдельным PR 2, влит сюда): команды `detect_boinc_install_options` + `install_boinc_via_brew`, расширен `resolve_boinc_exe` (Homebrew-пути на macOS). `BoincInstallDialog.vue` + тест, `runInstallOnboardingIfNeeded` в `App.vue`, флаг `installOnboardingCompleted`, i18n `onboarding.install.*`. brew-таймаут 900s.
- Codex review (takeover): 3 замечания исправлены.

### Зачем
На первом запуске пользователь мог получить два «лица BOINC» (Fresco рядом с официальным Manager) либо пустой ConnectView без подсказок, если BOINC не установлен. Оба онбординга живут в одном fallback-пути `autoConnect` и решают один сценарий первого запуска.

### Обновлено
- [x] Тесты: все фронт зелёные (593) + Rust unit (57)
- [x] agent_docs/development-history.md
- [ ] agent_docs/adr.md — не требуется
- [x] todo.md — устарел, PR 2 влит в #99

### Следующие шаги
- Ждать фидбек @AufarZakiev на объединённом #99.
