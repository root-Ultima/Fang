; Fang Windows Installer (Inno Setup 6)
; Ultra-lightweight pure-Rust Razer Synapse replacement

#ifndef AppVersion
  #define AppVersion "2.4.2"
#endif

#define AppName "Fang"
#define AppPublisher "Fang Contributors"
#define AppURL "https://github.com/root-Ultima/Fang"
#define AppExeName "fang.exe"

[Setup]
AppId={{8F5E3B2A-6D41-4C9E-9A7B-153200000001}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}/issues
AppUpdatesURL={#AppURL}/releases
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
AllowNoIcons=yes
LicenseFile=..\LICENSE-MIT
SetupIconFile=..\assets\fang.ico
UninstallDisplayIcon={app}\{#AppExeName}
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
OutputDir=..\dist
OutputBaseFilename=Fang-Setup-{#AppVersion}-x86_64
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
ChangesEnvironment=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "addtopath"; Description: "Add fang.exe to your PATH (recommended for CLI usage)"; GroupDescription: "System Integration:"
Name: "startmenu"; Description: "Create Start Menu shortcut for Fang Web Control Panel"; GroupDescription: "Shortcuts:"
Name: "autostart"; Description: "Start Fang local daemon automatically when signing in to Windows"; GroupDescription: "Background Service:"; Flags: unchecked

[Files]
Source: "..\target\release\fang.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE-MIT"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\Fang Control Panel"; Filename: "{app}\{#AppExeName}"; Comment: "Launch Fang local daemon and Web Control Panel (http://127.0.0.1:41937)"; Tasks: startmenu
Name: "{group}\Uninstall Fang"; Filename: "{uninstallexe}"; Tasks: startmenu

[Registry]
Root: HKCU; Subkey: "Environment"; ValueType: expandsz; ValueName: "Path"; ValueData: "{olddata};{app}"; Check: NeedsAddPath('{app}'); Tasks: addtopath
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "FangDaemon"; ValueData: """{app}\{#AppExeName}"" serve --host 127.0.0.1 --port 41937"; Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "{app}\{#AppExeName}"; Parameters: "doctor"; Description: "Run Fang hardware diagnostics now"; Flags: postinstall nowait skipifsilent shellexec

[Code]
function NeedsAddPath(Param: string): boolean;
var
  OrigPath: string;
begin
  if not RegQueryStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', OrigPath) then
  begin
    Result := True;
    exit;
  end;
  Result := Pos(';' + Uppercase(Param) + ';', ';' + Uppercase(OrigPath) + ';') = 0;
end;
