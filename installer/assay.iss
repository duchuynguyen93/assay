#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

; Vietnamese.isl is unofficial: not bundled with Inno Setup. Use it only if it is installed.
#define HaveVietnamese FileExists(CompilerPath + "Languages\Vietnamese.isl")

[Setup]
; Fixed AppId: a later install overwrites the earlier one. Never change this GUID.
AppId={{C4910F07-01B1-43AA-BE75-107F40E41F1A}
AppName=Assay
AppVersion={#AppVersion}
AppPublisher=duchuynguyen93
DefaultDirName={autopf}\Assay
DefaultGroupName=Assay
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\assay.exe
SetupIconFile=..\crates\app\assets\icon\assay.ico
OutputDir=..\dist
OutputBaseFilename=Assay-{#AppVersion}-setup
LicenseFile=..\LICENSE
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
; An ordinary window app: Restart Manager may close it when files are in use. The silent update
; first waits for the "running" mutex (see [Code]); the [Run] entry below starts the app again.
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
#if HaveVietnamese
Name: "vietnamese"; MessagesFile: "compiler:Languages\Vietnamese.isl"
#endif

[CustomMessages]
english.ShellMenu=Add "Check with Assay" to the right-click menu of folders and audio files
english.StillRunning=Assay is still running. Close all Assay windows, then click Retry.
#if HaveVietnamese
vietnamese.ShellMenu=Thêm "Check with Assay" vào menu chuột phải của thư mục và file nhạc
vietnamese.StillRunning=Assay vẫn đang chạy. Hãy đóng mọi cửa sổ Assay rồi bấm Thử lại.
#endif

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "shellmenu"; Description: "{cm:ShellMenu}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\target\release\assay.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\THIRD-PARTY.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Assay"; Filename: "{app}\assay.exe"
Name: "{autodesktop}\Assay"; Filename: "{app}\assay.exe"; Tasks: desktopicon

[Registry]
; Right-click entry, per user (HKCU\Software\Classes), removed again at uninstall.
Root: HKCU; Subkey: "Software\Classes\Directory\shell\AssayCheck"; ValueType: string; ValueName: ""; ValueData: "Check with Assay"; Flags: uninsdeletekey; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\Directory\shell\AssayCheck"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\assay.exe,0"; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\Directory\shell\AssayCheck\command"; ValueType: string; ValueName: ""; ValueData: """{app}\assay.exe"" ""%1"""; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.flac"; Flags: uninsdeletekeyifempty; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.flac\shell"; Flags: uninsdeletekeyifempty; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.flac\shell\AssayCheck"; ValueType: string; ValueName: ""; ValueData: "Check with Assay"; Flags: uninsdeletekey; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.flac\shell\AssayCheck"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\assay.exe,0"; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.flac\shell\AssayCheck\command"; ValueType: string; ValueName: ""; ValueData: """{app}\assay.exe"" ""%1"""; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.wav"; Flags: uninsdeletekeyifempty; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.wav\shell"; Flags: uninsdeletekeyifempty; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.wav\shell\AssayCheck"; ValueType: string; ValueName: ""; ValueData: "Check with Assay"; Flags: uninsdeletekey; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.wav\shell\AssayCheck"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\assay.exe,0"; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.wav\shell\AssayCheck\command"; ValueType: string; ValueName: ""; ValueData: """{app}\assay.exe"" ""%1"""; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.aiff"; Flags: uninsdeletekeyifempty; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.aiff\shell"; Flags: uninsdeletekeyifempty; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.aiff\shell\AssayCheck"; ValueType: string; ValueName: ""; ValueData: "Check with Assay"; Flags: uninsdeletekey; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.aiff\shell\AssayCheck"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\assay.exe,0"; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.aiff\shell\AssayCheck\command"; ValueType: string; ValueName: ""; ValueData: """{app}\assay.exe"" ""%1"""; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.aif"; Flags: uninsdeletekeyifempty; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.aif\shell"; Flags: uninsdeletekeyifempty; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.aif\shell\AssayCheck"; ValueType: string; ValueName: ""; ValueData: "Check with Assay"; Flags: uninsdeletekey; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.aif\shell\AssayCheck"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\assay.exe,0"; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.aif\shell\AssayCheck\command"; ValueType: string; ValueName: ""; ValueData: """{app}\assay.exe"" ""%1"""; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.m4a"; Flags: uninsdeletekeyifempty; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.m4a\shell"; Flags: uninsdeletekeyifempty; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.m4a\shell\AssayCheck"; ValueType: string; ValueName: ""; ValueData: "Check with Assay"; Flags: uninsdeletekey; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.m4a\shell\AssayCheck"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\assay.exe,0"; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.m4a\shell\AssayCheck\command"; ValueType: string; ValueName: ""; ValueData: """{app}\assay.exe"" ""%1"""; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.alac"; Flags: uninsdeletekeyifempty; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.alac\shell"; Flags: uninsdeletekeyifempty; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.alac\shell\AssayCheck"; ValueType: string; ValueName: ""; ValueData: "Check with Assay"; Flags: uninsdeletekey; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.alac\shell\AssayCheck"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\assay.exe,0"; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.alac\shell\AssayCheck\command"; ValueType: string; ValueName: ""; ValueData: """{app}\assay.exe"" ""%1"""; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.ape"; Flags: uninsdeletekeyifempty; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.ape\shell"; Flags: uninsdeletekeyifempty; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.ape\shell\AssayCheck"; ValueType: string; ValueName: ""; ValueData: "Check with Assay"; Flags: uninsdeletekey; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.ape\shell\AssayCheck"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\assay.exe,0"; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.ape\shell\AssayCheck\command"; ValueType: string; ValueName: ""; ValueData: """{app}\assay.exe"" ""%1"""; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.wv"; Flags: uninsdeletekeyifempty; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.wv\shell"; Flags: uninsdeletekeyifempty; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.wv\shell\AssayCheck"; ValueType: string; ValueName: ""; ValueData: "Check with Assay"; Flags: uninsdeletekey; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.wv\shell\AssayCheck"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\assay.exe,0"; Tasks: shellmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.wv\shell\AssayCheck\command"; ValueType: string; ValueName: ""; ValueData: """{app}\assay.exe"" ""%1"""; Tasks: shellmenu

[Run]
Filename: "{app}\assay.exe"; Description: "{cm:LaunchProgram,Assay}"; Flags: nowait postinstall skipifsilent
; Silent update (started by Assay): open the app again when done. Interactive installs use the entry above.
Filename: "{app}\assay.exe"; Flags: nowait skipifnotsilent

[Code]
const
  { Must equal the mutex name in crates/platform/src/instance/windows.rs. }
  MutexName = 'Local\Assay.Running';
  WaitMs = 20000;

function AssayRunning(): Boolean;
begin
  Result := CheckForMutexes(MutexName);
end;

{ Silent update from Assay: the app was just told to quit; wait up to 20 s for it to release the mutex.
  After that Restart Manager (CloseApplications) deals with what is left. Interactive install: ask
  the user to close Assay, and let them cancel. }
function WaitForAssay(Silent: Boolean): Boolean;
var
  Waited: Integer;
begin
  Result := True;
  if Silent then
  begin
    Waited := 0;
    while AssayRunning() and (Waited < WaitMs) do
    begin
      Sleep(200);
      Waited := Waited + 200;
    end;
  end
  else
  begin
    while AssayRunning() do
    begin
      if MsgBox(CustomMessage('StillRunning'), mbInformation, MB_RETRYCANCEL) = IDCANCEL then
      begin
        Result := False;
        Exit;
      end;
    end;
  end;
end;

function InitializeSetup(): Boolean;
begin
  Result := WaitForAssay(WizardSilent);
end;

{ WizardSilent is not available in the uninstaller; it has its own flag. }
function InitializeUninstall(): Boolean;
begin
  Result := WaitForAssay(UninstallSilent);
end;
