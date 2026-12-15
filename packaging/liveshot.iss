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

[CustomMessages]
english.DesktopTask=Add a desktop shortcut
russian.DesktopTask=Добавить ярлык на рабочий стол
english.StartupTask=Start Liveshot when I sign in to Windows
russian.StartupTask=Запускать Liveshot при входе в Windows
english.LaunchLiveshot=Launch Liveshot
russian.LaunchLiveshot=Запустить Liveshot
english.PinHelp=How to pin Liveshot to the taskbar
russian.PinHelp=Как закрепить Liveshot на панели задач
english.PinGuide=docs/usage.md#pin-liveshot-to-the-taskbar
russian.PinGuide=docs/usage.ru.md#как-закрепить-liveshot-на-панели-задач
english.StartupBlocked=Windows has disabled Liveshot in Settings → Apps → Startup. Check the setting there.
russian.StartupBlocked=Windows отключила Liveshot в разделе «Параметры → Приложения → Автозагрузка». Проверьте настройку там.
english.StartupOther=Another copy starts at sign-in. To switch, open the installed copy and choose Update under Settings → General → Start at login.
russian.StartupOther=При входе запускается другая копия. Чтобы перенести автозапуск, откройте установленную копию и нажмите «Обновить» в разделе «Настройки → Общие → Автозапуск».
english.StartupFailed=Could not check or change startup. Check Settings → Apps → Startup in Windows.
russian.StartupFailed=Не удалось проверить или изменить автозапуск. Проверьте «Параметры → Приложения → Автозагрузка» в Windows.
english.DesktopFailed=Could not change the desktop shortcut. Check whether a shortcut named Liveshot already exists and whether the desktop folder is writable.
russian.DesktopFailed=Не удалось изменить ярлык на рабочем столе. Проверьте, нет ли там ярлыка с именем Liveshot и доступна ли папка для записи.
english.PinHelpFailed=Search for Liveshot in Start, right-click the result, and choose Pin to taskbar.
russian.PinHelpFailed=Найдите Liveshot в «Пуске», нажмите правой кнопкой и выберите «Закрепить на панели задач».

[Tasks]
Name: "desktopicon"; Description: "{cm:DesktopTask}"; Flags: unchecked
Name: "startatlogin"; Description: "{cm:StartupTask}"; Flags: unchecked

[Files]
Source: "{#PayloadDir}\liveshot.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\*"; Excludes: "liveshot.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#InnoLicense}"; DestDir: "{app}"; DestName: "LICENSE-INNO-SETUP.txt"

[Icons]
Name: "{group}\Liveshot"; Filename: "{app}\liveshot.exe"; WorkingDir: "{app}"

[Run]
Filename: "{app}\liveshot.exe"; Description: "{cm:LaunchLiveshot}"; WorkingDir: "{app}"; Flags: postinstall nowait skipifsilent runasoriginaluser

[UninstallRun]
Filename: "{app}\liveshot.exe"; Parameters: "--remove-installed-autostart"; RunOnceId: "LiveshotStartup"
Filename: "{app}\liveshot.exe"; Parameters: "--installer-remove-desktop"; RunOnceId: "LiveshotDesktop"

[Code]
const
  ShortcutAbsent = 0;
  ShortcutPresent = 10;
  StartupBlocked = 11;
  OtherCopy = 12;
  ShortcutFailed = 13;

var
  OptionsDir: String;
  DesktopBefore, StartupBefore: Integer;
  Updating: Boolean;
  StartupNotice: TNewStaticText;
  PinLink: TNewLinkLabel;

function ShortcutCommand(const Executable, Parameters: String): Integer;
begin
  if not Exec(Executable, Parameters, '', SW_HIDE, ewWaitUntilTerminated, Result) then
    Result := ShortcutFailed;
end;

function StartupMessage(State: Integer): String;
begin
  case State of
    StartupBlocked: Result := CustomMessage('StartupBlocked');
    OtherCopy: Result := CustomMessage('StartupOther');
  else
    Result := CustomMessage('StartupFailed');
  end;
end;

procedure OpenPinGuide(Sender: TObject; const Link: String; LinkType: TSysLinkType);
var
  ResultCode: Integer;
begin
  if not ShellExec('open', 'https://github.com/Vlad1slav1vanov/liveshot/blob/main/' +
    CustomMessage('PinGuide'), '', '', SW_SHOWNORMAL, ewNoWait, ResultCode) then
    MsgBox(CustomMessage('PinHelpFailed'), mbInformation, MB_OK);
end;

