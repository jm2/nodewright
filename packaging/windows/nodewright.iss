; SPDX-License-Identifier: GPL-3.0-or-later
; Nodewright: the Inno Setup installer (scripts/package-windows.sh --installer).
; Installs the files of the Windows zip: nodewright.exe, nodewright-server.exe,
; the MSYS2 DLLs they need, README, LICENSE and the third-party licence notices.
;
; Defines (iscc /D...):
;   AppVersion   the Cargo version, e.g. "0.1.0" or "0.2.0-rc.1"
;   AppNumericVersion  its numbers alone, for the file's version resource
;                (default: AppVersion)
;   SourceDir    the folder the zip holds
;   OutputDir    where the installer goes
;   OutputName   its file name, without .exe
;   TargetArch   "x64" or "arm64"

#ifndef AppVersion
  #error AppVersion is required
#endif
#ifndef AppNumericVersion
  #define AppNumericVersion AppVersion
#endif
#ifndef SourceDir
  #error SourceDir is required
#endif
#ifndef OutputDir
  #define OutputDir "..\..\dist"
#endif
#ifndef OutputName
  #define OutputName "nodewright-setup"
#endif
#ifndef TargetArch
  #define TargetArch "x64"
#endif

[Setup]
AppName=Nodewright
AppVersion={#AppVersion}
AppVerName=Nodewright {#AppVersion}
; UUID v5 of the URL namespace and https://github.com/jm2/nodewright/io.github.jm2.Nodewright.
; Must never change: it's how an update finds the installed copy.
AppId={{C224A157-72ED-5751-926B-6ACD0B3B314B}
AppPublisher=The Nodewright authors
AppPublisherURL=https://github.com/jm2/nodewright
AppSupportURL=https://github.com/jm2/nodewright/issues
AppUpdatesURL=https://github.com/jm2/nodewright/releases
VersionInfoVersion={#AppNumericVersion}
VersionInfoProductName=Nodewright
VersionInfoDescription=Nodewright Setup
DefaultDirName={autopf}\Nodewright
DefaultGroupName=Nodewright
DisableProgramGroupPage=auto
DisableDirPage=auto
UninstallDisplayIcon={app}\nodewright.exe
OutputDir={#OutputDir}
OutputBaseFilename={#OutputName}
SetupIconFile=..\..\assets\icon\nodewright.ico
LicenseFile=..\..\LICENSE
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
; A game: installs for the current user without asking for administrator
; rights, unless the user chooses all users.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline dialog
CloseApplications=yes
CloseApplicationsFilter=nodewright.exe,nodewright-server.exe
SetupLogging=yes
#if TargetArch == "arm64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#elif TargetArch == "x64"
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#else
  #error Unsupported TargetArch; expected x64 or arm64
#endif

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\Nodewright"; Filename: "{app}\nodewright.exe"
Name: "{group}\Uninstall Nodewright"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Nodewright"; Filename: "{app}\nodewright.exe"; Tasks: desktopicon

[Run]
; Per-machine installs already hold administrator privileges, so add Private/Domain
; inbound UDP rules for LAN hosting and discovery (per-user installs stay UAC-free
; and let Windows Defender Firewall prompt when LAN play is used).
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""Nodewright (LAN)"""; Flags: runhidden waituntilterminated; Check: IsAdminInstallMode
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall add rule name=""Nodewright (LAN)"" dir=in action=allow program=""{app}\nodewright.exe"" protocol=UDP profile=private,domain"; Flags: runhidden waituntilterminated; Check: IsAdminInstallMode
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""Nodewright Server (LAN)"""; Flags: runhidden waituntilterminated; Check: IsAdminInstallMode
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall add rule name=""Nodewright Server (LAN)"" dir=in action=allow program=""{app}\nodewright-server.exe"" protocol=UDP profile=private,domain"; Flags: runhidden waituntilterminated; Check: IsAdminInstallMode
Filename: "{app}\nodewright.exe"; Description: "{cm:LaunchProgram,Nodewright}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""Nodewright (LAN)"""; Flags: runhidden waituntilterminated; Check: IsAdminInstallMode; RunOnceId: "RemoveNodewrightFirewall"
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""Nodewright Server (LAN)"""; Flags: runhidden waituntilterminated; Check: IsAdminInstallMode; RunOnceId: "RemoveNodewrightServerFirewall"
