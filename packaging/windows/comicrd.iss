; The Windows installer, built by `cargo run -p xtask -- package`, which passes
; /DAppVersion=..., /DStage=<folder with the files to install> and
; /DOutput=<folder for the installer>.
;
; AppId is the one of 2.x, so this installs over it.
; The in-app updater of 2.x and of this version relies on /RELAUNCH=1 and on
; the uninstaller being called unins000.exe.
#if Ver < EncodeVer(7, 1, 1)
  #error Inno Setup 7.1.1 or later is needed
#endif
#define MyAppName "ComicRD"
#define MyAppPublisher "andrizan"
#define MyAppURL "https://github.com/andrizan/comicRD"
#define MyAppExeName "ComicRD.exe"
; The app names itself so to Windows (platform/notify.rs); shortcuts with the
; same name make its windows and notifications belong to them.
#define MyAppUserModelID "com.andrizan.comicrd"
; Numbers only (at most four), so it comes from the exe.
#define NumericVersion GetVersionNumbersString(Stage + "\" + MyAppExeName)

[Setup]
AppId={{B1A2C3D4-E5F6-7890-ABCD-EF1234567890}
AppName={#MyAppName}
AppVersion={#AppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
LicenseFile=..\..\LICENSE
OutputDir={#Output}
OutputBaseFilename=comicrd-{#AppVersion}-windows-x86_64-setup
SetupIconFile=comicrd.ico
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
UninstallDisplayIcon={app}\{#MyAppExeName}
VersionInfoVersion={#NumericVersion}
VersionInfoTextVersion={#AppVersion}
VersionInfoDescription={#MyAppName}
VersionInfoProductName={#MyAppName}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
AdditionalIcons=Additional icons:

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

; What versions up to 2.x left behind. By name: the folder is the user's
; choice and may hold other things.
[InstallDelete]
Type: filesandordirs; Name: "{app}\data\flutter_assets"
Type: files; Name: "{app}\data\app.so"
Type: files; Name: "{app}\data\icudtl.dat"
Type: dirifempty; Name: "{app}\data"
Type: files; Name: "{app}\flutter_windows.dll"
Type: files; Name: "{app}\comicrd_bridge.dll"
Type: files; Name: "{app}\dartjni.dll"
Type: files; Name: "{app}\file_selector_windows_plugin.dll"
Type: files; Name: "{app}\screen_retriever_windows_plugin.dll"
Type: files; Name: "{app}\window_manager_plugin.dll"
Type: files; Name: "{app}\cnativeapi.dll"

[Files]
Source: "{#Stage}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; AppUserModelID: "{#MyAppUserModelID}"
Name: "{group}\{cm:UninstallProgram,{#MyAppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; AppUserModelID: "{#MyAppUserModelID}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent
; The in-app updater runs this installer silently with /RELAUNCH=1 after
; closing ComicRD; open it again once the new files are in place.
Filename: "{app}\{#MyAppExeName}"; Flags: nowait; Check: RelaunchAfterUpdate

[Code]
function RelaunchAfterUpdate: Boolean;
begin
  Result := ExpandConstant('{param:relaunch|0}') = '1';
end;
