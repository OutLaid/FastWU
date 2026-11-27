#ifndef MyAppVersion
  #define MyAppVersion "v0.1.0-beta.1"
#endif
#ifndef MyAppNumericVersion
  #define MyAppNumericVersion "0.1.0.0"
#endif
#ifndef MyExePath
  #define MyExePath "..\target\release\FastWU.exe"
#endif

[Setup]
AppId={{8F3B9C2A-4D7E-4A61-9B5C-2E1F7A8D3C94}
AppName=FastWU
AppVersion={#MyAppVersion}
AppVerName=FastWU {#MyAppVersion}
AppPublisher=OutLaid
AppPublisherURL=https://github.com/OutLaid/FastWU
AppSupportURL=https://github.com/OutLaid/FastWU/issues
AppUpdatesURL=https://github.com/OutLaid/FastWU/releases
DefaultDirName={autopf}\FastWU
DefaultGroupName=FastWU
DisableProgramGroupPage=yes
LicenseFile=..\LICENSE
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\FastWU.exe
UninstallDisplayName=FastWU
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
OutputDir=..\dist
OutputBaseFilename=FastWU-{#MyAppVersion}-x64-setup
VersionInfoVersion={#MyAppNumericVersion}
VersionInfoProductName=FastWU
VersionInfoCompany=OutLaid

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#MyExePath}"; DestDir: "{app}"; DestName: "FastWU.exe"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\FastWU"; Filename: "{app}\FastWU.exe"
Name: "{autodesktop}\FastWU"; Filename: "{app}\FastWU.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\FastWU.exe"; Description: "{cm:LaunchProgram,FastWU}"; Flags: nowait postinstall skipifsilent shellexec
