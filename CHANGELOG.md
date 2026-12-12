# OffGrid Launcher 1.7.0 — Smart Repair v3: Mod Attribution

- Added exact Java class ownership lookup: stack-frame class names are normalized for Fabric/Knot and Forge/NeoForge transformer prefixes, then matched against class entries inside local mod JAR archives.
- Reads available mod identity metadata from `fabric.mod.json`, nested Quilt `quilt.mod.json`, `META-INF/mods.toml`, `META-INF/neoforge.mods.toml`, and `mcmod.info` (mod ID, display name and version when present).
- Shows the owning JAR, metadata, exact class name and an explanation in Smart Repair.
- Distinguishes class ownership from root-cause certainty: a mod containing a class from the stack is a strong ownership match, not proof that it caused the crash.
- Keeps analysis read-only; no mods or build files are changed.
- Adds unit tests for Knot/Fabric and Forge/NeoForge stack-frame normalization and clean-log behavior.

# OffGrid Launcher 1.7.0 — Smart Repair (development preview)

- Added evidence-based analysis of the latest Minecraft log and crash report.
- Detects common signatures for Java heap exhaustion, Java class-version mismatch, missing/incompatible mod dependencies, Mixin failures, missing classes/methods, duplicate mods, mod loading failures, graphics initialization errors, insufficient resources/disk space, and file access errors.
- Displays severity, matched log evidence, and a suggested next check in the existing diagnostics window.
- Analysis is read-only: no mods, configs, worlds, or launcher files are modified automatically.
- This is the first Smart Repair increment; it does not yet perform automatic repairs.

# OffGrid Launcher 1.6.30 — Native ZeroTier Helper

- Replaced the PowerShell-based elevated ZeroTier command runner with a native Windows UAC helper mode in the OffGrid executable.
- Runs elevated ZeroTier CLI and Windows service configuration commands without visible PowerShell or CMD windows.
- Preserves the existing ZeroTier network detection, parsing, status cache, and UI command contracts.
- UAC cancellation is reported as a normal cancelled operation.

# OffGrid Launcher 1.6.29 — ZeroTier UAC quoting fix

- Fixed invalid Rust string escaping in the elevated PowerShell launch command.
- Uses a Rust raw string literal and safely quotes the temporary script path for PowerShell.
- Preserves the ZeroTier network parsing changes from 1.6.28.

# OffGrid Launcher 1.6.28 — ZeroTier Network Detection Fix

- Reworked elevated ZeroTier CLI execution: the CLI now runs inside a dedicated UAC-elevated PowerShell process.
- Captures command output directly to UTF-8 files to avoid nested cmd/PowerShell encoding and quoting problems.
- Preserves CLI error output so token/permission failures are reported instead of silently appearing as an empty network list.
- Made `listnetworks` parsing tolerant of a UTF-8 BOM and column layout variations; extracts Network ID, name, status and managed IP addresses.
- Shows a diagnostic message if the CLI responds but no network rows can be parsed.

# OffGrid Launcher 1.6.27 — ZeroTier Address Parsing Fix

- Hardened `zerotier-cli listnetworks` parsing: managed IPv4/IPv6 addresses are detected across trailing columns instead of assuming a fixed column.
- Added an explicit empty-state message when a connected network has not yet assigned a managed IP.
- Added one-click copying of visible peer Node IDs.
- Clarified that a peer `path` is a transport endpoint, not the peer's ZeroTier-managed IP; CLI-visible peers are not a complete member directory.

# OffGrid Launcher 1.6.26

- Added local ZeroTier device identity display (Windows computer name and Node ID).
- Added copy actions for the local Node ID and assigned ZeroTier IP addresses.
- Added per-entry removal and full clearing for recent Network IDs without disconnecting networks.
- Clarified that CLI-visible peers are not the full ZeroTier Central member list.
- Added a local identity.public fallback for showing the Node ID when CLI token access is unavailable.

# OffGrid Launcher 1.6.25 — ZeroTier Permission Fix

- Added an explicit Windows UAC flow for ZeroTier join/leave operations that need access to the protected authentication token.
- Added an elevated, user-initiated status refresh; background polling uses the last successful status cache and never triggers repeated UAC prompts.
- The launcher itself remains a normal, non-elevated process.
- Cancellation of the Windows permission prompt is reported as a recoverable action cancellation.

# OffGrid Launcher 1.6.24 — ZeroTier Stability Fix

