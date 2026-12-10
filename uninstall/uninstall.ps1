# Copyright (c) 2016 Tony Kuzub, contributor and maintainer (1@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
# Uninstall @NAME@ (@CRATE@) from Windows: the VST3, the CLAP, the AAX and the standalone application, from every
# place the release notes say to put them. Asks first; -Yes does not ask. Asks for administrator rights when needed.
#   right-click uninstall.ps1 > Run with PowerShell   (or double-click uninstall.cmd)
param([switch]$Yes)
$Crate = '@CRATE@'; $Name = '@NAME@'
$cf = $env:CommonProgramFiles
$paths = @(
  "$cf\VST3\$Crate.vst3", "$env:LOCALAPPDATA\Programs\Common\VST3\$Crate.vst3",
  "$cf\CLAP\$Crate.clap", "$env:LOCALAPPDATA\Programs\Common\CLAP\$Crate.clap",
  "$cf\Avid\Audio\Plug-Ins\$Name.aaxplugin",
  "$env:ProgramFiles\Ward-Beck\$Name.exe", "$env:LOCALAPPDATA\Programs\Ward-Beck\$Name.exe"
) | Where-Object { Test-Path -LiteralPath $_ }
if (-not $paths) { Write-Host "$Name is not installed in the usual places."; Read-Host 'Enter to close'; exit 0 }
Write-Host "Uninstall $Name - these will be removed:"; $paths | ForEach-Object { Write-Host "  $_" }
if (-not $Yes -and (Read-Host 'Remove them? [y/N]') -notmatch '^[Yy]') { Write-Host 'Nothing removed.'; exit 0 }
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole('Administrators')
if (-not $admin -and ($paths | Where-Object { $_ -like "$cf*" -or $_ -like "$env:ProgramFiles*" })) {
  Start-Process powershell -Verb RunAs -ArgumentList "-ExecutionPolicy Bypass -File `"$PSCommandPath`" -Yes"; exit 0
}
foreach ($p in $paths) { Remove-Item -LiteralPath $p -Recurse -Force; Write-Host "removed  $p" }
Write-Host "$Name uninstalled. Rescan plug-ins in your host."; Read-Host 'Enter to close'
