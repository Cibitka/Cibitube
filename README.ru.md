<p align="center">
  <img src="assets/banner.jpg" alt="Cibitube Banner" width="100%">
</p>

<p align="center">
  <a href="https://www.rust-lang.org/">
    <img src="https://img.shields.io/badge/Язык-Rust_2021-orange.svg?style=for-the-badge&logo=rust" alt="Rust">
  </a>
  <a href="https://github.com/emilk/egui">
    <img src="https://img.shields.io/badge/Интерфейс-egui_%2F_eframe_0.30-10b981.svg?style=for-the-badge" alt="egui">
  </a>
  <a href="https://mpv.io/">
    <img src="https://img.shields.io/badge/Бэкенд-MPV_%2B_yt--dlp-e11d48.svg?style=for-the-badge" alt="MPV">
  </a>
  <a href="https://github.com/Cibitka/Cibitube/releases">
    <img src="https://img.shields.io/badge/Платформы-Linux-3b82f6.svg?style=for-the-badge&logo=linux" alt="Платформы">
  </a>
  <a href="https://github.com/Cibitka/Cibitube/releases/latest">
    <img src="https://img.shields.io/github/v/release/Cibitka/Cibitube?style=for-the-badge&color=8b5cf6&label=Скачать%20Релиз" alt="Релиз">
  </a>
  <a href="https://boosty.to/zch_cibitka/donate">
    <img src="https://img.shields.io/badge/Boosty-Поддержать-f15f2c.svg?style=for-the-badge&logo=boosty" alt="Boosty Поддержать">
  </a>
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/Лицензия-MIT-gray.svg?style=for-the-badge" alt="Лицензия">
  </a>
</p>

<p align="center">
  <a href="README.md"><b>🇬🇧 Read in English (README.md)</b></a> &nbsp;•&nbsp; <b>Русский</b> &nbsp;•&nbsp; <a href="docs/GOOGLE_DRIVE_SYNC_SETUP.md"><b>☁️ Настройка Google Диска</b></a> &nbsp;•&nbsp; <a href="https://github.com/Cibitka/Cibitube/releases/latest"><b>📥 Релизы</b></a>
</p>

---

# Cibitube — Нативный YouTube Music плеер для ПК

**Cibitube** — нативный клиент YouTube Music на **Rust, egui, mpv и yt-dlp**. При переходе между разделами управление остаётся под рукой. В широком окне рядом с медиатекой можно открыть очередь или синхронный текст песни.

### ✨ Возможности
- ⚡ **Легковесность и скорость**: Нативный GUI на Rust 2021 + egui/eframe 0.30 с прямым управлением через сокет MPV IPC.
- 🔄 **Синхронизация компьютеров**: Бесплатная синхронизация очереди и секунды трека через `cibitube_sync_state.json` на вашем Google Диске.
- 🖼️ **Умный загрузчик**: Скачивание треков с опциями вшивания тегов, сохранения обложек `.jpg` и скачивания караоке-текстов `.lrc` из LRCLIB.
- 🌐 **Двуязычный интерфейс**: Переключение между русским и английским в один клик.
- ⏱️ В полном плеере нажмите на часы, чтобы изменить скорость (0,5×–2×), включить сохранение тональности или поставить воспроизведение на паузу через 1, 5, 15, 30, 45 или 60 минут.
- 🛡️ **Безопасность**: Права доступа `0600` при создании файлов с куками, атомарное сохранение через временный файл, создание бэкапа `settings.json.bak-<timestamp>` при повреждении.

---

### Оформление и клавиатура

В разделе **Настройки → Внешний вид** попробуйте системную, светлую, тёмную или AMOLED-тему. Выберите готовый акцент, введите шесть цифр HEX или воспользуйтесь палитрой. Если включить цвет от обложки, для треков без изображения сохранится выбранный акцент. Стекло и уменьшение движения настраиваются отдельно. Нажмите **Сохранить**, чтобы оставить изменения, или **Отменить**, чтобы вернуть прежний вид. Сброс тоже нужно сохранить.

`Ctrl+K` открывает поиск, пробел управляет воспроизведением, `Alt+←` и `Alt+→` переключают треки. Когда строка трека в фокусе, нажмите `Shift+F10`, чтобы открыть меню. Стрелки перемещают выбор, `Enter` выполняет команду, `Esc` возвращает фокус на строку.

### Скриншоты

![Полный плеер в светлой теме](docs/media/now-playing.png)

<p align="center">
  <img src="docs/media/favorites.png" alt="Любимые треки, синхронный текст и мини-плеер" width="48%">
  <img src="docs/media/my-wave.png" alt="Настройка «Своей волны»" width="48%">
