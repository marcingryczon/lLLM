; lLLM installer hooks (bundle.windows.nsis.installerHooks).
;
; The installer runs per-user, without administrator rights. Folders such as
; "C:\Program Files" or "D:\Program Files" are read-only for a normal user, so
; copying lLLM.exe there failed half-way ("Błąd otwarcia pliku do zapisu").
; .onVerifyInstDir runs whenever the folder on the directory page changes: a
; folder we cannot write to disables "Dalej" and the page says why.

Var LllmDirIntro
Var LllmProbe

Function .onVerifyInstDir
  Push $R0
  Push $R1
  Push $R2

  ; Nearest folder that already exists ($INSTDIR itself or a parent).
  StrCpy $R0 $INSTDIR
  ${DoWhile} $R0 != ""
    ${If} ${FileExists} "$R0\*.*"
      ${ExitDo}
    ${EndIf}
    StrCpy $R1 $R0
    ${GetParent} $R1 $R0
    ${If} $R0 == $R1
      StrCpy $R0 ""
    ${EndIf}
  ${Loop}

  ; Can this user create something there? (a folder: the installer starts with one)
  StrCpy $LllmProbe 0
  ${If} $R0 != ""
    System::Call "kernel32::GetTickCount() i .R2"
    ClearErrors
    CreateDirectory "$R0\.lllm-probe-$R2"
    ${IfNot} ${Errors}
      ${If} ${FileExists} "$R0\.lllm-probe-$R2\*.*"
        StrCpy $LllmProbe 1
      ${EndIf}
      RMDir "$R0\.lllm-probe-$R2"
    ${EndIf}
  ${EndIf}

  ; Text above the folder field (control 1006 of the directory page).
  FindWindow $R1 "#32770" "" $HWNDPARENT
  GetDlgItem $R1 $R1 1006
  ${If} $LllmDirIntro == ""
    System::Call "user32::GetWindowTextW(p R1, w .R2, i ${NSIS_MAX_STRLEN}) i"
    StrCpy $LllmDirIntro $R2
  ${EndIf}

  ${If} $LllmProbe == 1
    SendMessage $R1 ${WM_SETTEXT} 0 "STR:$LllmDirIntro"
    Pop $R2
    Pop $R1
    Pop $R0
    Return
  ${EndIf}

  ${If} $LANGUAGE == 1045
    SendMessage $R1 ${WM_SETTEXT} 0 "STR:Brak prawa zapisu w tym folderze (np. Program Files wymaga uprawnień administratora). Wpisz folder, w którym lLLM trzyma Twoje dane: $LOCALAPPDATA\lLLM (w innym folderze zacząłby z pustymi danymi)."
  ${Else}
    SendMessage $R1 ${WM_SETTEXT} 0 "STR:You cannot write to this folder (e.g. Program Files needs administrator rights). Enter the folder that holds your data: $LOCALAPPDATA\lLLM (in another folder lLLM would start with empty data)."
  ${EndIf}
  Pop $R2
  Pop $R1
  Pop $R0
  Abort
FunctionEnd

; Notifications show the icon of the Start-menu shortcut that carries the app's
; AppUserModelID (com.lllm.desktop). A per-user shortcut left by an older install
; in another folder wins over the machine-wide one, so its missing target left
; toasts without an icon. The app is installed per machine now: drop that leftover.
!macro NSIS_HOOK_POSTINSTALL
  ; Per-machine installs only: in the per-user one (--user) this would delete the
  ; shortcut just made and leave the "all users" context set, so the desktop shortcut
  ; of the finish page would go to the public desktop and fail without a word.
  !if "${INSTALLMODE}" != "currentUser"
    SetShellVarContext current
    Delete "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    SetShellVarContext all
  !endif
!macroend
