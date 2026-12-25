; What Rawbyte leaves on a computer: finding it, and removing the parts that a person chose.
;
; SECURITY: a System::Call that fails leaves its result variable as it was, and an old value can look
; like a yes. So every variable gets the value of a no right before the call.
;
; The names here are those that the engine and its libraries use. A test compares them.

!define SECRETS "Rawbyte/"
!define AUTHORITY_SECRET "Rawbyte/authority-key"
!define AUTHORITY_NAME "Rawbyte Local Authority "
!define AUTHORITY_FOLDER "authority"
!define PROJECT_FILE "rawbyte.json"
!define DELETED_PROJECTS ".rawbyte-deleted"

!define ROAMING_DATA "$APPDATA\${BUNDLEID}"
!define LOCAL_DATA "$LOCALAPPDATA\${BUNDLEID}"
!define ENGINE_DATA "${LOCAL_DATA}\engine"
!define PROJECTS "$PROFILE\${PRODUCTNAME}"

; FILE_ATTRIBUTE_DIRECTORY with FILE_ATTRIBUTE_REPARSE_POINT, and the first one alone
!define ATTRIBUTE_MASK 0x410
!define ATTRIBUTE_FOLDER 0x10

Var HasSettings
Var SecretCount
Var AuthorityCount
Var ProjectCount
; A folder of Rawbyte that is a link or cannot be read. Nothing in it is counted or deleted.
Var SkippedFolder

; Sets `out` to 1 when the path is a real folder, and to 0 for a link, a file or nothing. Uses $R0
; and $R1.
;
; SECURITY: only a real folder is ever emptied, so every doubt has to give 0. A missing path answers
; with every bit set, and text counts as 0 in arithmetic. Neither has exactly the bit of a folder.
; The path is not part of the text of the call, where a special character could change its meaning.
!macro IsRealFolder path out
  StrCpy ${out} 0
  StrCpy $R1 "${path}"
  StrCpy $R0 0
  System::Call 'kernel32::GetFileAttributesW(w R1) i .R0'
  IntOp $R0 $R0 & ${ATTRIBUTE_MASK}
  ${If} $R0 = ${ATTRIBUTE_FOLDER}
    StrCpy ${out} 1
  ${EndIf}
!macroend

; Remembers a folder that exists and is not a real one.
!macro NoteSkipped path isReal
  ${If} ${isReal} = 0
  ${AndIf} ${FileExists} "${path}\*"
    StrCpy $SkippedFolder "${path}"
  ${EndIf}
!macroend

; Deletes the folder on the stack with everything in it.
;
; SECURITY: RMDir /r goes through a link to another folder and empties that folder. This function
; removes the link and leaves alone what is behind it.
Function un.RemoveTree
  Exch $0
  Push $1
  Push $2
  Push $3
  !insertmacro IsRealFolder "$0" $3
  ${If} $3 = 1
    FindFirst $1 $2 "$0\*"
    ${DoWhile} $2 != ""
      ${If} $2 != "."
      ${AndIf} $2 != ".."
        ${If} ${FileExists} "$0\$2\*"
          Push "$0\$2"
          Call un.RemoveTree
        ${Else}
          Delete "$0\$2"
        ${EndIf}
      ${EndIf}
      FindNext $1 $2
    ${Loop}
    FindClose $1
  ${EndIf}
  RMDir "$0"
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

!macro RemoveTree folder
  Push "${folder}"
  Call un.RemoveTree
!macroend
!define RemoveTree "!insertmacro RemoveTree"

