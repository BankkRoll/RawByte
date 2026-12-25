; The look that the installer and the uninstaller share: size, font and colors.
;
; Windows draws the buttons and check boxes, so keyboard, screen reader and scaling work as in any
; other program. Colors follow the light or dark setting of Windows for apps. With a contrast
; theme, Windows keeps its own colors.

!include LogicLib.nsh
!include nsDialogs.nsh
!include WinMessages.nsh
!include WordFunc.nsh

!define WINDOW_WIDTH 560
!define MARGIN 32
!define FOOTER 88
!define CONTENT_WIDTH 496 ; WINDOW_WIDTH without both margins

; The tokens of the interface: background, text, quiet text and the two colors of the mark.
!define DARK_BACK 0A0A0A
!define DARK_TEXT FAFAFA
!define DARK_QUIET A1A1A1
!define DARK_OFF 525252
!define DARK_ON 7CCF00
!define LIGHT_BACK FFFFFF
!define LIGHT_TEXT 0A0A0A
!define LIGHT_QUIET 6B6B6B
!define LIGHT_OFF B5B5B5
!define LIGHT_ON 5EA500

; "dark", "light", or "contrast" when Windows keeps its own colors
Var Colors
Var Dpi
Var TextFont
Var TitleFont
Var Page
Var PrimaryButton
Var SecondaryButton
Var ButtonTop

; Gives a control a text color (TEXT, QUIET, ON, OFF) on a background (BACK, ON, OFF).
!macro Paint control ink back
  ${If} $Colors == "dark"
    SetCtlColors ${control} ${DARK_${ink}} ${DARK_${back}}
  ${ElseIf} $Colors == "light"
    SetCtlColors ${control} ${LIGHT_${ink}} ${LIGHT_${back}}
  ${EndIf}
!macroend
!define Paint "!insertmacro Paint"

; Scales a size for 96 DPI to the screen of the window.
!macro Scale size out
  IntOp ${out} ${size} * $Dpi
  IntOp ${out} ${out} / 96
!macroend
!define Scale "!insertmacro Scale"

; Scales a place and a size into $R1 to $R4.
!macro Place x y width height
  ${Scale} ${x} $R1
  ${Scale} ${y} $R2
  ${Scale} ${width} $R3
  ${Scale} ${height} $R4
!macroend
!define Place "!insertmacro Place"

; Adds text to the page and leaves the control in $R0.
!macro Text x y width height font color words
  ${Place} ${x} ${y} ${width} ${height}
  ${NSD_CreateLabel} $R1 $R2 $R3 $R4 "${words}"
  Pop $R0
  SendMessage $R0 ${WM_SETFONT} ${font} 0
  ${Paint} $R0 ${color} BACK
!macroend
!define Text "!insertmacro Text"

; Makes a path fit into one line of `length` characters, with "..." for what is left out. The result
; is only for labels: it has "&&" for "&", which would underline the next letter otherwise.
!macro Shorten path length out
  StrCpy $R1 "${path}"
  StrCpy $R2 0
  System::Call 'shlwapi::PathCompactPathExW(w .R0, w R1, i ${length}, i 0) i .R2'
  ${If} $R2 <> 1
    StrCpy $R0 $R1
  ${EndIf}
  ${WordReplace} $R0 "&" "&&" "+" ${out}
!macroend
!define Shorten "!insertmacro Shorten"

; Adds a check box with several lines, so that a screen reader reads all of them as its name.
!macro Check y height words out
  ${Place} ${MARGIN} ${y} ${CONTENT_WIDTH} ${height}
  ${NSD_CreateCheckBox} $R1 $R2 $R3 $R4 "${words}"
  Pop ${out}
  ; The usual style centers the box, and this bit is the difference between center and top.
  ${NSD_RemoveStyle} ${out} ${BS_BOTTOM}
  SendMessage ${out} ${WM_SETFONT} $TextFont 0
  ${If} $Colors == "dark"
    ; COMPAT: a themed check box ignores the text color.
    System::Call 'uxtheme::SetWindowTheme(p ${out}, w " ", w " ")'
  ${EndIf}
  ${Paint} ${out} TEXT BACK
!macroend
!define Check "!insertmacro Check"