- Всі виклики ZeroTier CLI та Windows Service Control запускаються без видимих консольних вікон (`CREATE_NO_WINDOW`).
- Перевірка ZeroTier та мережеві операції перенесені у фонові потоки Tauri, щоб не блокувати інтерфейс.
- Усунуто паралельні повторні перевірки статусу; оновлення виконується лише у відкритій вкладці «Мультиплеєр» та коли вікно активне.
- Інтервал фонового оновлення збільшено до 20 секунд; після підключення виконується кілька контрольних оновлень.
- Додано ручний шлях запуску через «Служби Windows», якщо автоматичний запуск ZeroTier не спрацював.
- Покращено пошук графічного застосунку ZeroTier у стандартних каталогах встановлення.

# OffGrid Launcher 1.6.23 — ZeroTier Improvements

- Додано копіювання Network ID та IP-адрес одним натисканням.
- Додано вставлення Network ID з буфера обміну та історію останніх мереж.
- Додано список видимих ZeroTier-вузлів через локальний CLI (це не повний список учасників Central).
- Додано перевірку TCP-доступності IP/порту друга.
- Додано автоматичне оновлення стану мережі кожні 12 секунд у вкладці «Мультиплеєр».
- Додано перемикач автозапуску системної служби ZeroTier у налаштуваннях.
- Для зміни системного автозапуску Windows запитує UAC; лаунчер не потрібно постійно запускати адміністратором.

# OffGrid Launcher — Changelog

## 1.6.22 — ZeroTier Integration
- Додано вкладку «Мультиплеєр» для керування ZeroTier у Windows.
- Перевірка встановлення ZeroTier One та стану системної служби.
- Запуск служби з підтвердженням UAC Windows.
- Підключення та відключення від мережі за Network ID.
- Відображення мереж, стану та призначених IP-адрес.
- Додано інструкцію зі створення мережі, авторизації друзів і підключення до LAN-світу.
- Додано базову пам’ятку з усунення проблем підключення.


## 1.6.21
- Added per-build Snapshots: create, list, restore and delete checkpoints.
- Checkpoints include mods, configs, resource packs and shader packs; worlds are excluded intentionally.
- Restoring a checkpoint automatically creates a safety checkpoint first.
- Added a catalog of official Minecraft Java test versions and installation into a separate Vanilla build.

- Fixed opening external links in all Modrinth project and modpack descriptions through the system browser.
- Added a shared, HTTP/HTTPS-only Tauri command for external link handling.

## 1.6.19\n- Fixed Modrinth shader/resource-pack project icons in detail windows.\n- Improved mixed Markdown/HTML description rendering, including images and links.\n\n## 1.6.18
- Додано детальні сторінки Modrinth для шейдерів і ресурспаків.
- Додано перегляд опису, автора, статистики, галереї та доступних версій.
- Додано встановлення конкретної сумісної версії з перевіркою SHA-1.

# OffGrid Launcher 1.6.17

- Fixed the maintenance settings shortcut to call the existing `openDiagnostics` handler.

- Перероблено вікно налаштувань: категорії, окрема прокрутка вмісту, закріплені заголовок і нижня панель збереження.
- Додано профільні налаштування: окремий локальний скін, обсяг RAM та улюблена збірка для кожного офлайн-профілю.
- Додано розділи Minecraft, Java, Інтерфейс, Скіни та Обслуговування.
- Збережено сумісність із попередніми глобальними налаштуваннями та локальними скінами.

# Changelog

## 1.6.16
- Expanded the home dashboard into a launcher hub with build statistics, quick links to core tools, and a direct launch action for the active build.
- Added persistent favorite builds with star controls in the sidebar and dashboard.
- Improved recent-build cards with installation status and quick navigation.
- Added a one-click shortcut to check Modrinth mod updates for the active build.


## 1.6.15
- Added screenshot zoom controls with mouse-wheel zoom, plus/minus buttons, reset, double-click zoom, and drag-to-pan while zoomed.
- Preserved screenshot gallery navigation and reset zoom/pan when switching between screenshots.


## 1.6.14
- Set the minimum launcher window size to 1160×780 and updated the default window dimensions.
- Reworked Modrinth catalog cards for responsive 5/4/3/2-column layouts, preventing narrow text columns and title overflow.
- Fixed the modpack details dialog layout so the header, tabs and install actions remain fixed while only the selected tab content scrolls.
- Improved Markdown descriptions with reference-style links/images, ordered lists, strikethrough, horizontal rules and safer wrapping.


