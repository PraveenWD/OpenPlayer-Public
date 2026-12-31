; Build with Package-Setup.ps1 from the portable Windows payload.
#if Ver < EncodeVer(7, 0, 0)
  #error Inno Setup 7 is required.
#endif
#define PlayerExe "OpenPlayer-Windows-x64.exe"
#define AppModel "org.openplayer.app"
#define ShortcutIcon "OpenPlayer-" + ReleaseVersion + ".ico"
#define PlayerVersion GetVersionNumbersString(Payload + "\" + PlayerExe)

[Setup]
AppId={{98BA4D36-4026-4D48-BFA6-B1F21D632368}
AppName=Open Player
AppVerName=Open Player
AppVersion={#ReleaseVersion}
AppPublisher=Open Player
VersionInfoVersion={#PlayerVersion}
VersionInfoProductVersion={#PlayerVersion}
VersionInfoTextVersion={#ReleaseVersion}
VersionInfoProductTextVersion={#ReleaseVersion}
VersionInfoDescription=Open Player Setup
VersionInfoOriginalFileName=OpenPlayer-Windows-x64-Setup.exe
SetupArchitecture=x64
ArchitecturesAllowed=x64compatible
MinVersion=10.0
PrivilegesRequired=lowest
DefaultDirName={userpf}\OpenPlayer
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableWelcomePage=yes
DisableReadyPage=yes
WizardStyle=modern dynamic
SetupIconFile={#PlayerIcon}
WizardSmallImageFile=..\Ui\assets\open-player.png
UninstallDisplayName=Open Player
UninstallDisplayIcon={app}\{#PlayerExe}
OutputBaseFilename=OpenPlayer-Windows-x64-Setup
Compression=zip/6
CloseApplicationsFilter={#PlayerExe}
RestartApplications=no

[Messages]
WizardSelectTasks=Install Open Player
SelectTasksDesc=Windows x64
SelectTasksLabel2=Install Open Player for your Windows account. You can open it from the Start menu after setup.
FinishedHeadingLabel=Open Player is ready
FinishedLabel=Choose Finish to close Setup. Open a video or add a folder to start your library.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#PlayerIcon}"; DestDir: "{app}"; DestName: "{#ShortcutIcon}"; Flags: ignoreversion
Source: "{#Payload}\{#PlayerExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\NOTICE.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\licenses\mpv-Copyright.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#Payload}\licenses\LGPL-2.1.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#Payload}\licenses\pico-MIT.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#Payload}\licenses\Rust.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#Payload}\licenses\Apache-2.0.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Open Player"; Filename: "{app}\{#PlayerExe}"; WorkingDir: "{app}"; IconFilename: "{app}\{#ShortcutIcon}"; AppUserModelID: "{#AppModel}"
Name: "{userdesktop}\Open Player"; Filename: "{app}\{#PlayerExe}"; WorkingDir: "{app}"; IconFilename: "{app}\{#ShortcutIcon}"; AppUserModelID: "{#AppModel}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#PlayerExe}"; WorkingDir: "{app}"; Description: "{cm:LaunchProgram,Open Player}"; Flags: nowait postinstall skipifsilent
