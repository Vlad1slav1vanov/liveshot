# Spec Delta

## MODIFIED Requirements

### Requirement: Однозначный выбор пакета

Каждый новый выпуск Liveshot MUST предоставлять базовый комплект из восьми пакетов. Начиная с первого выпуска с поддержкой Windows ARM64 комплект MUST также включать нативный ARM64 ZIP, всего шесть портативных пакетов и три установщика. Имя каждого пакета MUST указывать версию, ОС и фактическую архитектуру приложения. Для Windows x64 и macOS имя MUST дополнительно указывать тип поставки `portable` или `installer`.

#### Scenario: Полный набор версии 0.1.0

- **WHEN** сопровождающий проверяет опубликованный комплект пакетов версии 0.1.0
- **THEN** в нём есть по одному файлу `liveshot-0.1.0-windows-x64.zip`, `liveshot-0.1.0-macos-arm64.zip`, `liveshot-0.1.0-macos-x64.zip`, `liveshot-0.1.0-linux-x64.tar.gz` и `liveshot-0.1.0-linux-arm64.tar.gz`

#### Scenario: Полный набор версии V

- **WHEN** сопровождающий получает комплект пакетов версии V без поддержки Windows ARM64
- **THEN** комплект состоит ровно из этих восьми файлов
  - `liveshot-V-windows-x64-portable.zip`
  - `liveshot-V-windows-x64-installer.exe`
  - `liveshot-V-macos-arm64-portable.zip`
  - `liveshot-V-macos-arm64-installer.pkg`
  - `liveshot-V-macos-x64-portable.zip`
  - `liveshot-V-macos-x64-installer.pkg`
  - `liveshot-V-linux-x64.tar.gz`
  - `liveshot-V-linux-arm64.tar.gz`
- **AND** для следующей версии меняется только номер версии в этих именах

#### Scenario: Комплект с поддержкой Windows ARM64

- **WHEN** сопровождающий проверяет комплект пакетов версии V с поддержкой Windows ARM64
- **THEN** в нём есть `liveshot-V-windows-arm64.zip`, `liveshot-V-windows-x64-portable.zip`, `liveshot-V-macos-arm64-portable.zip`, `liveshot-V-macos-x64-portable.zip`, `liveshot-V-linux-x64.tar.gz` и `liveshot-V-linux-arm64.tar.gz`
- **AND** в нём есть `liveshot-V-windows-x64-installer.exe`, `liveshot-V-macos-arm64-installer.pkg` и `liveshot-V-macos-x64-installer.pkg`
- **AND** для следующей версии в этих именах меняется только номер версии

#### Scenario: Неверная архитектура

- **WHEN** в Portable или Installer с именем для Intel Mac находится исполняемый файл только для ARM64
- **THEN** проверка отклоняет этот пакет с указанием ожидаемой и фактической архитектуры

#### Scenario: EXE x64 внутри архива Windows ARM64

- **WHEN** в архиве `liveshot-V-windows-arm64.zip` находится `liveshot.exe` для Windows x64
- **THEN** проверка отклоняет архив до запуска EXE и указывает ожидаемую Windows ARM64 и фактическую Windows x64

### Requirement: Запуск из архива

На заявленной системе с указанными системными зависимостями распакованная программа MUST запускаться без установки Rust, Python и среды разработки. Пакет MUST сохранять необходимые ресурсы своей ОС.

#### Scenario: Windows x64

- **WHEN** пользователь распаковывает ZIP для Windows x64
- **THEN** в корне находится `liveshot.exe` со встроенными значками, который успешно завершает команду `--help` и при обычном запуске открывает приложение с доступом из трея

#### Scenario: Windows ARM64

- **WHEN** пользователь распаковывает ARM64 ZIP на Windows 11 ARM64
- **THEN** в корне находится нативный `liveshot.exe` для Windows ARM64 со встроенными значками, который успешно завершает команду `--help` и при обычном запуске открывает приложение с доступом из трея

#### Scenario: Apple Silicon и Intel

- **WHEN** пользователь распаковывает соответствующий ZIP на Mac с macOS 14 или новее
- **THEN** в корне находится `Liveshot.app` с версией выпуска, значком, описаниями разрешений на захват экрана и микрофон и проверяемой подписью
- **AND** после разрешённого системой запуска приложение доступно в строке меню

#### Scenario: Linux x64 и ARM64

- **WHEN** пользователь распаковывает tar.gz для своей архитектуры в выбранный каталог
- **THEN** `bin/liveshot` сохраняет право на исполнение и запускается по этому пути
- **AND** пакет содержит файл запуска в `share/applications` и соответствующий ему значок в `share/icons`