## 1.6.13
- Reworked Modrinth catalog cards into a wider five-column layout on large screens with aligned titles, compact descriptions, and clearer metadata.
- Added safe Markdown rendering for modpack descriptions, including headings, emphasis, lists, inline code, images, and clickable external links.
- Added an enlarged screenshot lightbox with previous/next navigation and Escape/arrow-key controls.
- Improved modpack details layout to avoid horizontal overflow and keep the content area independently scrollable.

## 1.6.12
- Reworked Modrinth modpack cards into compact layouts with bounded descriptions and clearer metadata.
- Added a dedicated modpack details window with description, author, download statistics, mod list, available versions, and gallery tabs.
- Added direct installation of a selected modpack version from the details window.
- Kept existing Modrinth search, filters, sharing, and installation flows.

# OffGrid Launcher 1.6.11

- Added a per-build world manager: list, search, open the saves folder, delete, import and export worlds as ZIP archives.
- World ZIP import validates archive paths, requires `level.dat`, refuses overwrites, rejects symbolic links, and limits uncompressed content to 8 GB.
- Added expanded build information: Minecraft version, loader, installation state, mod count, build ID and world count.
- Added multiple local offline player profiles with add, switch and remove actions; the active nickname is saved to launcher settings.

## 1.6.10

- Додано пошук серед встановлених шейдерів у розділі «Мої шейдери».
- Додано пошук серед встановлених ресурспаків у розділі «Мої ресурспаки».
- Пошук фільтрує локальний список за назвою файлу; перемикачі стану та видалення працюють для відфільтрованих елементів.

## 1.6.9
- Додано менеджер ресурспаків: каталог Modrinth, встановлення, увімкнення/вимкнення та видалення.
- Додано пошук і сортування локальних збірок.
- Додано блок нещодавно запущених збірок на головній.

# OffGrid Launcher 1.6.8

- Added build renaming without changing instance files.
- Added full instance duplication, preserving mods, configs, resource packs, shader packs, saves and other build files.
- Added safeguards against empty names and partial copies after filesystem errors.

# OffGrid Launcher 1.6.7

- Added per-build diagnostics with the latest Minecraft crash report and latest.log.
- Added report count, refresh, copy-to-clipboard and build-folder shortcuts.
- Diagnostic text is limited to a safe excerpt to keep the UI responsive.

# OffGrid Launcher 1.6.6

- Fixed settings and other modal windows appearing behind foreground UI elements.
- Added a dedicated high stacking layer and opaque modal surface to prevent background text from showing through, including in smaller window sizes.

# OffGrid Launcher 1.6.5

- Added a Java runtime check in launcher settings for managed Java 8, 17 and 21 installations.
- Improved RAM allocation guidance for lightweight, modded and large modpack builds.

# OffGrid Launcher 1.6.4

- Fixed Rust command attributes for dependency checking and Modrinth mod updates.

# OffGrid Launcher 1.6.3

- Added Modrinth metadata-based checks for required dependencies, including missing and incompatible dependency warnings.
- Launcher window is restored and focused from the system tray after Minecraft exits or crashes when minimize-to-tray is enabled.

# OffGrid Launcher 1.6.2

- Added per-mod and bulk Modrinth update actions.
- Update downloads are staged and SHA-1 checked before replacing installed JARs.
- Previous files are preserved in each build's `.offgrid-backups` directory for manual rollback.
- Long current/new file lists are collapsed under “Деталі файлів”.

# OffGrid Launcher 1.6.1

- Added the missing visible “Перевірити оновлення” button to the installed-mods tab.
- Added a Modrinth-backed update check for projects tracked in the local Modrinth manifest.
- Displays available version and current/latest file names; checking remains manual.

# OffGrid Launcher 1.6.0

- Added manual Modrinth update checking for mods installed through the Modrinth integration.
- New installs now record their Modrinth version IDs for future update comparisons.
- Required dependencies continue to be resolved and installed automatically during Modrinth installs.

# OffGrid Launcher 1.5.9

- Fixed Modrinth mod and shader result lists expanding over the search and tab controls after repeated “Load more” actions.
- Preserved a maximized native window when closing launcher settings.

# OffGrid Launcher 1.5.8

- Mod and shader browsing results now expand to use the available vertical workspace.
- Modpack catalog results now use the remaining window height with internal scrolling.
- Increased the sidebar skin preview height for a larger character display.

# OffGrid Launcher 1.5.7

- Added search and status filtering to the installed-mods tab.
- Moved build imports into the left navigation with ZIP/link choice.
- Added compact skin preview and OffGrid skin-system toggle to the sidebar (hidden only on dashboard).
- Simplified top actions to tray minimize and settings.
- Expanded workspace and catalog/list areas to use available window width.
- Disabled mods are stored in the instance `disabled-mods` directory.

