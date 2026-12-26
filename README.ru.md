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

**Cibitube** — быстрый и легковесный клиент YouTube Music на чистом **Rust + egui + MPV + yt-dlp**. Запускается моментально и потребляет ~30 МБ оперативной памяти вместо 500+ МБ у Electron-плееров.


### ✨ Возможности
- ⚡ **Легковесность и скорость**: Нативный GUI на Rust 2021 + egui/eframe 0.30 с прямым управлением через сокет MPV IPC.
- 🔄 **Синхронизация компьютеров**: Бесплатная синхронизация очереди и секунды трека через `cibitube_sync_state.json` на вашем Google Диске.
- 🖼️ **Умный загрузчик**: Скачивание треков с опциями вшивания тегов, сохранения обложек `.jpg` и скачивания караоке-текстов `.lrc` из LRCLIB.
- 🌐 **Двуязычный интерфейс**: Переключение между русским и английским в один клик.
- ⏱️ **Управление звуком**: Таймер сна (15/30/45/60 мин), скорость и тональность (0.5x–2.0x), громкость из настроек.
- 🛡️ **Безопасность**: Права доступа `0600` при создании файлов с куками, атомарное сохранение через временный файл, создание бэкапа `settings.json.bak-<timestamp>` при повреждении.

---

### Скриншоты

![Большой плеер с подсветкой в цвет обложки](docs/media/now-playing.png)

<p align="center">
  <img src="docs/media/favorites.png" alt="Любимые треки и мини-плеер" width="48%">
  <img src="docs/media/my-wave.png" alt="Настройка «Своей волны»" width="48%">
</p>

На экранах показаны тестовые треки и обложки.

---

### Тестовая сборка для Windows x64

[Отчёт об обновлении](CHANGELOG.md) · [Сборки Windows в GitHub Actions](https://github.com/Cibitka/Cibitube/actions/workflows/windows.yml)

1. Войдите в GitHub и откройте успешный запуск **Windows GUI**. Скачайте `cibitube-windows-x86_64` из раздела **Artifacts** и распакуйте ZIP.
2. Установите `mpv.exe` для воспроизведения. Для работы с онлайн-треками и загрузками понадобятся `yt-dlp.exe`, Node.js, `ffmpeg.exe` и `ffprobe.exe`. Добавьте папки с ними в `PATH`. Эти программы в архив не входят.
3. Откройте `cibitube.exe` двойным щелчком. Текст песни можно посмотреть кнопкой в развёрнутом плеере.

В Windows доступен **только графический интерфейс**. Окно консоли не открывается. Команды `--lyrics`, `--text`, `--animation`, параметры цвета, `--help` и `--version` исключены из сборки. Примеры для терминала ниже работают в Linux.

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


### Текст песни в терминале (Linux)

![Крупный текст в терминале на тестовом треке](docs/media/terminal-lyrics.png)

Запустите Cibitube и включите трек, затем откройте другой терминал:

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

### Трей и восстановление входа (Linux)

Если рабочее окружение предоставляет системный трей, закрытие окна скрывает
Cibitube в трей и сохраняет воспроизведение. Нажатие на значок возвращает окно;
в меню есть пауза, переключение треков и «Выйти». Если трей недоступен, закрытие
работает обычно.

При запуске проверяется сохранённый аккаунт. Если сохранённой сессии нет или её
нужно обновить, приложение автоматически пробует авторизованную сессию Firefox.
При отсутствии интернета сохранённое имя аккаунта не удаляется. Если вход истёк
и в Firefox, сначала снова войдите в YouTube Music в браузере.
