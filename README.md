# OffGrid Launcher 1.6.12

# OffGrid Launcher 1.0.4

## Зміни 1.0.2
- Каталоги модів і шейдерів розтягуються на доступну ширину вікна.
- Додана кнопка згортання у системний трей у верхній панелі.
- Натискання лівою кнопкою на іконку OffGrid у треї повертає вікно.

## Зміни 1.0.0
- Нікнейм перенесено в лівий край нижньої панелі; кнопки папок стоять поруч із «Грати».
- Налаштування вікна: ширина/висота, повноекранний режим, згортання у трей після запуску Minecraft.
- Розміри вікна зберігаються між запусками.
- Адаптивні відступи, розміри заголовків, компактні кнопки та горизонтальна прокрутка вкладок.
- Перемикачі модів замість кнопок з текстом.
- Modrinth: окремий каталог шейдерів із пошуком, сортуванням, пагінацією та встановленням.
- Окрема вкладка локальних шейдерпаків: список, увімкнення/вимкнення, видалення.

## Важливо про шейдери
Шейдерпаки встановлюються як ZIP у папку shaderpacks. Щоб Minecraft міг їх застосувати, збірка має містити сумісний shader loader, наприклад Iris або OptiFine. У цій версії лаунчер не встановлює Iris/OptiFine автоматично і не вмикає шейдер у налаштуваннях гри.

## Конфіг Minecraft
Налаштування FOV та чутливості миші заплановані окремо. Їх можна буде задавати через власний options.txt/конфіг, але я не змінював їх у цьому оновленні.

## Перевірка
Вихідний код підготовлено, але Rust/Windows-збірку треба перевірити в GitHub Actions. Не поширюй інсталятор, доки workflow не завершиться успішно і не буде перевірений запуск.



## Self-contained share links (1.2.0)
OffGrid creates a self-contained `offgrid://import/#...` link. The manifest is encrypted locally with AES-256-GCM and carried in the URL; no GitHub, Cloudflare, or OffGrid server is used. The link contains build name, Minecraft version, loader, and mod file hashes with Modrinth version IDs where found. On import, Modrinth-known mods are downloaded and SHA-1 verified. Mods not found in Modrinth must be supplied manually.

The encryption key is embedded in the link, so anyone who obtains the complete link can decrypt and import it. Treat the link as a private bearer link. Large mod lists create very long URLs; messaging apps may truncate them. The link does not contain the actual mod binaries or configs/world files.


## Modrinth modpacks (1.3.0)
Browse Modrinth modpacks, filter by Minecraft version, loader, category, and popularity, then install a selected release directly. Modpack links use the `offgrid://modpack/<project_id>/<version_id>` scheme and open an install preview in OffGrid Launcher when the Windows protocol handler is registered.


### Skin manager (1.3.9)
Local PNG skins are stored in this Windows user profile's WebView storage, not uploaded to an OffGrid account. The manager accepts 64×64 and legacy 64×32 PNG files. Public nickname lookup currently uses mc-heads.net. This is a texture preview, not yet a fully rendered 3D player model. Skin sharing between offline players and a hosted OffGrid Skin Service are not implemented yet.


## 1.6.12
- Compact Modrinth modpack catalog cards with short descriptions, latest version, download count and update date.
- Dedicated modpack details window: description, author, mod list, versions and screenshots.
- Install a specific modpack version directly from its details window.

## ZeroTier Multiplayer (Windows)

The Multiplayer tab integrates with an existing ZeroTier One installation. OffGrid can inspect the ZeroTier service, request an elevated service start through Windows UAC, join/leave a network by its 16-character Network ID, and display network status and assigned addresses. Network creation and member authorization remain in ZeroTier Central; OffGrid never asks for a ZeroTier account password or API token.

Install ZeroTier One from https://www.zerotier.com/download/ and create/manage networks at https://central.zerotier.com/. A private-network owner must authorize each new member device in ZeroTier Central. Minecraft LAN hosting and Windows Firewall configuration remain separate from ZeroTier connectivity.