# OffGrid Launcher 1.5.6

- Added instant search to the installed-mod list in each build.
- Disabled mods are now moved into the build's `disabled-mods` folder and can be re-enabled from the launcher.
- Existing enable/disable and delete controls remain available.

## 1.3.8
- Added a dedicated Home screen with a navigation button in the sidebar.
- Added an animated 3D-style player preview using the current offline nickname.
- Added entry points for skin management and ready-made Modrinth modpacks.
- Added a Top 5 Modrinth modpack list sorted by downloads.
- Kept the existing instance management and modpack catalog available from the Home screen.

## 1.3.6
- Fixed Rust E0507 move errors in Modrinth catalog version-enrichment tasks by cloning the HTTP client and selected filters per task.

## 1.3.5
- Fixed Rust E0308 type mismatch in Modrinth catalog result collection by owning each search hit while enriching it with version metadata.

## 1.3.4
- Fixed initial modpack release selection so the selected release always matches the chosen Minecraft version and loader.

## 1.3.3
- Fixed Modrinth version metadata parsing: reads `game_versions` and `loaders` from the version object, not dependencies.
- Catalog now validates real version/loader combinations for each modpack.
- Modpack cards show an actual available Minecraft version, loader, and release.
- Installation dialog only offers versions and loaders that exist for the selected modpack.
- Install dialog defaults to an available release and prevents invalid combinations.

## 1.3.2
- Fixed Modrinth modpack installation flow to create and select a separate instance.
- Added compatible modpack version lookup by Minecraft version and loader.
- Added an installation dialog for choosing Minecraft, loader, and modpack release when filters are incomplete.
- Moved the Modrinth modpack catalog into the left sidebar below New Build.
- Removed the modpack catalog from the selected-instance tabs.
- Added a reset-filters action to the modpack catalog.

## 1.3.1
- Fixed TypeScript typing for the Modrinth modpacks tab (`modpacks` view).

# Changelog

## 1.3.0
- Added a Modrinth modpack catalog with search, sorting, Minecraft version, loader, and category filters.
- Added direct installation of Modrinth `.mrpack` releases, including required files and client overrides.
- Added `offgrid://modpack/<project>/<version>` sharing links and an install preview when a link is opened.
- Registered the `offgrid` deep-link scheme for the Windows installer.

## 1.2.3
- Preserve the Modrinth catalog and result-list scroll positions after installing a mod.
- Highlight the game settings save button with a restrained green accent.

## 1.2.2
- Added a dedicated post-import dialog listing mods that could not be resolved from Modrinth.
- Added a button to open the imported instance's mods folder.
- A failed individual mod download no longer aborts the whole link import; other matching mods remain installed.

## 1.2.1
- Fixed tray minimize permission by allowing `core:window:allow-hide` in the default Tauri capability.

# Changelog

## 1.0.4
- Fixed Windows GitHub Actions workflow to locate the project directory containing `package.json` and `src-tauri/Cargo.toml`, including nested repository layouts.
- Updated Rust cache and installer artifact paths to work with the discovered project root.


## 1.0.3
- Added multi-file local `.jar` import into the selected Fabric/Forge/NeoForge instance.
- Duplicate filenames are preserved by automatically adding a numbered suffix.
- File picker filters for `.jar` files.


## 1.0.2
- Expanded mod and shader catalog layouts to use the available window width.
- Added a top-bar button to hide OffGrid into the system tray.
- Fixed tray left-click behavior so it restores the launcher window instead of opening the tray menu.
- Updated the Windows workflow to Node.js 24.


## 1.0.0
- Moved the player nickname to the far left of the bottom bar.
- Moved mods/build folder shortcuts next to the Play button.
- Added saved launcher window width/height, fullscreen and minimize-to-tray preferences.
- Added responsive sizing and compact layouts for smaller windows.
- Replaced mod enable/disable text buttons with toggle switches.
- Added Modrinth shader discovery, sorting, pagination, install and local shaderpack management.

## 0.9.0
- Modrinth catalog loads without a search term; sorting, pagination and local mod manager.


## 1.1.0
- Added GitHub-hosted share links: publish a build manifest to `shared-packs/` and import it by link.
- Mod files are matched against Modrinth by SHA-1; unresolved files are reported for manual import.
- Added per-instance Minecraft FOV, mouse sensitivity and language settings stored in `options.txt`.
- Added a stop-game command and live tail of `launcher.log` in the footer.
- Added launch animation and link-import entry point.
- Added GitHub repository and Personal Access Token settings.


