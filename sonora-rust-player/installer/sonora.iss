#ifndef AppVersion
  #define AppVersion "0.2.0"
#endif

#define AppName "Sonora"
#define AppExeName "Sonora.exe"
#define AppPublisher "Sonora Project"
#define AppDescription "Native Music Player"

[Setup]
AppId={{B8A3521E-1E53-4B52-A695-90E5C925B3D7}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
SourceDir=..
DefaultDirName={localappdata}\Programs\Sonora
DefaultGroupName=Sonora
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=assets\sonora.ico
UninstallDisplayIcon={app}\Sonora.exe
OutputDir=dist
OutputBaseFilename=Sonora-Setup-{#AppVersion}-x64
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
Uninstallable=yes
VersionInfoVersion=0.2.0.0
VersionInfoCompany=Sonora Project
VersionInfoDescription=Sonora Windows Installer
VersionInfoProductName=Sonora

[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Создать ярлык на рабочем столе"; GroupDescription: "Дополнительные ярлыки:"; Flags: unchecked

[Files]
Source: "dist\Sonora\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\Sonora"; Filename: "{app}\Sonora.exe"; WorkingDir: "{app}"; IconFilename: "{app}\Sonora.exe"
Name: "{autodesktop}\Sonora"; Filename: "{app}\Sonora.exe"; WorkingDir: "{app}"; IconFilename: "{app}\Sonora.exe"; Tasks: desktopicon
Name: "{autoprograms}\Sonora\Настроить интеграции"; Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\Configure-Integrations.ps1"""; WorkingDir: "{app}"; IconFilename: "{app}\Sonora.exe"

[Run]
Filename: "{app}\Sonora.exe"; Description: "Запустить Sonora"; Flags: postinstall nowait skipifsilent
