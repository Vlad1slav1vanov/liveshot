# Liveshot

## 0.2.1

### English

- Replaced the unsigned macOS PKG that could fail the installer trust check with a DMG for Apple silicon and Intel. Open the DMG, drag Liveshot into Applications, eject the disk image and launch Liveshot from Applications. The portable ZIP is still available.
- The app uses a local ad hoc signature. macOS may still ask you to approve Liveshot on first launch.

Automated checks cover package contents, architecture and command-line startup on macOS, Windows and Linux. Manual testing on clean Apple silicon and Intel Macs and Windows PCs is pending, including first launch through the desktop, upgrades, screen capture and audio recording.

### Русский

- Заменили неподписанный PKG, который мог не пройти проверку доверия при установке на Mac, на DMG для Apple Silicon и Intel. Откройте образ, перетащите Liveshot в «Программы», извлеките образ и запустите Liveshot из «Программ». Портативный ZIP по-прежнему доступен.
- У приложения локальная подпись ad hoc. При первом запуске macOS может попросить отдельно разрешить открытие Liveshot.

Автоматические проверки охватывают содержимое пакетов, архитектуру и запуск из командной строки на macOS, Windows и Linux. Ручное тестирование на чистых Mac с Apple Silicon и Intel и на ПК с Windows ещё не проводилось. Предстоит проверить первый запуск через графический интерфейс, обновление, захват экрана и запись звука.

## 0.2.0

### English

- Added a Windows x64 setup wizard with optional desktop shortcut, sign-in startup and launch after setup. Added a native Windows 11 ARM64 portable ZIP and macOS installers for Apple Silicon and Intel.
- Improved MP4 audio on Windows and macOS. Liveshot handles capture timing fluctuations and video stalls, adds optional microphone cleanup, and lets you set microphone and system audio levels independently for the next recording.
- Added a configurable shortcut for recording a screen region in MP4 and a cursor highlight switch on the floating recording panel. Hold Shift with the pen to draw a straight line. The first manual PNG save now opens in the configured folder when it is available.
- Added platform-specific build commands, a command to collect the full preview bundle from WSL, and developer guides in English and Russian.

For this preview, the macOS ZIP contains an app with an ad hoc signature and the PKG ships unsigned. Both macOS packages ship without Apple notarization. macOS may warn or block installation or launch.

Automated checks cover package architecture and startup on Windows x64 and ARM64, macOS Apple Silicon and Intel, and Linux x64 and ARM64. Synthetic MP4 tests cover audio continuity and sync. Listening checks and comparison with live macOS recordings are still pending.

### Русский

- Добавили установщик Windows x64 с опциями ярлыка на рабочем столе, автозапуска при входе и запуска после установки. Для Windows 11 ARM64 появился нативный портативный ZIP, для macOS — установщики Apple Silicon и Intel.
- Улучшили звук в MP4 на Windows и macOS. Liveshot учитывает колебания меток захвата и задержки видеокодирования. Для следующей записи можно включить очистку микрофона и отдельно настроить громкость микрофона и системного звука.
- Добавили настраиваемое сочетание для записи области в MP4 и переключатель подсветки курсора на плавающей панели записи. Удерживайте Shift при рисовании пером, чтобы провести прямой отрезок. При первом ручном сохранении PNG диалог открывается в папке из настроек, если она доступна.
- Добавили команды сборки для каждой ОС, получение полного проверочного комплекта из WSL и руководства разработчика на русском и английском.

В этой предварительной версии приложение macOS в ZIP подписано локальной подписью ad hoc, а PKG поставляется без подписи издателя. Оба пакета macOS выпущены без нотарификации Apple. Система может предупредить или заблокировать установку либо запуск.

Автоматические проверки охватывают архитектуру пакетов и запуск на Windows x64 и ARM64, macOS Apple Silicon и Intel и Linux x64 и ARM64. Синтетические тесты MP4 проверяют непрерывность и синхронизацию звука. Прослушивание и сравнение с живыми записями на macOS остаются открытыми.

## 0.1.0

### English

First preview. Capture and annotate PNG screenshots on Windows, macOS and Linux. Record GIFs and MP4 video with optional cursor effects on Windows and macOS. MP4 supports microphone and system sound. The HEX picker is available on Windows. The app interface is in Russian.

Choose the archive under **Assets** for Windows x64, macOS 14+ (ARM64 for Apple Silicon, x64 for Intel) or Linux (x64 or ARM64, Debian 12 build baseline). The Windows EXE is unsigned. Mac apps have a local signature without Apple notarization. The OS may warn or block startup. See the [English guide](https://github.com/Vlad1slav1vanov/liveshot/blob/v0.1.0/docs/usage.md) for permissions and Linux desktop dependencies.

Compare the SHA-256 of your download with its entry in `SHA256SUMS.txt`. Use `Get-FileHash` in PowerShell, `shasum -a 256` on Mac or `sha256sum` on Linux. Package checks cover startup. Live screen and audio capture, multiple displays and long recordings still need device testing.

### Русский

Первая предварительная версия. Снимайте экран и размечайте PNG на Windows, macOS и Linux. На Windows и macOS можно записывать GIF и MP4 с эффектами курсора. Для MP4 доступны микрофон и системный звук. На Windows есть пипетка HEX. Интерфейс на русском языке.

В **Assets** выберите архив для Windows x64, macOS 14+ (ARM64 для Apple Silicon, x64 для Intel) или Linux (x64 или ARM64, сборка на Debian 12). У EXE нет подписи издателя. На Mac используется локальная подпись без нотарификации Apple. ОС может предупредить или заблокировать запуск. Разрешения и зависимости Linux описаны в [руководстве](https://github.com/Vlad1slav1vanov/liveshot/blob/v0.1.0/docs/usage.ru.md).

Сверьте SHA-256 архива с его строкой в `SHA256SUMS.txt`. Подойдут `Get-FileHash` в PowerShell, `shasum -a 256` на Mac и `sha256sum` на Linux. Проверка пакета охватывает запуск. Захват экрана со звуком, несколько мониторов и длительные записи требуют проверки на реальных устройствах.
