; Inno Setup: пакет для установки «РемПриём» (разработчик — Северный Ветер)
; Сборка: ISCC.exe installer\RemPriem.iss  (см. installer\build_installer.ps1)

#define MyAppName "РемПриём"
#define MyAppVersion "1.2.0"
#define MyAppPublisher "Северный Ветер"
#define MyAppExeName "RemPriem.exe"
#define MyAppId "{{0C6078DE-E34B-4A51-848E-8748BFFC82D2}"

[Setup]
AppId={#MyAppId}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppCopyright=© 2026 {#MyAppPublisher}
VersionInfoVersion=1.2.0.0
VersionInfoCompany={#MyAppPublisher}
VersionInfoDescription={#MyAppName} — учёт приёма товаров в ремонт
VersionInfoCopyright=© 2026 {#MyAppPublisher}
VersionInfoProductName={#MyAppName}
VersionInfoProductVersion={#MyAppVersion}
DefaultDirName={autopf}\RemPriem
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
; Установка для текущего пользователя — без запроса прав администратора.
PrivilegesRequired=lowest
OutputDir=..\dist
OutputBaseFilename=RemPriem-Setup-{#MyAppVersion}
SetupIconFile=rempriem.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
UninstallDisplayName={#MyAppName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0

[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: checkedonce

[Files]
Source: "..\dist\RemPriem.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\Руководство_пользователя.pdf"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Comment: "{#MyAppName} — учёт приёма товаров в ремонт"
Name: "{autoprograms}\Руководство пользователя"; Filename: "{app}\Руководство_пользователя.pdf"; Comment: "РемПриём — руководство пользователя"
Name: "{autoprograms}\Удалить {#MyAppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon; Comment: "{#MyAppName} — учёт приёма товаров в ремонт"

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent
