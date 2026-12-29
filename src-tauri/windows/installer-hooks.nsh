; 在 HKCU 的 Software\Classes\SystemFileAssociations\image 下注册当前用户的级联菜单，MultiSelectModel=Player 表示支持多选。
; Register a per-user cascading menu under HKCU\Software\Classes\SystemFileAssociations\image. MultiSelectModel=Player signals support for multiple selections.
!macro PWC_REGISTER_IMAGE_CONTEXT_MENU
  SetRegView 64
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\image\shell\PrivacyWatermarkCodec" "MUIVerb" "Privacy Watermark Codec"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\image\shell\PrivacyWatermarkCodec" "Icon" "$INSTDIR\privacy-watermark-codec.exe,0"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\image\shell\PrivacyWatermarkCodec" "SubCommands" ""
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\image\shell\PrivacyWatermarkCodec" "MultiSelectModel" "Player"

  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\image\shell\PrivacyWatermarkCodec\shell\encode" "MUIVerb" "编码隐私水印 / Encode privacy watermark"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\image\shell\PrivacyWatermarkCodec\shell\encode" "Icon" "$INSTDIR\privacy-watermark-codec.exe,0"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\image\shell\PrivacyWatermarkCodec\shell\encode" "MultiSelectModel" "Player"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\image\shell\PrivacyWatermarkCodec\shell\encode\command" "" '"$INSTDIR\privacy-watermark-codec.exe" --pwc-action encode --files "%1"'

  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\image\shell\PrivacyWatermarkCodec\shell\decode" "MUIVerb" "检查隐私水印 / Decode and inspect"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\image\shell\PrivacyWatermarkCodec\shell\decode" "Icon" "$INSTDIR\privacy-watermark-codec.exe,0"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\image\shell\PrivacyWatermarkCodec\shell\decode" "MultiSelectModel" "Player"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\image\shell\PrivacyWatermarkCodec\shell\decode\command" "" '"$INSTDIR\privacy-watermark-codec.exe" --pwc-action decode --files "%1"'

  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\image\shell\PrivacyWatermarkCodec\shell\scan" "MUIVerb" "无密钥扫描 / Keyless scan"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\image\shell\PrivacyWatermarkCodec\shell\scan" "Icon" "$INSTDIR\privacy-watermark-codec.exe,0"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\image\shell\PrivacyWatermarkCodec\shell\scan" "MultiSelectModel" "Player"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\image\shell\PrivacyWatermarkCodec\shell\scan\command" "" '"$INSTDIR\privacy-watermark-codec.exe" --pwc-action scan --files "%1"'
  SetRegView lastused
!macroend

; 卸载时只移除此应用的菜单子树，保留其他图像操作。
; Remove only this application’s menu subtree during uninstall, preserving other image actions.
!macro PWC_UNREGISTER_IMAGE_CONTEXT_MENU
  SetRegView 64
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\image\shell\PrivacyWatermarkCodec"
  SetRegView lastused
!macroend

; 沿用当前用户的安装路径（默认位于 %LOCALAPPDATA%），卸载或升级时保留数据目录。
; Keep the current user’s install path (under %LOCALAPPDATA% by default) and preserve data during uninstall or upgrade.
!macro NSIS_HOOK_PREINSTALL
  CreateDirectory "$INSTDIR\PrivacyWatermarkCodecData"
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro PWC_REGISTER_IMAGE_CONTEXT_MENU
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  !insertmacro PWC_UNREGISTER_IMAGE_CONTEXT_MENU
!macroend
