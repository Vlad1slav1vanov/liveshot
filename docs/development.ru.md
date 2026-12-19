# Разработка Liveshot

[English](development.md) · [README](../README.ru.md)

## Установите инструменты

### Windows

В PowerShell установите Git, Rust и Python. Python нужен для проверки документации и упаковки. Если `winget` недоступен, используйте официальные установщики [Git](https://git-scm.com/install/windows), [Rust](https://rustup.rs/) и [Python](https://www.python.org/downloads/windows/).

```powershell
winget install --id Git.Git --exact
winget install --id Rustlang.Rustup --exact
winget install --id Python.Python.3.12 --exact
```

Установите [Microsoft C++ Build Tools](https://learn.microsoft.com/en-us/windows/cpp/overview/acquire-msvc) с нагрузкой **Разработка классических приложений на C++** и Windows SDK. Для Windows ARM64 выберите компоненты MSVC ARM64 и нативный Rust для ARM64. Для EXE-установщика Windows x64 установите [Inno Setup 6.7.4](https://github.com/jrsoftware/issrc/releases/tag/is-6_7_4). Добавьте папку с `ISCC.exe` в PATH или задайте в PowerShell переменную `$env:ISCC` с полным путём к этому файлу.

После установки откройте новое окно PowerShell. Если MSVC не найден, используйте **Developer PowerShell for Visual Studio**.

### Debian 12 или Ubuntu

В терминале Linux выполните команды ниже. Установите Rust через [rustup](https://rustup.rs/). В WSL команды выполняются в оболочке дистрибутива.

```sh
sudo apt update
sudo apt install build-essential ca-certificates curl git pkg-config python3 binutils fontconfig fonts-dejavu-core libxkbcommon-dev libx11-dev libwayland-dev
curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs | sh
. "$HOME/.cargo/env"
```

Для запуска интерфейса нужны графический сеанс X11 или Wayland и D-Bus. В минимальной системе с X11 перед запуском Liveshot выполните `sudo apt install libx11-xcb1 libxcursor1 libxi6 libxkbcommon-x11-0`. В Wayland установите `xdg-desktop-portal` с реализацией для своего рабочего окружения. Для захвата через ScreenCast могут требоваться PipeWire и плагины GStreamer. [Возможности и пакеты Linux](usage.ru.md#снимки-в-linux)

### macOS

В Terminal выполните `xcode-select --install`, установите [Rust](https://rustup.rs/) и [Python 3.11 или новее](https://www.python.org/downloads/macos/). Перед упаковкой убедитесь, что `python3 --version` показывает версию не ниже 3.11. Для проверки захвата разрешите запись экрана и микрофона в системных настройках. [Первый запуск на macOS](usage.ru.md#первый-запуск-на-macos)

## Клонируйте и запустите

Выполните из папки, где хотите разместить исходники. Версия Rust соответствует той, с которой запускается CI.

```sh
git --version
git clone https://github.com/Vlad1slav1vanov/liveshot.git
cd liveshot
rustup toolchain install 1.100.0 --profile minimal --component rustfmt,clippy,rust-docs
rustup override set 1.100.0
rustc -vV
cargo --version
cargo run --locked -- settings
```

На Windows проверьте Python командой `python --version` или `py -3 --version`. На Linux и macOS используйте `python3 --version`. Liveshot откроет окно настроек. Меню приложения доступно через значок на панели уведомлений Windows, в строке меню macOS или в трее Linux, если окружение поддерживает StatusNotifier. Если уже запущена другая копия Liveshot, сначала завершите её через меню. Для проверки области на X11 используйте Ctrl+Alt+A, а в Wayland выберите «Снять область» и подтвердите запрос портала.

## Проверки и локальная сборка

В корне репозитория выполните:

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 -m unittest discover -s scripts
cargo build --release --locked
```

В PowerShell замените `python3` на `python` или `py -3`. Последняя команда создаёт `target/release/liveshot.exe` в Windows или `target/release/liveshot` в Linux и macOS.

| Цель | Команда из корня репозитория | Файлы |
|---|---|---|
| Windows x64, PowerShell | `powershell -NoProfile -File .\scripts\build-windows.ps1` | Portable ZIP и EXE-установщик |
| Windows 11 ARM64, PowerShell | `powershell -NoProfile -File .\scripts\build-windows.ps1` | Нативный ZIP с EXE |
| Linux x64 или ARM64, Bash | `./scripts/build-linux.sh` | tar.gz |
| macOS Intel или Apple Silicon, Terminal | `./scripts/build-macos.sh` | Portable ZIP и DMG с одним и тем же `Liveshot.app` |

Каждая команда собирает цель из строки `host` в выводе `rustc -vV` и выводит пути к файлам в `dist/native-*/packages/`. Для проверки совместимости Linux-пакета используйте Debian 12.

На Mac скрипт подписывает приложение локально (ad hoc) и создаёт образ диска штатной утилитой `hdiutil`. Оба пакета можно собрать и распространять без аккаунта разработчика Apple. При первом запуске возможно предупреждение Gatekeeper. См. [проверку пакетов](releasing.md#verify-the-native-release-package) и [режимы выпуска](releasing.md#choose-the-macos-release-mode).

Из WSL Windows-команду можно запустить через `powershell.exe`. Откройте Windows-копию репозитория в PowerShell и выполните команду из таблицы. Для Linux-сборки из WSL держите рабочую копию в файловой системе Linux. [Совместная работа Windows и WSL](https://learn.microsoft.com/en-us/windows/dev-environment/wsl-interop)

## Соберите все платформы из WSL

Установите [GitHub CLI](https://cli.github.com/) в WSL и выполните `gh auth login`. Нужны права на запуск **Check Liveshot** в указанном репозитории. Можно использовать свой форк с включённым GitHub Actions. Укажите ветку, уже отправленную на GitHub.

```sh
./scripts/build-all.sh Vlad1slav1vanov/liveshot main
```

Скрипт покажет SHA выбранного коммита на GitHub и ссылку на прогон. После успешной проверки в `dist/release-preview/<ID>/assets/` появятся девять пакетов (шесть портативных архивов, один EXE-установщик Windows и два DMG для Mac) и `SHA256SUMS.txt`. Если ветка ещё выпускает PKG, отсутствует DMG или не совпала контрольная сумма, скрипт сообщит об ошибке и сохранит предыдущие загрузки. Проверка не создаёт тегов и релизов. [Подготовка публичного релиза](releasing.md#prepare-a-draft)