; Goes through the credentials of Rawbyte. With 1 on the stack it deletes them, except the key of
; the certificate authority. Leaves the number of the others in $SecretCount.
Function un.VisitSecrets
  Exch $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  StrCpy $SecretCount 0
  StrCpy $3 0
  System::Call 'advapi32::CredEnumerateW(w "${SECRETS}*", i 0, *i .r1, *p .r2) i .r3'
  ${If} $3 <> 0
    StrCpy $4 0
    ${DoWhile} $4 < $1
      StrCpy $R1 ""
      IntOp $5 $4 * ${NSIS_PTR_SIZE}
      IntPtrOp $5 $2 + $5
      System::Call '*$5(p .r5)'
      ; CREDENTIALW: flags, type, name
      System::Call '*$5(i, i .r3, w .R1)'
      StrCpy $5 $R1
      ; SECURITY: Windows was asked for these names only. Checking again keeps a wrong answer from
      ; deleting the password of another program.
      StrCpy $R1 $5 8
      ${If} $R1 == "${SECRETS}"
      ${AndIf} $5 != "${AUTHORITY_SECRET}"
        ${If} $0 = 1
          StrCpy $R1 0
          System::Call 'advapi32::CredDeleteW(w r5, i r3, i 0) i .R1'
        ${Else}
          StrCpy $R1 0
        ${EndIf}
        ${If} $R1 = 0
          IntOp $SecretCount $SecretCount + 1
        ${EndIf}
      ${EndIf}
      IntOp $4 $4 + 1
    ${Loop}
    System::Call 'advapi32::CredFree(p r2)'
  ${EndIf}
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; Counts the authorities of Rawbyte that Windows trusts for this user, in $AuthorityCount. With 1 on
; the stack it removes them, and Windows asks the person about each. Count again afterwards.
Function un.VisitAuthorities
  Exch $0
  Push $1
  Push $2
  Push $3
  StrCpy $AuthorityCount 0
  StrCpy $1 0
  ; Store of the system by name (10), current user (0x10000)
  System::Call 'crypt32::CertOpenStore(p 10, i 0, p 0, i 0x10000, w "Root") p .r1'
  ${If} $1 P<> 0
    StrCpy $2 0
    ${Do}
      ; X.509 and PKCS #7 (0x10001), part of the subject (0x80007). It frees the one before.
      StrCpy $3 0
      System::Call 'crypt32::CertFindCertificateInStore(p r1, i 0x10001, i 0, i 0x80007, w "${AUTHORITY_NAME}", p r2) p .r3'
      StrCpy $2 $3
      ${If} $2 P= 0
        ${ExitDo}
      ${EndIf}
      IntOp $AuthorityCount $AuthorityCount + 1
      ${If} $0 = 1
        StrCpy $3 0
        System::Call 'crypt32::CertDuplicateCertificateContext(p r2) p .r3'
        Push $3
      ${EndIf}
    ${Loop}
    ${If} $0 = 1
      ; Only now, because a store that shrinks can make the search go around forever.
      StrCpy $2 $AuthorityCount
      ${DoWhile} $2 > 0
        Pop $3
        ${If} $3 P<> 0
          System::Call 'crypt32::CertDeleteCertificateFromStore(p r3)'
        ${EndIf}
        IntOp $2 $2 - 1
      ${Loop}
    ${EndIf}
    System::Call 'crypt32::CertCloseStore(p r1, i 0)'
  ${Else}
    ; Nobody knows, so the person is told that there can be one.
    StrCpy $AuthorityCount 1
  ${EndIf}
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; Goes through the projects directly in one folder. The stack holds 1 to delete them or 0 to count,
; and below it the folder. Adds the number of those that exist afterwards to $ProjectCount.
Function un.VisitProjects
  Exch $0
  Exch
  Exch $1
  Push $2
  Push $3
  Push $4
  !insertmacro IsRealFolder "$1" $4
  !insertmacro NoteSkipped "$1" $4
  ${If} $4 = 1
    FindFirst $2 $3 "$1\*"
    ${DoWhile} $3 != ""
      ${If} $3 != "."
      ${AndIf} $3 != ".."
      ${AndIf} ${FileExists} "$1\$3\${PROJECT_FILE}"
        !insertmacro IsRealFolder "$1\$3" $4
        ${If} $4 = 1
          ${If} $0 = 1
            ${RemoveTree} "$1\$3"
          ${EndIf}
          ${If} ${FileExists} "$1\$3\*"
            IntOp $ProjectCount $ProjectCount + 1
          ${EndIf}
        ${EndIf}
      ${EndIf}
      FindNext $2 $3
    ${Loop}
    FindClose $2
    ${If} $0 = 1
      ; Works only when nothing else is in it.
      RMDir "$1"
    ${EndIf}
  ${EndIf}
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; `remove` is 1 to delete and 0 to count.
!macro VisitProjects remove
  StrCpy $ProjectCount 0
  Push "${PROJECTS}\${DELETED_PROJECTS}"
  Push ${remove}
  Call un.VisitProjects
  Push "${PROJECTS}"
  Push ${remove}
  Call un.VisitProjects
!macroend

; Goes through one folder except the entry `kept`. With $0 = 1 it deletes what it finds, and sets
; $HasSettings to 1 when something is there afterwards. Uses $1 to $3.
!macro VisitAllBut kept folder
  !insertmacro IsRealFolder "${folder}" $3
  !insertmacro NoteSkipped "${folder}" $3
  ${If} $3 = 1
    FindFirst $1 $2 "${folder}\*"
    ${DoWhile} $2 != ""
      ${If} $2 != "."
      ${AndIf} $2 != ".."
      ${AndIf} $2 != "${kept}"
        ${If} $0 = 1
          ${If} ${FileExists} "${folder}\$2\*"
            ${RemoveTree} "${folder}\$2"
          ${Else}
            Delete "${folder}\$2"
          ${EndIf}
        ${EndIf}
        ${If} ${FileExists} "${folder}\$2"
          StrCpy $HasSettings 1
        ${EndIf}
      ${EndIf}
      FindNext $1 $2
    ${Loop}
    FindClose $1
    ${If} $0 = 1
      RMDir "${folder}"
    ${EndIf}
  ${EndIf}
!macroend

; Goes through the settings. With 1 on the stack it deletes them. Leaves in $HasSettings whether
; there are any afterwards. The folder of the certificate authority is a choice of its own.
Function un.VisitSettings
  Exch $0
  Push $1
  Push $2
  Push $3
  StrCpy $HasSettings 0
  !insertmacro VisitAllBut "" "${ROAMING_DATA}"
  !insertmacro VisitAllBut "${AUTHORITY_FOLDER}" "${ENGINE_DATA}"
  !insertmacro VisitAllBut "engine" "${LOCAL_DATA}"
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; Counts everything and changes nothing.
Function un.FindLeftovers
  StrCpy $SkippedFolder ""
  Push 0
  Call un.VisitSettings
  Push 0
  Call un.VisitSecrets
  Push 0
  Call un.VisitAuthorities
  ${If} $AuthorityCount = 0
  ${AndIf} ${FileExists} "${ENGINE_DATA}\${AUTHORITY_FOLDER}\*"
    ; Windows does not trust it, but the certificate and its key exist.
    StrCpy $AuthorityCount 1
  ${EndIf}
  !insertmacro VisitProjects 0
FunctionEnd

; SECURITY: the key goes first and in any case. Without it, nobody can use a certificate that stays
; trusted because the person said no to Windows or closed this program at that question.
Function un.RemoveAuthorities
  System::Call 'advapi32::CredDeleteW(w "${AUTHORITY_SECRET}", i 1, i 0)'
  ${RemoveTree} "${ENGINE_DATA}\${AUTHORITY_FOLDER}"
  Push 1
  Call un.VisitAuthorities
  Push 0
  Call un.VisitAuthorities
  RMDir "${ENGINE_DATA}"
  RMDir "${LOCAL_DATA}"
FunctionEnd
