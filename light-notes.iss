#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppName=LightNotes
AppVersion={#AppVersion}
AppPublisher=Votre Nom
DefaultDirName={autopf}\LightNotes
DefaultGroupName=LightNotes
OutputDir=Output
OutputBaseFilename=LightNotes-{#AppVersion}-setup
Compression=lzma2
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequiredOverridesAllowed=dialog
UninstallDisplayIcon={app}\light-notes.exe
LicenseFile=LICENSE

[Languages]
Name: "french"; MessagesFile: "compiler:Languages\French.isl"

[Tasks]
Name: "desktopicon"; Description: "Créer un raccourci sur le bureau"

[Files]
Source: "target\release\light-notes.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\LightNotes"; Filename: "{app}\light-notes.exe"
Name: "{autodesktop}\LightNotes"; Filename: "{app}\light-notes.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\light-notes.exe"; Description: "Lancer LightNotes"; Flags: nowait postinstall skipifsilent
