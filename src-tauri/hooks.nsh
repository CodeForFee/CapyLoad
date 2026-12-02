; Everything the app writes outside its own folder.
; Reinstalling runs the old uninstaller too, and it can finish after the new version has started:
; only clean up when the program is really gone.
!macro NSIS_HOOK_POSTUNINSTALL
  ${IfNot} ${FileExists} "$INSTDIR\capyload.exe"
    DeleteRegKey HKCU "Software\Google\Chrome\NativeMessagingHosts\app.capyload.host"
    DeleteRegKey HKCU "Software\Microsoft\Edge\NativeMessagingHosts\app.capyload.host"
    DeleteRegKey HKCU "Software\Chromium\NativeMessagingHosts\app.capyload.host"
    DeleteRegKey HKCU "Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\app.capyload.host"
    DeleteRegKey HKCU "Software\CocCoc\Browser\NativeMessagingHosts\app.capyload.host"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "CapyLoad"
  ${EndIf}
!macroend
