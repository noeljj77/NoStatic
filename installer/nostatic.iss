; Makes the installer. Build the app first, then run: iscc installer\nostatic.iss

#define Version GetVersionNumbersString("..\target\release\nostatic.exe")

[Setup]
AppId={{6E1C5D0E-6E0B-4C55-9B7B-8C0B6B1D6A57}
AppName=NoStatic
AppVersion={#Version}
AppPublisher=noeljj77
AppPublisherURL=https://github.com/noeljj77/NoStatic
DefaultDirName={autopf}\NoStatic
DisableProgramGroupPage=yes
; Only for the person installing it, so it never asks for an administrator.
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
LicenseFile=..\LICENSE
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\nostatic.exe
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\target\installer
OutputBaseFilename=NoStatic-Setup

[Tasks]
Name: desktop; Description: "Put a shortcut on the desktop"; Flags: unchecked

[Files]
Source: "..\target\release\nostatic.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\NoStatic"; Filename: "{app}\nostatic.exe"
Name: "{autodesktop}\NoStatic"; Filename: "{app}\nostatic.exe"; Tasks: desktop

[Run]
Filename: "{app}\nostatic.exe"; Description: "Open NoStatic"; Flags: nowait postinstall skipifsilent
