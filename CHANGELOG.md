# Liveshot

## 0.1.0

### English

First preview. Capture and annotate PNG screenshots on Windows, macOS and Linux. Record GIFs and MP4 video with optional cursor effects on Windows and macOS. MP4 supports microphone and system sound. The HEX picker is available on Windows. The app interface is in Russian.

Choose the archive under **Assets** for Windows x64, macOS 14+ (ARM64 for Apple Silicon, x64 for Intel) or Linux (x64 or ARM64, Debian 12 build baseline). The Windows EXE is unsigned. Mac apps have a local signature without Apple notarization. The OS may warn or block startup. See the [English guide](https://github.com/Vlad1slav1vanov/liveshot/blob/v0.1.0/docs/usage.md) for permissions and Linux desktop dependencies.

Compare the SHA-256 of your download with its entry in `SHA256SUMS.txt`. Use `Get-FileHash` in PowerShell, `shasum -a 256` on Mac or `sha256sum` on Linux. Package checks cover startup. Live screen and audio capture, multiple displays and long recordings still need device testing.

### Русский

Первая предварительная версия. Снимайте экран и размечайте PNG на Windows, macOS и Linux. На Windows и macOS можно записывать GIF и MP4 с эффектами курсора. Для MP4 доступны микрофон и системный звук. На Windows есть пипетка HEX. Интерфейс на русском языке.

В **Assets** выберите архив для Windows x64, macOS 14+ (ARM64 для Apple Silicon, x64 для Intel) или Linux (x64 или ARM64, сборка на Debian 12). У EXE нет подписи издателя. На Mac используется локальная подпись без нотарификации Apple. ОС может предупредить или заблокировать запуск. Разрешения и зависимости Linux описаны в [руководстве](https://github.com/Vlad1slav1vanov/liveshot/blob/v0.1.0/docs/usage.ru.md).

Сверьте SHA-256 архива с его строкой в `SHA256SUMS.txt`. Подойдут `Get-FileHash` в PowerShell, `shasum -a 256` на Mac и `sha256sum` на Linux. Проверка пакета охватывает запуск. Захват экрана со звуком, несколько мониторов и длительные записи требуют проверки на реальных устройствах.