</p>

На экранах показаны тестовые треки и обложки.

---

### Вход через Google

В настроенной сборке для Linux или Windows откройте **Настройки → Аккаунты → Войти через Google**. Выберите аккаунт в браузере по умолчанию и разрешите чтение плейлистов YouTube. Вернитесь в Cibitube. Плеер запросит плейлисты из медиатеки YouTube Music. Чтобы подключить ещё один профиль, нажмите **Добавить аккаунт Google**. Для смены профиля нажмите **Переключиться** рядом с его именем.

Пока проект Google находится в режиме тестирования, войти могут только добавленные тестировщики. Если Google отказывает в доступе, проверьте, какой аккаунт выбран в браузере.

Для локальной установки владелец проекта может указать путь к файлу клиента Cibitube Desktop в переменной окружения `CIBITUBE_GOOGLE_OAUTH_FILE` или сохранить его как `cibitube/google-oauth.json` в папке настроек пользователя (`$XDG_CONFIG_HOME` или `~/.config` в Linux, `%APPDATA%` в Windows). Для другого проекта Google используйте **Дополнительно → Использовать свой OAuth-клиент** и выберите JSON типа Desktop app с включённым YouTube Data API v3. Храните файл вне репозитория.

Вход даёт доступ на чтение к вашим плейлистам YouTube Music. Их можно открыть в медиатеке и использовать в «Своей волне». Для редактирования и других функций YouTube Music есть **Запасной вход**. Чтобы вернуться к нему, выберите **Отключить Google**. Существующий аккаунт сохраняется отдельно.