!macro MarkBit column row color
  !define /math BIT_X ${column} * 12
  !define /math BIT_LEFT ${BIT_X} + ${MARGIN}
  !define /math BIT_Y ${row} * 24
  !define /math BIT_TOP ${BIT_Y} + ${MARGIN}
  ${Place} ${BIT_LEFT} ${BIT_TOP} 10 22
  ; Not with nsDialogs, because the progress page is none of its pages.
  System::Call 'user32::CreateWindowExW(i 0, w "STATIC", w "", i ${WS_CHILD}|${WS_VISIBLE}, i R1, i R2, i R3, i R4, p $Page, p 0, p 0, p 0) p .R0'
  ${If} $Colors == "contrast"
    ShowWindow $R0 ${SW_HIDE}
  ${EndIf}
  ${Paint} $R0 ${color} ${color}
  !undef BIT_X
  !undef BIT_LEFT
  !undef BIT_Y
  !undef BIT_TOP
!macroend

; Draws the mark: the eight bits of the letter R, 01010010.
!macro Mark
  !insertmacro MarkBit 0 0 OFF
  !insertmacro MarkBit 1 0 ON
  !insertmacro MarkBit 2 0 OFF
  !insertmacro MarkBit 3 0 ON
  !insertmacro MarkBit 0 1 OFF
  !insertmacro MarkBit 1 1 OFF
  !insertmacro MarkBit 2 1 ON
  !insertmacro MarkBit 3 1 OFF
!macroend

; Starts a page with the mark and a title. Leaves the function when the page cannot be made.
!macro StartPage title
  nsDialogs::Create 1018
  Pop $Page
  ${If} $Page == error
    Abort
  ${EndIf}
  ${Paint} $Page TEXT BACK
  !insertmacro Mark
  ${Text} ${MARGIN} 100 ${CONTENT_WIDTH} 32 $TitleFont TEXT "${title}"
!macroend

; Names both buttons. Without a name the first one is hidden.
!macro Buttons primary secondary
  GetDlgItem $R0 $HWNDPARENT 3
  ShowWindow $R0 ${SW_HIDE}
  SendMessage $PrimaryButton ${WM_SETTEXT} 0 "STR:${primary}"
  SendMessage $SecondaryButton ${WM_SETTEXT} 0 "STR:${secondary}"
  EnableWindow $SecondaryButton 1
  !if "${primary}" == ""
    ShowWindow $PrimaryButton ${SW_HIDE}
    ${Scale} 388 $R1
    SendMessage $HWNDPARENT ${WM_NEXTDLGCTL} $SecondaryButton 1
  !else
    ShowWindow $PrimaryButton ${SW_SHOW}
    ${Scale} 236 $R1
    EnableWindow $PrimaryButton 1
    SendMessage $HWNDPARENT ${WM_NEXTDLGCTL} $PrimaryButton 1
  !endif
  ; 0x15 keeps the size and the order.
  System::Call 'user32::SetWindowPos(p $SecondaryButton, p 0, i R1, i $ButtonTop, i 0, i 0, i 0x15)'
!macroend

