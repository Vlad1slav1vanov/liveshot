Liveshot  •  macOS 14+  •  Русский / English
https://github.com/Vlad1slav1vanov/liveshot/releases

Установка и обновление

1. В меню Apple → «Об этом Mac» проверьте процессор. Для чипа Apple
   нужен arm64, для Intel — x64. Для загрузки с GitHub сверьте SHA-256
   образа с SHA256SUMS.txt из того же выпуска и проверьте статус подписи.
2. Закройте Liveshot через меню приложения. Перетащите Liveshot.app
   в «Программы» (Applications). При обновлении выберите «Заменить».
   Настройки, снимки и записи сохранятся.
3. Извлеките образ и откройте Liveshot из «Программ».

Сборки ad hoc подписаны локально, без Developer ID и нотарификации Apple.
Если macOS не может проверить разработчика, а вы доверяете источнику
и проверили файл, после попытки запуска откройте «Системные настройки»
→ «Конфиденциальность и безопасность». Нажмите «Все равно открыть»
рядом с Liveshot и подтвердите запуск.

Если сумма не совпала, macOS сообщает о повреждении или угрозе либо
запуск запрещён администратором, остановитесь.

Значок Liveshot появится в строке меню. Отдельно разрешите запись экрана
и системного звука, а для записи голоса — доступ к микрофону.

Install or update

1. Check Apple menu → About This Mac. Use arm64 for Apple silicon or
   x64 for Intel. For a GitHub download, compare the image's SHA-256 with
   SHA256SUMS.txt in the same release and check its signing status.
2. Quit Liveshot from its menu. Drag Liveshot.app to Applications.
   When updating, choose Replace. Your settings and captures are kept.
3. Eject the disk image and open Liveshot from Applications.

Ad hoc builds are signed locally without Developer ID or Apple notarization.
If macOS cannot verify the developer, proceed only if you trust the source
and verified the download. After trying to open the app, go to System
Settings → Privacy & Security. Click Open Anyway next to Liveshot and
confirm that you want to open it.

Stop if the checksum differs, macOS reports damage or malware, or your
administrator blocks the app.

Look for Liveshot in the menu bar. Allow screen and system audio recording
separately. Allow microphone access if you want to record your voice.