Для автовхода Cibitube сохраняет данные OAuth в системном хранилище (Secret Service в Linux, диспетчер учётных данных в Windows). Если хранилище недоступно, вход действует до закрытия приложения. Удалить разрешение Google можно в [настройках аккаунта](https://myaccount.google.com/connections).

### Тестовая сборка для Windows x64

[Отчёт об обновлении](CHANGELOG.md) · [Сборки Windows в GitHub Actions](https://github.com/Cibitka/Cibitube/actions/workflows/windows.yml)

Войдите в GitHub, откройте успешный запуск **Windows GUI** и выберите один из двух архивов в **Artifacts**.

- **Установщик** — распакуйте `Cibitube-Setup-x64` и откройте `Cibitube-Setup-x64.exe`. Выберите папку и ярлыки. По умолчанию включён только ярлык в меню «Пуск». Ярлык на рабочем столе можно включить отдельно. Права администратора не нужны.
- **Переносная версия** — распакуйте весь архив `cibitube-windows-x86_64` в новую папку. Откройте `cibitube.exe` и оставьте рядом папку `tools`.

Для обновления закройте Cibitube и запустите новый установщик. Мастер запомнит папку и выбор ярлыков. Удалить установленную версию можно через «Параметры» → «Приложения» в Windows.

Обе версии содержат mpv, yt-dlp, Node.js, FFmpeg и ffprobe. Если OpenGL не запускается, плеер пробует резервную отрисовку через wgpu. Если запуск всё равно не удался, сохраните текст ошибки и версию Windows.

Тестовый EXE не подписан. Windows может показать [предупреждение SmartScreen](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation). Оставьте защиту включённой. Если Windows сообщает о конкретной угрозе, не запускайте файл. [Code signing policy](docs/WINDOWS_SIGNING.md)

Обычный запуск не открывает консоль. Для текста включите трек и откройте Windows Terminal в папке установки (обычно `%LOCALAPPDATA%\Programs\Cibitube`). Запустите `.\cibitube-lyrics.cmd` или `.\cibitube-lyrics.cmd --animation ascii --color cyan`. Команда `.\cibitube.exe --lyrics` также поддерживается. Если оболочка сразу возвращает приглашение ввода, используйте файл CMD.

### 📦 Зависимости

Для работы десктопной версии Cibitube необходимы:
- `mpv` (с поддержкой IPC)
- `yt-dlp`
- `ffmpeg` (*обязателен для извлечения аудио, вшивания обложек и метаданных*)

#### Ubuntu / Debian:
```bash
sudo apt update
sudo apt install mpv yt-dlp ffmpeg libasound2-dev libssl-dev pkg-config
```

#### Arch Linux:
```bash
sudo pacman -S mpv yt-dlp ffmpeg alsa-lib openssl
```

#### Fedora:
```bash
sudo dnf install mpv yt-dlp ffmpeg alsa-lib-devel openssl-devel
```

---

### 🔨 Сборка из исходников

```bash
git clone https://github.com/Cibitka/Cibitube.git
cd Cibitube
cargo build --release --locked
```

Собранный исполняемый файл находится в `target/release/cibitube`.
Установка в директорию пользователя:
```bash
install -Dm755 target/release/cibitube ~/.local/bin/cibitube
```

### ⚙️ Файлы конфигурации

Настройки и сохраненные данные авторизации располагаются по путям:
- Linux: `~/.local/share/cibitube/settings.json`

Права доступа `0600` устанавливаются сразу при создании. При ошибке парсинга файл не затирается, а сохраняется в бэкап (`settings.json.bak-<метка_времени>`).

---

### ☁️ Синхронизация между устройствами

Cibitube сохраняет позицию воспроизведения и очередь в файл `Cibitube-Sync/cibitube_sync_state.json` на вашем личном Google Диске.

Подробная инструкция: [docs/GOOGLE_DRIVE_SYNC_SETUP.md](docs/GOOGLE_DRIVE_SYNC_SETUP.md).

---

### ☕ Поддержать автора

Проект Cibitube полностью бесплатен. Вы можете добровольно поддержать развитие плеера:
- **Boosty (Карты РФ, МИР, СБП, зарубежные карты)**: [https://boosty.to/zch_cibitka/donate](https://boosty.to/zch_cibitka/donate)
- **USDT (сеть TON) / TON**: `UQDTl3ZXiUqMwQG-pWw3W2OvphGb9jRUGv6Wmsn1ZBOHV8NO`

---

### 📄 Лицензия

Десктопная версия распространяется под лицензией [MIT](LICENSE).


### Текст песни в терминале (Linux, Windows)

![Крупный текст в терминале на тестовом треке](docs/media/terminal-lyrics.png)

Запустите Cibitube и включите трек. В Windows откройте PowerShell в папке установки и выберите один из режимов.

```powershell
.\cibitube-lyrics.cmd
.\cibitube-lyrics.cmd --animation
.\cibitube-lyrics.cmd --animation ascii --color cyan
```

В Linux выполните команду в терминале.

```sh
cibitube --lyrics
```

Текст выводится построчно, активная строка подсвечивается зелёным.
Для крупных букв по центру и анимированной смены строк:

```sh
cibitube --lyrics --animation
cibitube --lyrics --animation ascii
```

- `--animation ascii` — крупные буквы из расширенного набора символов (`@`, `#`, `%`, `*`, `+`, `/`, `\`, `|` и других), подобранных по плотности и направлению штрихов. Без указания режима сохраняются квадратные блоки.
- `cibitube --help` — команды, режимы, цвета и горячие клавиши.
- `--color cyan` — цвет текста и полоски длительности. Доступны `mint`, `green`, `cyan`, `blue`, `purple`, `pink`, `red`, `orange`, `yellow`, `white`; свой цвет: `--color "#ff8800"`. `--no-color` отключает цвета.
- Под временем трека отображается полоска длительности, которая учитывает паузу и перемотку. Пример: `cibitube --lyrics --animation ascii --color cyan`.
- `cibitube --text` — синоним `--lyrics`; с ним тоже работает `--animation`.
- Оба режима следуют за плеером: сменой трека, паузой, перемоткой, общим и индивидуальным сдвигами текста. Второй аудиоплеер не запускается.
- Анимация показывает текущую **строку с таймингом**. Длинные строки переносятся, размер букв подстраивается под терминал. Поддерживаются кириллица и латиница.
- Текст без таймингов помечается **«Без синхронизации»** и отображается обычным списком. Анимация не создаёт недостающие тайминги.
- **Ctrl+→ / Ctrl+←** — следующий / предыдущий трек; **Ctrl+пробел** — пауза / продолжение в обоих режимах. Терминал должен передавать эти сочетания приложению.
- В анимации видны текущее и общее время. Квадратные буквы переносятся под размер окна; в окне, слишком маленьком для анимации, отображается обычный список строк.
- **Ctrl+C** закрывает просмотр и возвращает курсор. Музыка продолжает играть.
- Сохранить текущий текст один раз в файл: `cibitube --lyrics > lyrics.txt`. В файле не будет анимации и управляющих кодов терминала.
- `cibitube --help` показывает команды, `cibitube --version` — версию сборки.

Команды пока работают на **Linux** и подключаются к Cibitube в том же сеансе рабочего стола. После установки сборки с этой функцией перезапустите плеер. В релизе v0.2.10 и подготовленном для него пакете AUR этих команд ещё нет.

### Системный трей (Linux)

Если рабочее окружение предоставляет системный трей, закрытие окна скрывает
Cibitube в трей и сохраняет воспроизведение. Нажатие на значок возвращает окно;
в меню есть пауза, переключение треков и «Выйти». Если трей недоступен, закрытие
работает обычно.
