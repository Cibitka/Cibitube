Unicode true
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor zlib
Name "Cibitube"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\Cibitube"
BrandingText "Cibitube  ${VERSION}    •    Windows x64"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Cibitube"
VIAddVersionKey "FileDescription" "Cibitube Setup"
VIAddVersionKey "CompanyName" "Cibitka"
VIAddVersionKey "OriginalFilename" "Cibitube-Setup-x64.exe"
VIAddVersionKey "FileVersion" "${VERSION}.0"
VIAddVersionKey "ProductVersion" "${VERSION}.0"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 Cibitka"

!include MUI2.nsh
!include nsDialogs.nsh
!include LogicLib.nsh
!include x64.nsh
!include "${PAYLOAD}"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Cibitube"

!define MUI_ICON "cibitube.ico"
!define MUI_UNICON "cibitube.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "panel.bmp"
!define MUI_WELCOMEFINISHPAGE_BITMAP_STRETCH FitControl
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "$(WelcomeTitle)"
!define MUI_WELCOMEPAGE_TEXT "$(WelcomeText)"
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_CUSTOMFUNCTION_PRE DirectoryPre
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE DirectoryLeave
!insertmacro MUI_PAGE_DIRECTORY
Page custom ShortcutPage
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\cibitube.exe"
!define MUI_FINISHPAGE_RUN_TEXT "$(Launch)"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Russian"

LangString WelcomeTitle ${LANG_ENGLISH} "Install Cibitube"
LangString WelcomeTitle ${LANG_RUSSIAN} "Установка Cibitube"
LangString WelcomeText ${LANG_ENGLISH} "Install the player and its playback tools for your Windows account.$\r$\n$\r$\nChoose where to install Cibitube and which shortcuts to create. No administrator access is required.$\r$\n$\r$\nClose Cibitube before updating."
LangString WelcomeText ${LANG_RUSSIAN} "Мастер установит плеер и всё необходимое для воспроизведения музыки.$\r$\n$\r$\nВы сможете выбрать папку и ярлыки. Установка доступна для вашей учётной записи без прав администратора.$\r$\n$\r$\nПри обновлении сначала закройте Cibitube."
LangString Launch ${LANG_ENGLISH} "Launch Cibitube"
LangString Launch ${LANG_RUSSIAN} "Запустить Cibitube"
LangString Title ${LANG_ENGLISH} "Shortcuts"
LangString Title ${LANG_RUSSIAN} "Ярлыки"
LangString Subtitle ${LANG_ENGLISH} "Where would you like to open Cibitube?"
LangString Subtitle ${LANG_RUSSIAN} "Откуда вам удобно запускать Cibitube?"
LangString StartLabel ${LANG_ENGLISH} "Add Cibitube to the Start menu"
LangString StartLabel ${LANG_RUSSIAN} "Добавить Cibitube в меню «Пуск»"
LangString DesktopLabel ${LANG_ENGLISH} "Create a desktop shortcut"
LangString DesktopLabel ${LANG_RUSSIAN} "Создать ярлык на рабочем столе"
LangString Hint ${LANG_ENGLISH} "Both shortcuts are optional. You can also launch cibitube.exe directly from the installation folder."
LangString Hint ${LANG_RUSSIAN} "Можно оставить обе галочки пустыми. Плеер также можно открыть через cibitube.exe в папке установки."
LangString FolderBusy ${LANG_ENGLISH} "Please select an empty folder for Cibitube."
LangString FolderBusy ${LANG_RUSSIAN} "Выберите пустую папку для установки Cibitube."
LangString ClosePlayer ${LANG_ENGLISH} "Close Cibitube and try again."
LangString ClosePlayer ${LANG_RUSSIAN} "Закройте Cibitube и повторите попытку."
LangString Need64 ${LANG_ENGLISH} "Cibitube requires 64-bit Windows."
LangString Need64 ${LANG_RUSSIAN} "Для Cibitube нужна 64-разрядная версия Windows."

Var StartChoice
Var DesktopChoice
Var StartBox
Var DesktopBox
Var PreviousDir

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "$(Need64)" /SD IDOK
    Abort
  ${EndIf}
  SetRegView 64
  SetShellVarContext current
  StrCpy $StartChoice ${BST_CHECKED}
  StrCpy $DesktopChoice ${BST_UNCHECKED}
  ReadRegStr $PreviousDir HKCU "${KEY}" "InstallLocation"
  ${If} $PreviousDir != ""
    StrCpy $INSTDIR "$PreviousDir"
    ReadRegDWORD $StartChoice HKCU "${KEY}" "StartShortcut"
    ReadRegDWORD $DesktopChoice HKCU "${KEY}" "DesktopShortcut"
  ${EndIf}
