; Stressfield installer (Inno Setup 6.7). Do not compile this file by itself:
; tools\package\installer.ps1 writes "generated.iss" from the package folder and
; third-party.toml and passes its path as /DGenerated=...
;
; Silent installation (see docs\RELEASING.md):
;   Stressfield-x.y.z-setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
;     /CURRENTUSER | /ALLUSERS   per user (default) or per machine (needs admin)
;     /DIR="D:\path"  /COMPONENTS="core,mystran"  /TASKS="assocsfm"  /LOG="file"
;     /ACCEPTLICENCES="id,id"    needed for optional parts fetched at install
; Silent removal: unins000.exe /VERYSILENT  (user data is kept unless
; /DELETEUSERDATA is given).

#ifndef Generated
  #error Compile through tools\package\installer.ps1
#endif
#include Generated

[Setup]
AppId={{7C1E9B54-2F0A-4E6B-9B7D-3A5C8D41E2A9}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppUrl}
AppSupportURL={#AppUrl}
VersionInfoVersion={#AppVersion}
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
DisableDirPage=no
; Per user without administrator rights by default; per machine on request.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile={#PackageDir}\LICENSE
SetupIconFile={#IconFile}
UninstallDisplayIcon={app}\{#AppExe}
OutputDir={#OutDir}
OutputBaseFilename={#OutName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ChangesAssociations=yes
CloseApplications=yes
RestartApplications=no

[Tasks]
Name: "assocsfm"; Description: "Open .sfm model files with {#AppName}"; Flags: unchecked

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"

[Registry]
; HKA is HKCU for a per-user install and HKLM for a per-machine one.
Root: HKA; Subkey: "Software\Classes\.sfm"; ValueType: string; ValueName: ""; ValueData: "Stressfield.Model"; Flags: uninsdeletevalue uninsdeletekeyifempty; Tasks: assocsfm
Root: HKA; Subkey: "Software\Classes\Stressfield.Model"; ValueType: string; ValueName: ""; ValueData: "Stressfield model"; Flags: uninsdeletekey; Tasks: assocsfm
Root: HKA; Subkey: "Software\Classes\Stressfield.Model\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#AppExe},0"; Tasks: assocsfm
Root: HKA; Subkey: "Software\Classes\Stressfield.Model\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"" ""%1"""; Tasks: assocsfm

[UninstallDelete]
Type: files; Name: "{app}\fetch\installed.txt"
Type: dirifempty; Name: "{app}\fetch"
Type: dirifempty; Name: "{app}"

[Code]
var
  ConsentPages: array of TOutputMsgMemoWizardPage;
  ConsentBoxes: array of TNewCheckBox;
  FetchFailed: Boolean;

function Accepted(const Id: String): Boolean;
begin
  Result := Pos(',' + Id + ',', ',' + ExpandConstant('{param:ACCEPTLICENCES|}') + ',') > 0;
end;

{ Optional parts: each shows its licence and needs a yes before it is fetched. }
procedure InitializeWizard;
var
  I, After: Integer;
  Id, Title, LicenceFile: String;
  Text: AnsiString;
begin
  SetArrayLength(ConsentPages, OptionalCount);
  SetArrayLength(ConsentBoxes, OptionalCount);
  After := wpSelectTasks;
  for I := 0 to OptionalCount - 1 do
  begin
    GetOptional(I, Id, Title, LicenceFile);
    ExtractTemporaryFile(LicenceFile);
    LoadStringFromFile(ExpandConstant('{tmp}\') + LicenceFile, Text);
    ConsentPages[I] := CreateOutputMsgMemoPage(After, 'Licence of ' + Title,
      'This part is downloaded from its publisher and is under its own licence.',
      'Read the licence, then tick the box to have it installed.', Text);
    ConsentPages[I].RichEditViewer.Height := ConsentPages[I].RichEditViewer.Height - ScaleY(28);
    ConsentBoxes[I] := TNewCheckBox.Create(ConsentPages[I]);
    ConsentBoxes[I].Parent := ConsentPages[I].Surface;
    ConsentBoxes[I].Top := ConsentPages[I].RichEditViewer.Top + ConsentPages[I].RichEditViewer.Height + ScaleY(8);
    ConsentBoxes[I].Width := ConsentPages[I].SurfaceWidth;
    ConsentBoxes[I].Caption := 'I accept this licence';
    ConsentBoxes[I].Checked := Accepted(Id);
    After := ConsentPages[I].ID;
  end;
end;

function OptionalSelected(I: Integer): Boolean;
var
  Id, Title, LicenceFile: String;
begin
  GetOptional(I, Id, Title, LicenceFile);
  Result := WizardIsComponentSelected(Id);
end;

function ShouldSkipPage(PageID: Integer): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 0 to OptionalCount - 1 do
    if PageID = ConsentPages[I].ID then
      Result := not OptionalSelected(I);
end;

function NextButtonClick(CurPageID: Integer): Boolean;
var
  I: Integer;
begin
  Result := True;
  { A silent run skips what was not accepted, rather than stopping here. }
  if WizardSilent then exit;
  for I := 0 to OptionalCount - 1 do
    if (CurPageID = ConsentPages[I].ID) and not ConsentBoxes[I].Checked then
    begin
      MsgBox('Accept the licence, or go back and untick this part.', mbInformation, MB_OK);
      Result := False;
    end;
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  { Parts with no program yet are listed, greyed out. }
  if CurPageID = wpSelectComponents then
    DisablePending;
end;

{ fetch.ps1 is the one place that downloads and verifies; it is the same code
  that fills the solvers folder of the package. }
procedure FetchOptional(I: Integer);
var
  Id, Title, LicenceFile, Args: String;
  Code: Integer;
begin
  GetOptional(I, Id, Title, LicenceFile);
  if not ConsentBoxes[I].Checked then
  begin
    Log('Not fetched, licence not accepted: ' + Id);
    FetchFailed := True;
    exit;
  end;
  WizardForm.StatusLabel.Caption := 'Downloading and verifying ' + Title + '...';
  Args := '-NoProfile -NonInteractive -ExecutionPolicy Bypass -File "' + ExpandConstant('{app}\fetch\fetch.ps1') +
    '" -Manifest "' + ExpandConstant('{app}\fetch\third-party.toml') + '" -Id ' + Id +
    ' -Destination "' + ExpandConstant('{app}\solvers') + '" -Cache "' + ExpandConstant('{tmp}\downloads') +
    '" -Record "' + ExpandConstant('{app}\fetch\installed.txt') + '"';
  if (not Exec(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'), Args, '', SW_HIDE,
    ewWaitUntilTerminated, Code)) or (Code <> 0) then
  begin
    FetchFailed := True;
    Log('Fetch failed for ' + Id + ', code ' + IntToStr(Code));
    SuppressibleMsgBox(Title + ' was not installed: the download or its verification failed. ' +
      'The rest of Stressfield is installed.', mbError, MB_OK, IDOK);
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  I: Integer;
begin
  if CurStep = ssPostInstall then
    for I := 0 to OptionalCount - 1 do
      if OptionalSelected(I) then
        FetchOptional(I);
end;

function GetCustomSetupExitCode: Integer;
begin
  if FetchFailed then Result := 100 else Result := 0;
end;

{ Remove exactly what fetch.ps1 recorded, then any folder left empty by that. }
procedure RemoveFetched;
var
  Lines: TArrayOfString;
  I: Integer;
  Base, Path: String;
begin
  Base := ExpandConstant('{app}\solvers\');
  if LoadStringsFromFile(ExpandConstant('{app}\fetch\installed.txt'), Lines) then
    for I := 0 to GetArrayLength(Lines) - 1 do
      if (Lines[I] <> '') and (Pos('..', Lines[I]) = 0) and (Pos(':', Lines[I]) = 0) then
      begin
        Path := Base + Lines[I];
        DeleteFile(Path);
        Path := ExtractFileDir(Path);
        while (Length(Path) > Length(Base)) and RemoveDir(Path) do
          Path := ExtractFileDir(Path);
      end;
  RemoveDir(ExpandConstant('{app}\solvers'));
end;

function HasParam(const Name: String): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), Name) = 0 then Result := True;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Remove: Boolean;
begin
  if CurUninstallStep = usUninstall then
    RemoveFetched;
  if CurUninstallStep = usPostUninstall then
  begin
    Remove := HasParam('/DELETEUSERDATA');
    if (not Remove) and (not UninstallSilent) then
      Remove := MsgBox('Also delete your Stressfield settings, logs and recovery files?' + #13#10 +
        'Model files are never deleted. Choose No to keep everything.',
        mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES;
    if Remove then
    begin
      DelTree(ExpandConstant('{userappdata}\{#AppName}'), True, True, True);
      DelTree(ExpandConstant('{localappdata}\{#AppName}'), True, True, True);
    end;
  end;
end;
