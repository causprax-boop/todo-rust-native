; Inno Setup script for Tasks (todo-rust-native)
#define MyAppName "Tasks"
#define MyAppVersion "0.6.0"
#define MyAppPublisher "causprax-boop"
#define MyAppURL "https://github.com/causprax-boop/todo-rust-native"
#define MyAppExeName "todo-rust-native.exe"

[Setup]
AppId={{8F6A9D14-3B2E-4C7A-9E55-12D48F73B020}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
AppUpdatesURL={#MyAppURL}/releases
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
AllowNoIcons=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
OutputDir=output
OutputBaseFilename=Tasks-Setup-v{#MyAppVersion}
SetupIconFile=tasks.ico
UninstallDisplayIcon={app}\tasks.ico
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
RestartApplications=no
DisableProgramGroupPage=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "startup"; Description: "Launch Tasks automatically when Windows starts (minimized to tray)"; GroupDescription: "Startup:"

[Files]
Source: "..\target\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "tasks.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion isreadme
Source: "..\CHANGELOG.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\tasks.ico"; AppUserModelID: "Tasks.RustTodo"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\tasks.ico"; Tasks: desktopicon

[Registry]
Root: HKA; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "RustTodo"; ValueData: """{app}\{#MyAppExeName}"" --minimized"; Flags: uninsdeletevalue; Tasks: startup
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\Tasks.RustTodo"; ValueType: string; ValueName: "DisplayName"; ValueData: "Tasks"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\Tasks.RustTodo"; ValueType: string; ValueName: "IconUri"; ValueData: "{app}\tasks.ico"
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\Tasks.RustTodo"; ValueType: string; ValueName: "IconBackgroundColor"; ValueData: "FF1A73E8"
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\Tasks.RustTodo"; ValueType: dword; ValueName: "ShowInSettings"; ValueData: "1"

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent
