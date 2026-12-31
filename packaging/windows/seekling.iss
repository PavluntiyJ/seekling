; The installer for Windows, for Inno Setup 7.1. scripts\setup.ps1 compiles it.
;
; It installs for one user and never asks for administrator rights. It downloads nothing. It takes over a copy that install.ps1 made in the
; same folder, keeps settings and indexes when it updates, and asks before it deletes them on the way out.
;
; scripts\setup-test.ps1 compiles it with other names and folders, so that a test never touches a Seekling that somebody uses.

#if Ver < EncodeVer(7, 1, 0)
  #error Inno Setup 7.1 or newer is needed. CONTRIBUTING.md says how to install it.
#endif
#ifndef AppVersion
  #error Run scripts\setup.ps1, which gives the version and the folders.
#endif
#ifndef Name
  #define Name "Seekling"
  #define Id "4B0E3C52-6D2B-4C39-9E0B-2C6E5F1D7A84"
  #define Programs "{autoprograms}"
  #define Desktop "{autodesktop}"
  #define Data "{localappdata}\Seekling"
  #define RunKey "Software\Microsoft\Windows\CurrentVersion\Run"
#endif

[Setup]
AppId={{{#Id}}
AppName={#Name}
AppVersion={#AppVersion}
AppVerName={#Name} {#AppVersion}
AppPublisher=PavluntiyJ
AppPublisherURL=https://github.com/PavluntiyJ/seekling
AppSupportURL=https://github.com/PavluntiyJ/seekling/issues
AppUpdatesURL=https://github.com/PavluntiyJ/seekling/releases
VersionInfoVersion={#AppVersion}
SetupArchitecture=x64
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
; Windows 11.
MinVersion=10.0.22000
PrivilegesRequired=lowest
; The same folder as that of install.ps1.
DefaultDirName={localappdata}\Programs\{#Name}
DisableDirPage=no
DisableProgramGroupPage=yes
LanguageDetectionMethod=uilanguage
ShowLanguageDialog=no
OutputDir={#OutputTo}
OutputBaseFilename={#OutputName}
SetupIconFile=..\..\res\app.ico
UninstallDisplayName={#Name}
UninstallDisplayIcon={app}\Seekling.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern dynamic
; A running Seekling is asked to quit, also in the notification area, and saves everything. It is never stopped by force.
CloseApplications=yes
RestartApplications=no

[Languages]
; The first one is for every language that isn't here.
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"

[CustomMessages]
english.Running=Seekling is running. Quit it in its gear menu, then choose Retry.
english.RemoveData=Also delete Seekling's settings, saved searches and indexes?%n%nYour own files are not touched. Choose No to keep them for the next time.
russian.Running=Seekling запущен. Закройте его через меню с шестерёнкой (Quit) и нажмите «Повторить».
russian.RemoveData=Удалить также настройки, сохранённые запросы и индексы Seekling?%n%nВаших собственных файлов это не касается. Выберите «Нет», чтобы оставить их на будущее.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[InstallDelete]
; What install.ps1 and older versions put there. uninstall.ps1 would leave the entry in Windows' list of apps behind.
Type: files; Name: "{app}\uninstall.ps1"; Check: IsUpdate
Type: files; Name: "{app}\BLOOD-LICENSE.txt"; Check: IsUpdate
Type: files; Name: "{app}\UNICODE-LICENSE.txt"; Check: IsUpdate

[Files]
Source: "{#Stage}\Seekling.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\sf.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\QUERY.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\CHANGELOG.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\THIRD-PARTY-NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion

[UninstallDelete]
; install.ps1 of a ZIP, run over this copy, brings it back.
Type: files; Name: "{app}\uninstall.ps1"

[Icons]
Name: "{#Programs}\{#Name}"; Filename: "{app}\Seekling.exe"
Name: "{#Desktop}\{#Name}"; Filename: "{app}\Seekling.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Seekling.exe"; Description: "{cm:LaunchProgram,{#Name}}"; Flags: postinstall nowait skipifsilent

[Code]
{ Whether Seekling is in the folder already. }
function IsUpdate: Boolean;
begin
  Result := FileExists(ExpandConstant('{app}\Seekling.exe'));
end;

{ Windows lets nobody write to a program that runs. }
function IsRunning: Boolean;
var
  Exe: String;
  F: TFileStream;
begin
  Result := False;
  Exe := ExpandConstant('{app}\Seekling.exe');
  if not FileExists(Exe) then
    Exit;
  try
    F := TFileStream.Create(Exe, fmOpenReadWrite or fmShareDenyNone);
    F.Free;
  except
    Result := True;
  end;
end;

{ Setup asks a running Seekling to quit, the uninstaller can't. }
function InitializeUninstall: Boolean;
begin
  Result := True;
  while Result and IsRunning do
    Result := SuppressibleMsgBox(CustomMessage('Running'), mbError, MB_RETRYCANCEL, IDCANCEL) = IDRETRY;
end;

{ Starting with Windows, if it is this copy that does. }
procedure RemoveStart;
var
  Names: TArrayOfString;
  Line, Ours: String;
  I: Integer;
begin
  Ours := Lowercase(ExpandConstant('"{app}\Seekling.exe" '));
  if RegGetValueNames(HKCU, '{#RunKey}', Names) then
    for I := 0 to GetArrayLength(Names) - 1 do
      if (Pos('Seekling', Names[I]) = 1) and RegQueryStringValue(HKCU, '{#RunKey}', Names[I], Line)
          and (Pos(Ours, Lowercase(Line)) = 1) then
        RegDeleteValue(HKCU, '{#RunKey}', Names[I]);
end;

{ The folder with settings and indexes: beside a portable copy, or the usual one. }
function DataFolder: String;
begin
  if FileExists(ExpandConstant('{app}\portable.txt')) then
    Result := ExpandConstant('{app}\data')
  else
    Result := ExpandConstant('{#Data}');
end;

function IsEmpty(const Path: String): Boolean;
var
  Size: Int64;
begin
  Result := FileSize64(Path, Size) and (Size = 0);
end;

{ Whether Tail is a number and the end of a name that is being written: ".123.tmp" }
function IsHalfWritten(const Tail: String): Boolean;
var
  I: Integer;
begin
  Result := (Length(Tail) > 5) and (Tail[1] = '.') and (Copy(Tail, Length(Tail) - 3, 4) = '.tmp');
  for I := 2 to Length(Tail) - 4 do
    if (Tail[I] < '0') or (Tail[I] > '9') then
      Result := False;
end;

{ Whether Seekling wrote a file of this name into its data folder. uninstall.ps1 goes by the same names. }
function IsOurs(Name: String): Boolean;
var
  At: Integer;
begin
  Name := Lowercase(Name);
  At := Pos('.sfidx', Name);
  Result := (Name = 'settings.ini') or (Name = 'runs.txt')
    or ((Pos('settings.ini', Name) = 1) and IsHalfWritten(Copy(Name, 13, 255)))
    or ((Pos('runs.txt', Name) = 1) and IsHalfWritten(Copy(Name, 9, 255)))
    or ((At > 1) and ((At + 5 = Length(Name)) or IsHalfWritten(Copy(Name, At + 6, 255))))
    { Up to 0.2.1. }
    or ((Name[1] = '.') and ((Pos('.sfidx.blood-tmp-', Name) > 1) or (Pos('.settings.ini.blood-tmp-', Name) = 1)
      or (Pos('.runs.txt.blood-tmp-', Name) = 1)));
end;

{ Takes only files of its own from the folder, and the folder if nothing is left in it. }
procedure RemoveData(const Folder: String);
var
  Found: TFindRec;
  Ours: TStringList;
  I: Integer;
begin
  Ours := TStringList.Create;
  try
    if FindFirst(Folder + '\*', Found) then
      try
        repeat
          if (Found.Attributes and FILE_ATTRIBUTE_DIRECTORY = 0) and IsOurs(Found.Name) then
            Ours.Add(Folder + '\' + Found.Name);
        until not FindNext(Found);
      finally
        FindClose(Found);
      end;
    for I := 0 to Ours.Count - 1 do
      DeleteFile(Ours[I]);
  finally
    Ours.Free;
  end;
  RemoveDir(Folder);
end;

{ A silent uninstall keeps the data, unless it is given /REMOVEDATA. }
function MayRemoveData: Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/REMOVEDATA') = 0 then
      Result := True;
  if not Result and not UninstallSilent and DirExists(DataFolder) then
    Result := MsgBox(CustomMessage('RemoveData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    RemoveStart;
  if (CurUninstallStep = usPostUninstall) and MayRemoveData then
  begin
    RemoveData(DataFolder);
    { It only says where the data was. One with something in it is not Seekling's. }
    if FileExists(ExpandConstant('{app}\portable.txt')) and IsEmpty(ExpandConstant('{app}\portable.txt')) then
      DeleteFile(ExpandConstant('{app}\portable.txt'));
    RemoveDir(ExpandConstant('{app}'));
  end;
end;
