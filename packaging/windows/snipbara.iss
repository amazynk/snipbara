; Snipbara's Windows installer (Inno Setup 6.3 or later). build.ps1 runs it and
; passes AppVersion, Numbers and Exe.
;
; It installs for one person and never asks for an administrator.

#if !Defined(AppVersion) || !Defined(Numbers) || !Defined(Exe)
  #error Run packaging\windows\build.ps1
#endif

[Setup]
; Never change AppId. Windows finds the installed copy by it, to update and to
; remove it. The doubled brace stands for one.
AppId={{44164CDD-FF15-4F18-9676-1B96B9BF053F}
AppName=Snipbara
AppVersion={#AppVersion}
AppVerName=Snipbara {#AppVersion}
AppPublisher=Amazynk
AppPublisherURL=https://amazynk.com/snipbara/
AppSupportURL=https://github.com/amazynk/snipbara/issues
AppUpdatesURL=https://github.com/amazynk/snipbara/releases
DefaultDirName={autopf}\Snipbara
DisableDirPage=auto
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Windows 10 1903 is the first that can capture a display for us.
MinVersion=10.0.18362
LicenseFile=..\..\LICENSE
SetupIconFile=..\icons\Snipbara.ico
UninstallDisplayIcon={app}\snipbara.exe
UninstallDisplayName=Snipbara
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\..\dist
OutputBaseFilename=Snipbara-{#AppVersion}-x64-Setup
VersionInfoVersion={#Numbers}
VersionInfoProductName=Snipbara
VersionInfoDescription=Snipbara setup
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#Exe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\..\THIRD-PARTY-LICENSES.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Snipbara"; Filename: "{app}\snipbara.exe"; Comment: "Record the screen or take a picture of it"
Name: "{autodesktop}\Snipbara"; Filename: "{app}\snipbara.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\snipbara.exe"; Description: "{cm:LaunchProgram,Snipbara}"; Flags: nowait postinstall skipifsilent
