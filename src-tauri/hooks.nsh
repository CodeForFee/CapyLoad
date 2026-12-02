; Everything the app writes outside its own folder.
!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegKey HKCU "Software\Google\Chrome\NativeMessagingHosts\app.capyload.host"
  DeleteRegKey HKCU "Software\Microsoft\Edge\NativeMessagingHosts\app.capyload.host"
  DeleteRegKey HKCU "Software\Chromium\NativeMessagingHosts\app.capyload.host"
  DeleteRegKey HKCU "Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\app.capyload.host"
  DeleteRegKey HKCU "Software\CocCoc\Browser\NativeMessagingHosts\app.capyload.host"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "CapyLoad"
!macroend
