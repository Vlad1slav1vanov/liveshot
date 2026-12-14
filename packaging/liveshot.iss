[Setup]
AppId={#LiveshotAppId}
AppName=Liveshot
AppVersion={#LiveshotVersion}
AppPublisher=Liveshot contributors
AppPublisherURL=https://github.com/Vlad1slav1vanov/liveshot
DefaultDirName={localappdata}\Programs\Liveshot
DefaultGroupName=Liveshot
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
SetupIconFile=..\assets\icons\liveshot.ico
UninstallDisplayIcon={app}\liveshot.exe
UninstallDisplayName=Liveshot
CloseApplications=yes
CloseApplicationsFilter=liveshot.exe
RestartApplications=no
WizardStyle=modern

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"

[Files]
Source: "{#PayloadDir}\*"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#InnoLicense}"; DestDir: "{app}"; DestName: "LICENSE-INNO-SETUP.txt"

[Icons]
Name: "{group}\Liveshot"; Filename: "{app}\liveshot.exe"; WorkingDir: "{app}"

[UninstallRun]
Filename: "{app}\liveshot.exe"; Parameters: "--remove-installed-autostart"; RunOnceId: "LiveshotStartup"