; Reduces the progress page to a title, a line of text and the bar.
!macro ShowProgress title
  FindWindow $Page "#32770" "" $HWNDPARENT
  ; NSIS keeps this page at its usual size, which would cut off the bar.
  GetDlgItem $R0 $HWNDPARENT 1018
  System::Call '*(i, i, i, i) p .R9'
  System::Call 'user32::GetClientRect(p R0, p R9)'
  System::Call '*$R9(i, i, i .R3, i .R4)'
  System::Free $R9
  System::Call 'user32::SetWindowPos(p $Page, p 0, i 0, i 0, i R3, i R4, i 0x14)'
  ${Paint} $Page TEXT BACK
  System::Call 'user32::GetWindow(p $Page, i 5) p .R0'
  ${DoWhile} $R0 P<> 0
    System::Call 'user32::GetDlgCtrlID(p R0) i .R1'
    ${If} $R1 <> 1004
    ${AndIf} $R1 <> 1006
      ShowWindow $R0 ${SW_HIDE}
    ${EndIf}
    System::Call 'user32::GetWindow(p R0, i 2) p .R0'
  ${Loop}
  ${Place} ${MARGIN} 100 ${CONTENT_WIDTH} 32
  System::Call 'user32::CreateWindowExW(i 0, w "STATIC", w "${title}", i ${WS_CHILD}|${WS_VISIBLE}, i R1, i R2, i R3, i R4, p $Page, p 0, p 0, p 0) p .R0'
  SendMessage $R0 ${WM_SETFONT} $TitleFont 0
  ${Paint} $R0 TEXT BACK
  ${Place} ${MARGIN} 144 ${CONTENT_WIDTH} 60
  GetDlgItem $R0 $Page 1006
  System::Call 'user32::SetWindowPos(p R0, p 0, i R1, i R2, i R3, i R4, i 0x14)'
  SendMessage $R0 ${WM_SETFONT} $TextFont 0
  ; SS_ENDELLIPSIS: a long line ends with "..." and is not cut without a mark.
  ${NSD_AddStyle} $R0 0x4000
  ${Paint} $R0 QUIET BACK
  GetDlgItem $R0 $Page 1004
  ${If} $Colors != "contrast"
    System::Call 'uxtheme::SetWindowTheme(p R0, w " ", w " ")'
    ; Without its theme the bar has a sunken edge.
    System::Call 'user32::SetWindowLongW(p R0, i ${GWL_EXSTYLE}, i 0)'
    ${If} $Colors == "dark"
      SendMessage $R0 ${PBM_SETBARCOLOR} 0 0x00CF7C
      SendMessage $R0 ${PBM_SETBKCOLOR} 0 0x262626
    ${Else}
      SendMessage $R0 ${PBM_SETBARCOLOR} 0 0x00A55E
      SendMessage $R0 ${PBM_SETBKCOLOR} 0 0xEBEBEB
    ${EndIf}
  ${EndIf}
  ; 0x20 calculates the inside again. The bar would keep the space for its edge otherwise.
  ${Place} ${MARGIN} 216 ${CONTENT_WIDTH} 4
  System::Call 'user32::SetWindowPos(p R0, p 0, i R1, i R2, i R3, i R4, i 0x34)'
  !insertmacro Mark
  !insertmacro Buttons "" "Cancel"
  EnableWindow $SecondaryButton 0
!macroend

!macro MakeFont size weight out
  ${Scale} ${size} $R1
  System::Call 'gdi32::CreateFontW(i -R1, i 0, i 0, i 0, i ${weight}, i 0, i 0, i 0, i 1, i 0, i 0, i 5, i 0, w "Geist Mono") p .R0'
  StrCpy ${out} $R0
!macroend

