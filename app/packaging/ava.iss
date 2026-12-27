; AVA's setup program for Windows: for one user, so it needs no administrator rights.
; `cargo run -p ava-package` compiles it and gives Version, From, To and Name.

[Setup]
; Fixed, so that a later version replaces this one.
AppId={{8E0B7C52-3D5F-4A1B-9C76-5A7E61F2D0A4}
AppName=AVA
AppVersion={#Version}
AppVerName=AVA {#Version}
AppPublisher=Samuel J. Clark
AppPublisherURL=https://verbalautopsy.org
DefaultDirName={localappdata}\Programs\AVA
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir={#To}
OutputBaseFilename={#Name}
SetupIconFile=assets\AVA.ico
UninstallDisplayIcon={app}\AVA.exe
LicenseFile={#From}\LICENCE.txt
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked

[Files]
Source: "{#From}\*"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\AVA"; Filename: "{app}\AVA.exe"
Name: "{autodesktop}\AVA"; Filename: "{app}\AVA.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\AVA.exe"; Description: "Start AVA"; Flags: nowait postinstall skipifsilent
