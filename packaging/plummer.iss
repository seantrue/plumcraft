; Plummer's Windows installer (the native shell, native/windows), compiled by packaging/windows-plummer.sh
; with Inno Setup 6:
;
;   ISCC.exe /DVersion=X.Y.Z /DStage=<staged folder> /DOutputDir=<dist> packaging\plummer.iss
;
; It installs for this user by default (no administrator needed), or for everyone if chosen. Plummer
; goes on the Start menu, and optionally the desktop; .plum graphs open in it (Plummer opens each
; file named on its command line in a window). The uninstaller takes all of it back.
;
; Silently, for this user, into a folder, with no shortcuts and no file type:
;   Plummer-X.Y.Z-windows-x86_64-setup.exe /VERYSILENT /CURRENTUSER /DIR=<folder> /NOICONS /TASKS=""

#ifndef Version
  #error Pass /DVersion=X.Y.Z
#endif
#ifndef Stage
  #error Pass /DStage=<the staged folder>
#endif
#ifndef OutputDir
  #define OutputDir "."
#endif

[Setup]
; Never change AppId: it is how an upgrade finds the installed copy. Its own, not the earlier egui
; Windows installer's, so a machine with that one installed keeps it.
AppId={{73A1CCEA-5A85-4F61-99D6-31220D499852}
AppName=Plummer
AppVersion={#Version}
AppVerName=Plummer {#Version}
AppPublisher=Sean D. True
VersionInfoVersion={#Version}
DefaultDirName={autopf}\Plummer
DefaultGroupName=Plummer
DisableProgramGroupPage=yes
; /NOICONS then leaves the Start menu alone (WizardNoIcons below)
AllowNoIcons=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
ChangesAssociations=yes
OutputDir={#OutputDir}
OutputBaseFilename=Plummer-{#Version}-windows-x86_64-setup
SetupIconFile={#Stage}\plummer.ico
UninstallDisplayIcon={app}\Plummer.exe
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern

[Tasks]
Name: desktopicon; Description: "Put Plummer on the desktop"; Flags: unchecked
Name: plumfiles; Description: "Open .plum graphs with Plummer"

[Files]
Source: "{#Stage}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\Plummer"; Filename: "{app}\Plummer.exe"; IconFilename: "{app}\plummer.ico"; Check: not WizardNoIcons
Name: "{autodesktop}\Plummer"; Filename: "{app}\Plummer.exe"; IconFilename: "{app}\plummer.ico"; Tasks: desktopicon

[Registry]
; The file type, under the installing user's classes (HKCU) or, for everyone, the machine's (HKLM).
; .plum before its OpenWithProgids: the uninstaller works backwards, so the subkey goes first and
; .plum is then empty and goes too (the other order left an empty .plum key behind).
Root: HKA; Subkey: "Software\Classes\.plum"; ValueType: string; ValueName: ""; ValueData: "Plummer.plum"; Flags: uninsdeletevalue uninsdeletekeyifempty; Tasks: plumfiles
Root: HKA; Subkey: "Software\Classes\.plum\OpenWithProgids"; ValueType: string; ValueName: "Plummer.plum"; ValueData: ""; Flags: uninsdeletevalue uninsdeletekeyifempty; Tasks: plumfiles
Root: HKA; Subkey: "Software\Classes\Plummer.plum"; ValueType: string; ValueName: ""; ValueData: "Plummer graph"; Flags: uninsdeletekey; Tasks: plumfiles
Root: HKA; Subkey: "Software\Classes\Plummer.plum\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\plum-document.ico"; Tasks: plumfiles
Root: HKA; Subkey: "Software\Classes\Plummer.plum\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\Plummer.exe"" ""%1"""; Tasks: plumfiles

[Run]
Filename: "{app}\Plummer.exe"; Description: "Open Plummer"; Flags: nowait postinstall skipifsilent