FunctionEnd

Function DirectoryPre
  ${If} $PreviousDir != ""
    Abort
  ${EndIf}
FunctionEnd

Function DirectoryLeave
  ${If} $PreviousDir != ""
  ${AndIf} $INSTDIR == $PreviousDir
    Return
  ${EndIf}
  FindFirst $0 $1 "$INSTDIR\*.*"
  ${DoWhile} $1 != ""
    ${If} $1 != "."
    ${AndIf} $1 != ".."
      FindClose $0
      MessageBox MB_ICONSTOP "$(FolderBusy)" /SD IDOK
      Abort
    ${EndIf}
    FindNext $0 $1
  ${Loop}
  FindClose $0
FunctionEnd

Function ShortcutPage
  !insertmacro MUI_HEADER_TEXT "$(Title)" "$(Subtitle)"
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}
  ${NSD_CreateCheckbox} 8u 12u 94% 16u "$(StartLabel)"
  Pop $StartBox
  ${NSD_SetState} $StartBox $StartChoice
  ${NSD_OnClick} $StartBox ChoicesChanged
  ${NSD_CreateCheckbox} 8u 36u 94% 16u "$(DesktopLabel)"
  Pop $DesktopBox
  ${NSD_SetState} $DesktopBox $DesktopChoice
  ${NSD_OnClick} $DesktopBox ChoicesChanged
  ${NSD_CreateLabel} 8u 74u 94% 42u "$(Hint)"
  Pop $0
  nsDialogs::Show
FunctionEnd

Function ChoicesChanged
  Pop $0
  ${NSD_GetState} $StartBox $StartChoice
  ${NSD_GetState} $DesktopBox $DesktopChoice
FunctionEnd

!macro CheckClosed
  ${If} ${FileExists} "$INSTDIR\cibitube.exe"
    retry:
    ClearErrors
    FileOpen $0 "$INSTDIR\cibitube.exe" a
    ${If} ${Errors}
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(ClosePlayer)" /SD IDCANCEL IDRETRY retry
      Abort
    ${EndIf}
    FileClose $0
  ${EndIf}
!macroend

!macro Shortcut CHOICE PATH VALUE
  ${If} ${CHOICE} == ${BST_CHECKED}
    CreateShortcut "${PATH}" "$INSTDIR\cibitube.exe" "" "$INSTDIR\cibitube.ico" 0
  ${Else}
    ReadRegDWORD $0 HKCU "${KEY}" "${VALUE}"
    ${If} $0 == ${BST_CHECKED}
      Delete "${PATH}"
    ${EndIf}
  ${EndIf}
  WriteRegDWORD HKCU "${KEY}" "${VALUE}" ${CHOICE}
!macroend

Section "Cibitube" Main
  Call DirectoryLeave
  !insertmacro CheckClosed
  !insertmacro InstallPayload
  SetOutPath "$INSTDIR"
  File "cibitube.ico"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  !insertmacro Shortcut $StartChoice "$SMPROGRAMS\Cibitube.lnk" "StartShortcut"
  !insertmacro Shortcut $DesktopChoice "$DESKTOP\Cibitube.lnk" "DesktopShortcut"
  WriteRegStr HKCU "${KEY}" "DisplayName" "Cibitube"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "Publisher" "Cibitube"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\cibitube.ico"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
  SectionGetSize ${Main} $0
  WriteRegDWORD HKCU "${KEY}" "EstimatedSize" $0
SectionEnd

Section "Uninstall"
  SetRegView 64
  SetShellVarContext current
  ReadRegStr $0 HKCU "${KEY}" "InstallLocation"
  ${If} $0 != $INSTDIR
    Abort
  ${EndIf}
  !insertmacro CheckClosed
  ReadRegDWORD $0 HKCU "${KEY}" "StartShortcut"
  ${If} $0 == ${BST_CHECKED}
    Delete "$SMPROGRAMS\Cibitube.lnk"
  ${EndIf}
  ReadRegDWORD $0 HKCU "${KEY}" "DesktopShortcut"
  ${If} $0 == ${BST_CHECKED}
    Delete "$DESKTOP\Cibitube.lnk"
  ${EndIf}
  !insertmacro RemovePayload
  Delete "$INSTDIR\cibitube.ico"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR\tools"
  RMDir "$INSTDIR\licenses"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${KEY}"
SectionEnd