## 1.2.0
- Fixed Base64URL regular expressions in encrypted share-link generation so the TypeScript build can parse the code.
- Replaced GitHub-hosted manifests with self-contained encrypted `offgrid://import/#...` links.
- AES-256-GCM encryption is performed locally in the launcher; the link contains the encrypted manifest and decryption key.
- Removed GitHub token/repository settings and all GitHub share-link API calls.
- Import resolves Modrinth version IDs and verifies downloaded mod files against SHA-1 hashes.
- Unmatched mods are listed for manual transfer.


## 1.3.7
- Додано налаштування встановлення CustomSkinLoader перед запуском сумісної збірки.
- Додано підтвердження встановлення; скасування не блокує запуск гри.
- Додано параметри запиту та автоматичного встановлення моду скінів.
- Синхронізація скінів між Offline-профілями та власний Skin Service залишаються на етапі перевірки.

## 1.3.9
- Added local PNG skin import (64×64 and legacy 64×32) with per-device persistence.
- Added public skin lookup by Minecraft nickname through mc-heads.net, with preview and apply action.
- Dashboard now displays the selected skin texture; added a dedicated skin manager page.
- Skin sync is clearly marked as not yet active; CustomSkinLoader multiplayer visibility still requires two-client testing.


## 1.4.0
- Replaced flat skin texture thumbnails with an interactive 3D Minecraft player preview powered by skinview3d.
- Added mouse/touch drag rotation and zoom in the dashboard and skin manager.
- Kept the local PNG skin workflow and nickname search.


## 1.4.1
- Added a native command that copies the selected PNG skin into the selected instance's CustomSkinLoader LocalSkin directory.
- Configures CustomSkinLoader's LocalSkin provider as the first skin source for the instance.
- The launcher now prepares the selected local skin before starting Minecraft.
- Nickname-search results are downloaded and stored locally as PNG data before use.


## 1.5.0
- Added an optional LAN OffGrid Skin Service using the CustomSkinAPI R2 format.
- Added local HTTP endpoints for player profiles and SHA-256-addressed PNG textures.
- Added publish-current-skin, start-service, and connect-selected-instance controls.
- CustomSkinLoader configuration now prioritizes local skin, then the configured OffGrid service, then public providers.
- Existing OffGrid service configuration is preserved when the local skin is applied before game launch.
- The LAN service is read-only to connected clients; skins are published from the launcher host.


## 1.5.1
- Fixed an incorrectly escaped URL regular expression in the skin search result downloader that prevented the TypeScript build from parsing.


## 1.5.2
- Declared the missing React state hooks for Skin Service address, root URL, and busy state.


## 1.5.3
- Fixed the Skin Service HTTP fallback response type by returning an empty byte vector with HTTP 404, matching the response body type used by successful routes.


## 1.5.4
- Removed the experimental OffGrid LAN Skin Service and its UI, HTTP server commands, and server-only dependencies.
- Kept local PNG skin installation and CustomSkinLoader integration.
- Removed the obsolete OffGridSkinService provider from local CustomSkinLoader configuration.
- Updated the skin manager note to explain that CustomSkinLoader handles skins from player names without a separate OffGrid server.


## 1.5.5
- Fixed mismatched JSX closing tags in the skin manager after removing the experimental LAN Skin Service panel.

## 1.7.1 — Smart Repair diagnostic refinement

- Resolve explicit Mixin error references to the owning class inside the matching mod JAR.
- Reduce false positives from OpenGL capability info and warning-only missing classes.
- Add Rust tests for the new parsing and filtering behavior.

## 1.7.2 — Fabric Mixin parser correction

- Parse real Fabric/Sponge `config.json:MixinClass from mod <id>` failure references.
- Add regression test based on the actual reported log line.

## 1.7.3 — Fix Rust type mismatch in Mixin attribution

- Fixed `Option<String>` / `String` mismatch when adding a confirmed JAR class candidate.
- Kept the Mixin-reference parsing and warning-filter changes from 1.7.2.
- Rust compilation must be confirmed by GitHub Actions before installation.

## 1.7.4 — Diagnostics workspace and crash prompt

- Rebuilt diagnostics as a large workspace matching the Settings window pattern.
- Build title and close control remain fixed; only diagnostic content scrolls.
- Refresh, copy, and open-folder actions stay in a fixed footer.
- Abnormal Minecraft exit automatically opens diagnostics for the exact build that exited.
- Diagnostics retains the build identity even if the active build changes.
- Candidate label no longer claims every owner class came from a stack frame.