procedure InitializeWizard;
begin
  Updating := RegValueExists(HKCU,
    'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#LiveshotAppId}_is1',
    'UninstallString');
  StartupNotice := TNewStaticText.Create(WizardForm);
  StartupNotice.Parent := WizardForm.SelectTasksPage;
  StartupNotice.Left := WizardForm.TasksList.Left;
  StartupNotice.Width := WizardForm.TasksList.Width;
  StartupNotice.AutoSize := False;
  StartupNotice.WordWrap := True;
  StartupNotice.Visible := False;

  PinLink := TNewLinkLabel.Create(WizardForm);
  PinLink.Parent := WizardForm.FinishedPage;
  PinLink.Left := WizardForm.FinishedLabel.Left;
  PinLink.Width := WizardForm.FinishedLabel.Width;
  PinLink.Caption := '<a>' + CustomMessage('PinHelp') + '</a>';
  PinLink.OnLinkClick := @OpenPinGuide;
end;

procedure InitShortcutChoices;
var
  Helper, Target: String;
  Index: Integer;
begin
  if OptionsDir = WizardDirValue then
    Exit;
  OptionsDir := WizardDirValue;
  Helper := ExpandConstant('{tmp}\liveshot.exe');
  Target := AddQuotes(AddBackslash(OptionsDir) + 'liveshot.exe');
  try
    if not FileExists(Helper) then
      ExtractTemporaryFile('liveshot.exe');
    DesktopBefore := ShortcutCommand(Helper, '--installer-probe-desktop ' + Target);
    StartupBefore := ShortcutCommand(Helper, '--installer-probe-startup ' + Target);
  except
    Log(GetExceptionMessage);
    DesktopBefore := ShortcutFailed;
    StartupBefore := ShortcutFailed;
  end;
  for Index := 0 to WizardForm.TasksList.Items.Count - 1 do
  begin
    if WizardForm.TasksList.ItemCaption[Index] = CustomMessage('DesktopTask') then
      WizardForm.TasksList.Checked[Index] := DesktopBefore = ShortcutPresent;
    if WizardForm.TasksList.ItemCaption[Index] = CustomMessage('StartupTask') then
    begin
      WizardForm.TasksList.ItemEnabled[Index] := StartupBefore in [ShortcutAbsent, ShortcutPresent];
      WizardForm.TasksList.Checked[Index] := StartupBefore = ShortcutPresent;
    end;
  end;
  StartupNotice.Visible := not (StartupBefore in [ShortcutAbsent, ShortcutPresent]);
  if StartupNotice.Visible then
  begin
    StartupNotice.Caption := StartupMessage(StartupBefore);
    StartupNotice.Top := WizardForm.SelectTasksPage.ClientHeight - ScaleY(46);
    WizardForm.AdjustLabelHeight(StartupNotice);
    WizardForm.TasksList.Height := StartupNotice.Top - WizardForm.TasksList.Top - ScaleY(8);
  end;
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if WizardSilent then
    Exit;
  if CurPageID = wpSelectTasks then
    InitShortcutChoices;
  if CurPageID = wpFinished then
  begin
    if Updating and (WizardForm.RunList.Items.Count > 0) then
      WizardForm.RunList.Checked[0] := False;
    PinLink.AdjustHeight;
    PinLink.Top := WizardForm.FinishedPage.ClientHeight - PinLink.Height - ScaleY(8);
  end;
end;

procedure ApplyShortcutChoice(const Name, EnableFlag, DisableFlag: String;
  Before: Integer; IsStartup: Boolean);
var
  Enabled: Boolean;
  State: Integer;
  Executable: String;
begin
  Enabled := WizardIsTaskSelected(Name);
  if Enabled = (Before = ShortcutPresent) then
    Exit;
  Executable := ExpandConstant('{app}\liveshot.exe');
  if Enabled then
    State := ShortcutCommand(Executable, EnableFlag)
  else
    State := ShortcutCommand(Executable, DisableFlag);
  if (Enabled and (State = ShortcutPresent)) or
    ((not Enabled) and (State = ShortcutAbsent)) then
    Exit;
  if IsStartup then
    MsgBox(StartupMessage(State), mbInformation, MB_OK)
  else
    MsgBox(CustomMessage('DesktopFailed'), mbInformation, MB_OK);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep <> ssPostInstall) or WizardSilent or (OptionsDir = '') then
    Exit;
  ApplyShortcutChoice('desktopicon', '--installer-add-desktop',
    '--installer-remove-desktop', DesktopBefore, False);
  if StartupBefore in [ShortcutAbsent, ShortcutPresent] then
    ApplyShortcutChoice('startatlogin', '--installer-enable-startup',
      '--installer-disable-startup', StartupBefore, True);
end;