; Defines the function that prepares the window. NSIS keeps the functions of an uninstaller apart.
!macro DefineOpenWindow prefix height
  Function ${prefix}OpenWindow
    InitPluginsDir
    ; Windows cannot load the variable font of the interface. These are its weights 400 and 600 with
    ; the Latin characters, made with "fonttools varLib.instancer".
    File "/oname=$PLUGINSDIR\regular.ttf" "${INSTALLER}\fonts\geist-mono-regular.ttf"
    File "/oname=$PLUGINSDIR\semibold.ttf" "${INSTALLER}\fonts\geist-mono-semibold.ttf"
    ; 0x10 keeps the font inside this program.
    System::Call 'gdi32::AddFontResourceExW(w "$PLUGINSDIR\regular.ttf", i 0x10, p 0)'
    System::Call 'gdi32::AddFontResourceExW(w "$PLUGINSDIR\semibold.ttf", i 0x10, p 0)'

    System::Call 'user32::GetDpiForWindow(p $HWNDPARENT) i .R0'
    StrCpy $Dpi $R0
    ${If} $Dpi < 96
      StrCpy $Dpi 96
    ${EndIf}
    !insertmacro MakeFont 13 400 $TextFont
    !insertmacro MakeFont 22 700 $TitleFont

    ReadRegDWORD $R0 HKCU "Software\Microsoft\Windows\CurrentVersion\Themes\Personalize" "AppsUseLightTheme"
    ${If} $R0 == 0
      StrCpy $Colors "dark"
    ${Else}
      StrCpy $Colors "light"
    ${EndIf}
    ; HIGHCONTRASTW: size, flags, name of the scheme
    System::Call '*(i 12, i 0, p 0) p .R1'
    System::Call 'user32::SystemParametersInfoW(i 0x42, i 12, p R1, i 0)'
    System::Call '*$R1(i, i .R0, p)'
    System::Free $R1
    IntOp $R0 $R0 & 1
    ${If} $R0 = 1
      StrCpy $Colors "contrast"
    ${EndIf}

    GetDlgItem $PrimaryButton $HWNDPARENT 1
    GetDlgItem $SecondaryButton $HWNDPARENT 2
    ${If} $Colors == "dark"
      ; COMPAT: Windows has no documented way to ask for its own dark buttons. Without these calls
      ; the buttons stay light and work the same.
      System::Call 'uxtheme::#135(i 1)'
      System::Call 'uxtheme::SetWindowTheme(p $PrimaryButton, w "DarkMode_Explorer", p 0)'
      System::Call 'uxtheme::SetWindowTheme(p $SecondaryButton, w "DarkMode_Explorer", p 0)'
      System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 20, *i 1, i 4)'
    ${EndIf}
    ${Paint} $HWNDPARENT TEXT BACK
    ${Paint} $PrimaryButton TEXT BACK
    ${Paint} $SecondaryButton TEXT BACK
    SendMessage $PrimaryButton ${WM_SETFONT} $TextFont 0
    SendMessage $SecondaryButton ${WM_SETFONT} $TextFont 0

    ; NSIS shows some of its own controls again later, so they also lose their size.
    System::Call 'user32::GetWindow(p $HWNDPARENT, i 5) p .R0'
    ${DoWhile} $R0 P<> 0
      System::Call 'user32::GetDlgCtrlID(p R0) i .R1'
      ${If} $R1 <> 1
      ${AndIf} $R1 <> 2
      ${AndIf} $R1 <> 1018
        ShowWindow $R0 ${SW_HIDE}
        System::Call 'user32::SetWindowPos(p R0, p 0, i 0, i 0, i 0, i 0, i 0x14)'
      ${EndIf}
      System::Call 'user32::GetWindow(p R0, i 2) p .R0'
    ${Loop}

    ; Title bar and frame around the content
    System::Call '*(i, i, i, i) p .R9'
    System::Call 'user32::GetWindowRect(p $HWNDPARENT, p R9)'
    System::Call '*$R9(i .R1, i .R2, i .R3, i .R4)'
    IntOp $R5 $R3 - $R1
    IntOp $R6 $R4 - $R2
    System::Call 'user32::GetClientRect(p $HWNDPARENT, p R9)'
    System::Call '*$R9(i, i, i .R3, i .R4)'
    IntOp $R5 $R5 - $R3
    IntOp $R6 $R6 - $R4
    ${Scale} ${WINDOW_WIDTH} $R3
    ${Scale} ${height} $R4
    IntOp $R5 $R5 + $R3
    IntOp $R6 $R6 + $R4
    ; Center of the screen without the task bar
    System::Call 'user32::SystemParametersInfoW(i 0x30, i 0, p R9, i 0)'
    System::Call '*$R9(i .R1, i .R2, i .R3, i .R4)'
    System::Free $R9
    IntOp $R1 $R1 + $R3
    IntOp $R1 $R1 - $R5
    IntOp $R1 $R1 / 2
    IntOp $R2 $R2 + $R4
    IntOp $R2 $R2 - $R6
    IntOp $R2 $R2 / 2
    System::Call 'user32::SetWindowPos(p $HWNDPARENT, p 0, i R1, i R2, i R5, i R6, i 0x14)'

    !define /math PAGE_HEIGHT ${height} - ${FOOTER}
    !define /math BUTTON_TOP ${PAGE_HEIGHT} + 24
    GetDlgItem $R0 $HWNDPARENT 1018
    ${Place} 0 0 ${WINDOW_WIDTH} ${PAGE_HEIGHT}
    System::Call 'user32::SetWindowPos(p R0, p 0, i R1, i R2, i R3, i R4, i 0x14)'
    ${Place} 388 ${BUTTON_TOP} 140 32
    System::Call 'user32::SetWindowPos(p $PrimaryButton, p 0, i R1, i R2, i R3, i R4, i 0x14)'
    StrCpy $ButtonTop $R2
    ${Place} 236 ${BUTTON_TOP} 140 32
    System::Call 'user32::SetWindowPos(p $SecondaryButton, p 0, i R1, i R2, i R3, i R4, i 0x14)'
    !undef PAGE_HEIGHT
    !undef BUTTON_TOP
  FunctionEnd
!macroend
