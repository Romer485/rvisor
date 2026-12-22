; Instalador de Rvisor (Inno Setup 6.3 o posterior)
; Uso: ISCC.exe installer\Rvisor.iss
; Otro ejecutable: ISCC.exe /DExeSource="C:\ruta\rvisor.exe" installer\Rvisor.iss

#define AppName "Rvisor"
#define AppVersion "0.5.2"
#ifndef ExeSource
  #define ExeSource "..\target\release\rvisor.exe"
#endif

[Setup]
; No cambiar AppId: identifica a Rvisor en las actualizaciones.
AppId={{7C1B8E52-3F0D-4A6B-9E27-52D41A9C60F3}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppName}
VersionInfoVersion={#AppVersion}
DefaultDirName={autopf}\{#AppName}
DisableProgramGroupPage=yes
; Pide permiso de administrador solo para instalar. Rvisor se abre sin elevar.
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
ChangesAssociations=yes
CloseApplications=yes
SetupIconFile=..\Rvisor.ico
UninstallDisplayIcon={app}\Rvisor.exe
UninstallDisplayName={#AppName}
OutputDir=Output
OutputBaseFilename=Rvisor_{#AppVersion}_Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#ExeSource}"; DestDir: "{app}"; DestName: "Rvisor.exe"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\Rvisor.exe"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\Rvisor.exe"; Tasks: desktopicon

[Registry]
; Tipo de archivo propio. No reemplaza el programa predeterminado actual.
Root: HKLM; Subkey: "Software\Classes\Rvisor.Image"; ValueType: string; ValueData: "Imagen"; Flags: uninsdeletekey
Root: HKLM; Subkey: "Software\Classes\Rvisor.Image\DefaultIcon"; ValueType: string; ValueData: "{app}\Rvisor.exe,0"
Root: HKLM; Subkey: "Software\Classes\Rvisor.Image\shell\open\command"; ValueType: string; ValueData: """{app}\Rvisor.exe"" ""%1"""
; Ficha para "Aplicaciones predeterminadas" de Windows.
Root: HKLM; Subkey: "Software\Rvisor"; Flags: uninsdeletekey
Root: HKLM; Subkey: "Software\Rvisor\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{#AppName}"
Root: HKLM; Subkey: "Software\Rvisor\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "Visor, galería y editor de imágenes"
Root: HKLM; Subkey: "Software\Rvisor\Capabilities"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: "{app}\Rvisor.exe,0"
Root: HKLM; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "{#AppName}"; ValueData: "Software\Rvisor\Capabilities"; Flags: uninsdeletevalue

#define RegExt(str Ext) \
  "Root: HKLM; Subkey: ""Software\Classes\" + Ext + "\OpenWithProgids""; ValueType: string; ValueName: ""Rvisor.Image""; ValueData: """"; Flags: uninsdeletevalue" + NewLine + \
  "Root: HKLM; Subkey: ""Software\Rvisor\Capabilities\FileAssociations""; ValueType: string; ValueName: """ + Ext + """; ValueData: ""Rvisor.Image"""

#emit RegExt(".jpg")
#emit RegExt(".jpeg")
#emit RegExt(".jfif")
#emit RegExt(".png")
#emit RegExt(".bmp")
#emit RegExt(".gif")
#emit RegExt(".tif")
#emit RegExt(".tiff")
#emit RegExt(".webp")
#emit RegExt(".heic")
#emit RegExt(".heif")
#emit RegExt(".avif")

[Run]
; Windows exige que la persona elija el visor predeterminado en Configuración.
Filename: "ms-settings:defaultapps"; Description: "Elegir Rvisor como visor predeterminado (abre Configuración)"; Flags: postinstall shellexec nowait skipifsilent runasoriginaluser
Filename: "{app}\Rvisor.exe"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: postinstall nowait skipifsilent unchecked runasoriginaluser
; Tras actualizar desde Rvisor (/SILENT), lo reabre por el Explorador, sin permisos de administrador.
Filename: "{win}\explorer.exe"; Parameters: """{app}\Rvisor.exe"""; Flags: nowait skipifnotsilent
